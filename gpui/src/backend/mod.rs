//! Pure-Rust backend abstraction layer for the GPUI port.
//!
//! This mirrors `src/backend/` from the GTK version, but strips all
//! glib/GTK dependencies:
//!
//! - glib objects ([`Channel`](crate::models::Channel),
//!   [`Message`](crate::models::Message), ...) are replaced by the plain
//!   Rust types from [`crate::models`].
//! - glib signals are replaced by [`BackendEvent`]s broadcast over a
//!   `std::sync::mpsc`-based event bus (see [`Manager::subscribe`]).
//! - `gio::Settings`/keyring persistence is replaced by the [`Store`]
//!   trait, currently implemented in-memory by [`MemoryStore`].
//! - `fmanager::ManagerHandle` is wrapped by [`Manager`], which is
//!   generic over [`Store`] so the real `fmanager`/`fstore`/`ftypes`
//!   crates (commented out in `Cargo.toml`) can be plugged in later
//!   without changing the UI-facing API. [`SignalManager`] and
//!   [`SignalStore`] provide that integration with the real crates.

mod manager;
mod signal_manager;
mod store;

pub use manager::{ConnectionState, Manager, SetupDecision, SetupState};
pub use signal_manager::{
    setup_decision_from_fmanager, SignalManager, SignalSetupDecision, SignalStore,
};
pub use store::{demo_own_contact_id, MemoryStore, Store};

use crate::models::{Channel, Contact, Message};

/// Events broadcast by the [`Manager`].
///
/// These replace the glib signals of the GTK version (`message`,
/// `channel`, `setup-result`, `error`). Subscribe via
/// [`Manager::subscribe`]; each subscriber receives every event.
#[derive(Clone, Debug)]
pub enum BackendEvent {
    /// A new message arrived or was sent (glib signal `message`).
    NewMessage(Message),
    /// A channel's metadata changed, e.g. last message or unread count
    /// (glib signal `channel`).
    ChannelUpdated(Channel),
    /// A contact's metadata changed.
    ContactUpdated(Contact),
    /// The setup state machine advanced (glib signal `setup-result`).
    SetupResult(SetupState),
    /// The connection towards the Signal service changed.
    ConnectionChanged(ConnectionState),
    /// A backend error occurred (glib signal `error`).
    Error(String),
}
