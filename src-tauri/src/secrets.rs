use pharos_core::config::{ConfigError, SecretStore};

#[cfg(windows)]
pub struct PlatformSecretStore;

#[cfg(windows)]
impl PlatformSecretStore {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(windows)]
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

#[cfg(not(windows))]
pub type PlatformSecretStore = pharos_core::config::MemorySecretStore;
