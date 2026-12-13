use pharos_core::config::{ConfigError, SecretStore};

#[cfg(any(windows, target_os = "linux"))]
const SERVICE: &str = "io.github.r-chvrt.pharos";

#[cfg(any(windows, target_os = "linux"))]
pub struct PlatformSecretStore;

#[cfg(any(windows, target_os = "linux"))]
impl PlatformSecretStore {
    pub fn new() -> Self {
        Self
    }
}

/// Registers the native credential store once, then builds the entry.
/// Both stores keep the keyring v3 layout, so existing secrets stay readable.
#[cfg(any(windows, target_os = "linux"))]
fn entry(key: &str) -> Result<keyring_core::Entry, ConfigError> {
    use std::sync::OnceLock;

    static STORE: OnceLock<Result<(), String>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            #[cfg(windows)]
            let store = windows_native_keyring_store::Store::new();
            #[cfg(target_os = "linux")]
            let store = dbus_secret_service_keyring_store::Store::new();
            store
                .map(|store| keyring_core::set_default_store(store))
                .map_err(|err| err.to_string())
        })
        .clone()
        .map_err(ConfigError::SecretStore)?;
    keyring_core::Entry::new(SERVICE, key).map_err(|err| ConfigError::SecretStore(err.to_string()))
}

#[cfg(any(windows, target_os = "linux"))]
impl SecretStore for PlatformSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, ConfigError> {
        match entry(key)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(err) => Err(ConfigError::SecretStore(err.to_string())),
        }
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), ConfigError> {
        entry(key)?
            .set_password(secret)
            .map_err(|err| ConfigError::SecretStore(err.to_string()))
    }

    fn delete(&self, key: &str) -> Result<(), ConfigError> {
        match entry(key)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(err) => Err(ConfigError::SecretStore(err.to_string())),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub type PlatformSecretStore = pharos_core::config::MemorySecretStore;
