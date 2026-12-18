//! macOS Keychain wrapper around the `keyring` crate (apple-native).
//!
//! Replaces the `oo7::Keyring`/libsecret usage in the GTK version
//! (`encryption_password()` in `src/backend/manager.rs`). The main use
//! case is storing the SQLCipher encryption passphrase for the message
//! database, but the API is generic over (service, account) pairs.
//!
//! On non-macOS targets the operations return an error stub; the
//! passphrase generator works everywhere.

use anyhow::Result;

/// Service name under which Flare stores its secrets.
///
/// Matches `crate::config::BASE_ID` of the GTK version so existing
/// keychain entries remain compatible.
pub const KEYCHAIN_SERVICE: &str = "de.schmidhuberj.Flare";

/// Account name for the SQLCipher encryption passphrase.
pub const ENCRYPTION_PASSWORD_ACCOUNT: &str = "encryption-password";

/// Length of the generated SQLCipher passphrase, mirroring
/// `SECRET_LENGTH` in the GTK version.
pub const DEFAULT_SECRET_LENGTH: usize = 64;

/// Keychain access for Flare's secrets.
///
/// All methods are associated functions; the type carries no state and
/// is cheap to copy.
#[derive(Debug, Default, Clone, Copy)]
pub struct Keychain;

impl Keychain {
    /// Create a new keychain handle.
    pub fn new() -> Self {
        Self
    }

    /// Store a password for the given service and account.
    ///
    /// Replaces an existing entry for the same pair, mirroring
    /// `keyring.create_item(..., replace = true)` in the GTK version.
    #[cfg(target_os = "macos")]
    pub fn store_password(&self, service: &str, account: &str, password: &str) -> Result<()> {
        let entry = keyring::Entry::new(service, account)?;
        log::trace!("Storing password in keychain for account {account:?}");
        entry.set_password(password)?;
        Ok(())
    }

    /// Look up the password for the given service and account.
    ///
    /// Returns an error if no entry exists (the GTK version treated
    /// this as "create a new secret"; see
    /// [`Keychain::get_or_create_password`]).
    #[cfg(target_os = "macos")]
    pub fn get_password(&self, service: &str, account: &str) -> Result<String> {
        let entry = keyring::Entry::new(service, account)?;
        log::trace!("Looking up password in keychain for account {account:?}");
        Ok(entry.get_password()?)
    }

    /// Delete the password for the given service and account.
    ///
    /// Used when clearing the registration, mirroring
    /// `Manager::clear_registration` in the GTK version.
    #[cfg(target_os = "macos")]
    pub fn delete_password(&self, service: &str, account: &str) -> Result<()> {
        let entry = keyring::Entry::new(service, account)?;
        log::trace!("Deleting password from keychain for account {account:?}");
        entry.delete_credential()?;
        Ok(())
    }

    /// Look up the password for the given service and account, generating
    /// and storing a new one if none exists.
    ///
    /// This mirrors `encryption_password()` in the GTK
    /// `src/backend/manager.rs`: the first call creates a random secret,
    /// subsequent calls return the stored one.
    #[cfg(target_os = "macos")]
    pub fn get_or_create_password(
        &self,
        service: &str,
        account: &str,
        length: usize,
    ) -> Result<String> {
        match self.get_password(service, account) {
            Ok(secret) => {
                log::trace!("Password found in keychain");
                Ok(secret)
            }
            Err(err) => {
                // Only generate a new secret when the entry is missing;
                // propagate real keychain failures.
                if !is_no_entry_error(&err) {
                    return Err(err);
                }
                log::trace!("Password not found, creating a new one");
                let secret = Self::generate_secure_password(length);
                self.store_password(service, account, &secret)?;
                Ok(secret)
            }
        }
    }

    /// Get the SQLCipher encryption passphrase, creating and storing one
    /// on first use.
    ///
    /// Convenience wrapper around [`Keychain::get_or_create_password`]
    /// with Flare's service name and the encryption-password account.
    #[cfg(target_os = "macos")]
    pub fn encryption_password(&self) -> Result<String> {
        self.get_or_create_password(
            KEYCHAIN_SERVICE,
            ENCRYPTION_PASSWORD_ACCOUNT,
            DEFAULT_SECRET_LENGTH,
        )
    }

    /// Generate a cryptographically secure random passphrase of the
    /// given length (for the SQLCipher database key).
    ///
    /// Uses `uuid`'s v4 generator, which is backed by the OS CSPRNG
    /// (`getrandom`/`SecRandomCopyBytes`), so no additional dependency
    /// is needed. The alphabet matches the alphanumeric set used by the
    /// GTK version's `rand::distr::StandardUniform` sampling.
    pub fn generate_secure_password(length: usize) -> String {
        const ALPHABET: &[u8; 62] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

        let mut password = String::with_capacity(length);
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            // Each v4 UUID contributes 16 random bytes.
            bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
        }
        for byte in bytes.into_iter().take(length) {
            password.push(ALPHABET[(byte as usize) % ALPHABET.len()] as char);
        }
        password
    }

    /// Store a password for the given service and account.
    #[cfg(not(target_os = "macos"))]
    pub fn store_password(&self, _service: &str, _account: &str, _password: &str) -> Result<()> {
        Err(anyhow::anyhow!("keychain storage is only supported on macOS"))
    }

    /// Look up the password for the given service and account.
    #[cfg(not(target_os = "macos"))]
    pub fn get_password(&self, _service: &str, _account: &str) -> Result<String> {
        Err(anyhow::anyhow!("keychain storage is only supported on macOS"))
    }

    /// Delete the password for the given service and account.
    #[cfg(not(target_os = "macos"))]
    pub fn delete_password(&self, _service: &str, _account: &str) -> Result<()> {
        Err(anyhow::anyhow!("keychain storage is only supported on macOS"))
    }

    /// Look up the password, generating and storing one if none exists.
    #[cfg(not(target_os = "macos"))]
    pub fn get_or_create_password(
        &self,
        _service: &str,
        _account: &str,
        _length: usize,
    ) -> Result<String> {
        Err(anyhow::anyhow!("keychain storage is only supported on macOS"))
    }

    /// Get the SQLCipher encryption passphrase.
    #[cfg(not(target_os = "macos"))]
    pub fn encryption_password(&self) -> Result<String> {
        Err(anyhow::anyhow!("keychain storage is only supported on macOS"))
    }
}

/// Check whether a keychain error means "no such entry" (as opposed to
/// a real keychain failure).
#[cfg(target_os = "macos")]
fn is_no_entry_error(err: &anyhow::Error) -> bool {
    err.downcast_ref::<keyring::Error>()
        .is_some_and(|e| matches!(e, keyring::Error::NoEntry))
}
