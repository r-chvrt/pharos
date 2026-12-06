use pharos_core::config::{ConfigError, SecretStore};

#[cfg(any(windows, target_os = "linux"))]
pub struct PlatformSecretStore;

#[cfg(any(windows, target_os = "linux"))]
impl PlatformSecretStore {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(any(windows, target_os = "linux"))]
impl SecretStore for PlatformSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, ConfigError> {
        let entry = keyring::Entry::new("io.github.r-chvrt.pharos", key)
            .map_err(|err| ConfigError::SecretStore(err.to_string()))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(ConfigError::SecretStore(err.to_string())),
        }
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), ConfigError> {
        let entry = keyring::Entry::new("io.github.r-chvrt.pharos", key)
            .map_err(|err| ConfigError::SecretStore(err.to_string()))?;
        entry
            .set_password(secret)
            .map_err(|err| ConfigError::SecretStore(err.to_string()))
    }

    fn delete(&self, key: &str) -> Result<(), ConfigError> {
        let entry = keyring::Entry::new("io.github.r-chvrt.pharos", key)
            .map_err(|err| ConfigError::SecretStore(err.to_string()))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(ConfigError::SecretStore(err.to_string())),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub type PlatformSecretStore = pharos_core::config::MemorySecretStore;
