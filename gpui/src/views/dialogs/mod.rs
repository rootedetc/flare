//! Modal dialog views — ports of the GTK4 dialogs from `src/gui/`.
//!
//! Each dialog is a self-contained [`Render`] component designed to be shown as
//! a modal overlay: a semi-transparent backdrop covering the whole window with
//! a centered content panel on top. Clicking the backdrop (or the close button)
//! dismisses the dialog.
//!
//! To use a dialog, store it as an entity in the parent view, include it as a
//! child of the window root (it renders nothing while closed), and call
//! [`open`](NewChannelDialog::open) / [`close`](NewChannelDialog::close) to
//! show or hide it.

pub mod channel_info;
pub mod error_dialog;
pub mod linked_devices;
pub mod message_info;
pub mod new_channel;
pub mod preferences;

pub use channel_info::ChannelInfoDialog;
pub use error_dialog::ErrorDialog;
pub use linked_devices::LinkedDevicesDialog;
pub use message_info::{MessageInfoDialog, MessageInfoPage};
pub use new_channel::NewChannelDialog;
pub use preferences::PreferencesDialog;

/// Semi-transparent black used for the modal backdrop of all dialogs.
pub(crate) fn backdrop_color() -> gpui::Hsla {
    gpui::hsla(0., 0., 0., 0.5)
}
