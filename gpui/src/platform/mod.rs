//! macOS platform services for the GPUI port.
//!
//! This module replaces the platform integration of the GTK version:
//!
//! - [`Keychain`] wraps the `keyring` crate (apple-native) and takes over
//!   the role of `oo7::Keyring`/libsecret in `src/backend/manager.rs`
//!   (storing the SQLCipher encryption passphrase).
//! - [`NotificationManager`] posts notifications to the macOS
//!   Notification Center via `osascript`, replacing `gio::Notification`.
//!
//! Both are macOS-only; non-macOS targets get compiling stubs so the
//! crate stays portable during the port.

mod keychain;
mod notifications;

pub use keychain::{
    Keychain, DEFAULT_SECRET_LENGTH, ENCRYPTION_PASSWORD_ACCOUNT, KEYCHAIN_SERVICE,
};
pub use notifications::{NotificationHandler, NotificationManager};

/// Bundle of all platform services, mirroring the way the GTK
/// `Manager` had implicit access to libsecret and `gio::Application`
/// notifications.
///
/// Construct once at application start and share via `Entity`/`Arc`
/// wherever the backend needs to persist secrets or post notifications.
#[derive(Debug, Default)]
pub struct PlatformServices {
    /// Keychain access for the SQLCipher passphrase and other secrets.
    pub keychain: Keychain,
    /// Notification Center integration.
    pub notifications: NotificationManager,
}

impl PlatformServices {
    /// Create a new bundle of platform services.
    pub fn new() -> Self {
        Self {
            keychain: Keychain::new(),
            notifications: NotificationManager::new(),
        }
    }
}
