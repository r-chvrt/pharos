//! Optional password lock of the console window. The password itself is never
//! stored: only its Argon2id hash (PHC string), kept in the system vault like
//! the other secrets, never in `config.json` nor in an export. While locked,
//! the console hides its content and its commands refuse to run. It guards an
//! unattended desktop session; it does not encrypt anything on disk.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::Argon2;

/// Vault entry holding the hash.
pub const SECRET_KEY: &str = "app-lock";
pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_BYTES: usize = 1024;
/// Minutes of inactivity before the console locks itself; 0 = never.
pub const AUTO_LOCK_CHOICES: [u32; 6] = [0, 1, 5, 15, 30, 60];
/// Failed attempts allowed before each new attempt waits.
const FREE_ATTEMPTS: u32 = 5;
const MAX_WAIT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    TooShort,
    TooLong,
    WrongPassword,
    NotSet,
    /// Too many failures: try again after this many seconds.
    Throttled(u64),
    Hash,
}

impl LockError {
    pub fn code(self) -> String {
        match self {
            Self::TooShort => "lock_password_too_short".into(),
            Self::TooLong => "lock_password_too_long".into(),
            Self::WrongPassword => "lock_wrong_password".into(),
            Self::NotSet => "lock_not_set".into(),
            Self::Throttled(secs) => format!("lock_throttled: {secs}"),
            Self::Hash => "lock_hash_failed".into(),
        }
    }
}

pub fn check_new_password(password: &str) -> Result<(), LockError> {
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(LockError::TooLong);
    }
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(LockError::TooShort);
    }
    Ok(())
}

/// Argon2id with the crate's default parameters and a random salt.
pub fn hash_password(password: &str) -> Result<String, LockError> {
    check_new_password(password)?;
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| LockError::Hash)
}

/// The parameters come from the stored hash. A malformed hash never matches.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    if password.len() > MAX_PASSWORD_BYTES {
        return false;
    }
    PasswordHash::new(stored_hash)
        .map(|hash| {
            Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok()
        })
        .unwrap_or(false)
}

/// Lock state of the running app, plus the wait imposed after failures.
#[derive(Debug)]
pub struct AppLock {
    locked: AtomicBool,
    failures: Mutex<(u32, Option<Instant>)>,
}

impl AppLock {
    pub fn new(locked: bool) -> Self {
        Self {
            locked: AtomicBool::new(locked),
            failures: Mutex::new((0, None)),
        }
    }

    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }

    pub fn lock(&self) {
        self.locked.store(true, Ordering::SeqCst);
    }

    /// For removing the lock: the console is open from then on.
    pub fn release(&self) {
        self.locked.store(false, Ordering::SeqCst);
        if let Ok(mut failures) = self.failures.lock() {
            *failures = (0, None);
        }
    }

    /// Checks a password against the stored hash. A success unlocks and
    /// resets the failure count; each failure past the free attempts doubles
    /// the wait before the next one (5 s, 10 s, … up to 5 min).
    pub fn check(
        &self,
        password: &str,
        stored_hash: Option<&str>,
        now: Instant,
    ) -> Result<(), LockError> {
        let stored_hash = stored_hash.ok_or(LockError::NotSet)?;
        let mut failures = self.failures.lock().map_err(|_| LockError::Hash)?;
        if let Some(until) = failures.1.filter(|until| *until > now) {
            return Err(LockError::Throttled(
                until.duration_since(now).as_secs() + 1,
            ));
        }
        if verify_password(password, stored_hash) {
            *failures = (0, None);
            self.locked.store(false, Ordering::SeqCst);
            return Ok(());
        }
        failures.0 += 1;
        if failures.0 >= FREE_ATTEMPTS {
            let wait = wait_after(failures.0);
            failures.1 = Some(now + wait);
        }
        Err(LockError::WrongPassword)
    }
}

fn wait_after(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(FREE_ATTEMPTS).min(16);
    (Duration::from_secs(5) * 2u32.pow(doublings)).min(MAX_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_never_contain_the_password_and_verify_it() {
        let hash = hash_password("correct horse").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(!hash.contains("correct horse"));
        assert!(verify_password("correct horse", &hash));
        assert!(!verify_password("correct hors", &hash));
        assert!(!verify_password("correct horse", "not a hash"));
        // Random salt: the same password gives another hash.
        assert_ne!(hash, hash_password("correct horse").unwrap());
    }

    #[test]
    fn new_passwords_have_bounds() {
        assert_eq!(hash_password("short").unwrap_err(), LockError::TooShort);
        assert_eq!(
            check_new_password("ééééééé"),
            Err(LockError::TooShort),
            "counts characters, not bytes"
        );
        assert!(check_new_password("éééééééé").is_ok());
        assert_eq!(
            check_new_password(&"x".repeat(MAX_PASSWORD_BYTES + 1)),
            Err(LockError::TooLong)
        );
    }

    #[test]
    fn unlocks_with_the_right_password_only() {
        let hash = hash_password("correct horse").unwrap();
        let lock = AppLock::new(true);
        let now = Instant::now();
        assert_eq!(
            lock.check("wrong one", Some(&hash), now),
            Err(LockError::WrongPassword)
        );
        assert!(lock.is_locked());
        assert_eq!(
            lock.check("correct horse", None, now),
            Err(LockError::NotSet)
        );
        assert_eq!(lock.check("correct horse", Some(&hash), now), Ok(()));
        assert!(!lock.is_locked());
        lock.lock();
        assert!(lock.is_locked());
    }

    #[test]
    fn waits_grow_after_repeated_failures() {
        let hash = hash_password("correct horse").unwrap();
        let lock = AppLock::new(true);
        let start = Instant::now();
        for _ in 0..FREE_ATTEMPTS {
            assert_eq!(
                lock.check("nope nope", Some(&hash), start),
                Err(LockError::WrongPassword)
            );
        }
        // Even the right password waits until the delay is over.
        assert_eq!(
            lock.check("correct horse", Some(&hash), start),
            Err(LockError::Throttled(6))
        );
        let later = start + Duration::from_secs(6);
        assert_eq!(
            lock.check("nope nope", Some(&hash), later),
            Err(LockError::WrongPassword)
        );
        assert_eq!(
            lock.check("correct horse", Some(&hash), later + Duration::from_secs(5)),
            Err(LockError::Throttled(6))
        );
        assert_eq!(wait_after(5), Duration::from_secs(5));
        assert_eq!(wait_after(6), Duration::from_secs(10));
        assert_eq!(wait_after(40), MAX_WAIT);
        assert_eq!(
            lock.check(
                "correct horse",
                Some(&hash),
                later + Duration::from_secs(11)
            ),
            Ok(())
        );
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(LockError::Throttled(12).code(), "lock_throttled: 12");
        assert_eq!(LockError::WrongPassword.code(), "lock_wrong_password");
    }
}
