//! Upload only (opt-in per server with `allowWrites`).
//!
//! The write capability is deliberately narrow: [`UploadTarget`] can create a
//! new temporary file and publish *that file* under its final name. Nothing
//! here can express "delete", "rename", "mkdir" or "chmod" on an existing path.
//! Sessions of servers without `allowWrites` never get an `UploadTarget` at all.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::io::AsyncReadExt;

use super::session::BoxFuture;
use super::sftp::{join_remote, EntryKind, FsError, Progress, RawAttrs, ReadOnlyBrowser, CHUNK};

/// Prefix of the temporary files written during an upload.
pub const TEMP_PREFIX: &str = ".pharos-upload-";
const DEFAULT_MODE: u32 = 0o644;

pub trait UploadTarget: Send + Sync {
    /// Attributes of the path itself (symlinks not followed), `None` if absent.
    fn lstat(&self, path: String) -> BoxFuture<'_, Result<Option<RawAttrs>, FsError>>;
    /// Creates a new, uniquely named temporary file inside `dir`.
    fn begin(&self, dir: String, mode: u32) -> BoxFuture<'_, Result<Box<dyn UploadFile>, FsError>>;
}

pub trait UploadFile: Send {
    fn write_chunk(&mut self, data: Vec<u8>) -> BoxFuture<'_, Result<(), FsError>>;
    /// Flushes, closes and gives the temporary file its final name.
    /// With `replace == false` this must fail if `dest` exists.
    fn publish(
        self: Box<Self>,
        dest: String,
        replace: bool,
    ) -> BoxFuture<'static, Result<(), FsError>>;
    /// Removes the temporary file (best effort).
    fn discard(self: Box<Self>) -> BoxFuture<'static, ()>;
}

pub fn validate_upload_name(name: &str) -> Result<(), FsError> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 255
        || name.contains(['/', '\0', '\n', '\r'])
        || name.starts_with(TEMP_PREFIX);
    if bad {
        return Err(FsError::InvalidPath(format!(
            "nom de fichier refusé : {name}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadPlan {
    /// Canonical destination directory, inside a configured root.
    pub dir: String,
    pub dest: String,
    pub name: String,
    pub size: u64,
    /// Permission bits of the file being replaced, if any.
    pub existing_mode: Option<u32>,
}

impl UploadPlan {
    pub fn replaces_a_file(&self) -> bool {
        self.existing_mode.is_some()
    }
}

/// Checks everything that can be checked before writing a single byte.
pub async fn plan_upload(
    browser: &ReadOnlyBrowser<'_>,
    target: &dyn UploadTarget,
    local: &Path,
    remote_dir: &str,
) -> Result<UploadPlan, FsError> {
    let (dir, _root) = browser.resolve(remote_dir).await?;
    match target.lstat(dir.clone()).await? {
        Some(a) if a.kind == EntryKind::Dir => {}
        _ => {
            return Err(FsError::InvalidPath(
                "la destination n'est pas un dossier".into(),
            ))
        }
    }
    let name = local
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| FsError::InvalidPath("nom de fichier local illisible".into()))?
        .to_string();
    validate_upload_name(&name)?;
    let meta = std::fs::metadata(local).map_err(|e| FsError::LocalIo(e.to_string()))?;
    if !meta.is_file() {
        return Err(FsError::InvalidPath("seuls les fichiers s'envoient".into()));
    }
    let dest = join_remote(&dir, &name);
    let existing_mode = match target.lstat(dest.clone()).await? {
        None => None,
        Some(a) => match a.kind {
            EntryKind::File => Some(a.mode.unwrap_or(DEFAULT_MODE) & 0o777),
            EntryKind::Dir => {
                return Err(FsError::InvalidPath(format!(
                    "« {name} » est un dossier sur le serveur"
                )))
            }
            _ => {
                return Err(FsError::InvalidPath(format!(
                    "« {name} » est un lien ou un fichier spécial : envoi refusé"
                )))
            }
        },
    };
    Ok(UploadPlan {
        dir,
        dest,
        name,
        size: meta.len(),
        existing_mode,
    })
}

/// Sends `local` according to `plan`. An existing file is replaced only when
/// `replace` is true; the new content is written to a temporary file first, so
/// a failed or cancelled upload leaves the existing file untouched.
pub async fn upload(
    target: &dyn UploadTarget,
    local: &Path,
    plan: &UploadPlan,
    replace: bool,
    cancel: &AtomicBool,
    progress: Progress<'_>,
) -> Result<u64, FsError> {
    if plan.replaces_a_file() && !replace {
        return Err(FsError::RemoteExists);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(FsError::Cancelled);
    }
    let mut source = tokio::fs::File::open(local)
        .await
        .map_err(|e| FsError::LocalIo(e.to_string()))?;
    let mut temp = target
        .begin(plan.dir.clone(), plan.existing_mode.unwrap_or(DEFAULT_MODE))
        .await?;

    let mut buf = vec![0u8; CHUNK];
    let mut sent: u64 = 0;
    progress(0, Some(plan.size));
    let copied = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err(FsError::Cancelled);
        }
        let n = match source.read(&mut buf).await {
            Ok(n) => n,
            Err(e) => break Err(FsError::LocalIo(e.to_string())),
        };
        if n == 0 {
            break if sent < plan.size {
                Err(FsError::Interrupted(
                    "le fichier local a changé pendant l'envoi".into(),
                ))
            } else {
                Ok(())
            };
        }
        if let Err(e) = temp.write_chunk(buf[..n].to_vec()).await {
            break Err(e);
        }
        sent += n as u64;
        progress(sent, Some(plan.size));
    };
    match copied {
        Ok(()) => {
            temp.publish(plan.dest.clone(), replace).await?;
            Ok(sent)
        }
        Err(e) => {
            temp.discard().await;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_names() {
        for ok in ["notes.txt", ".env", "é à.tar.gz"] {
            assert!(validate_upload_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", ".", "..", "a/b", "a\0", "a\nb", ".pharos-upload-x"] {
            assert!(validate_upload_name(bad).is_err(), "{bad}");
        }
    }
}
