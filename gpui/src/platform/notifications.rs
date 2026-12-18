//! macOS Notification Center integration.
//!
//! Replaces `gio::Notification` / `gio::Application::send_notification`
//! from the GTK version (`Manager::send_notification_for_channel` in
//! `src/backend/manager.rs`).
//!
//! Notifications are posted by shelling out to `osascript`, which
//! requires no additional crate dependencies:
//!
//! ```text
//! osascript -e 'display notification "body" with title "title"'
//! ```
//!
//! Caveats of the osascript approach (to be lifted once a direct
//! `UserNotifications` framework binding is added):
//!
//! - Notifications are attributed to the `osascript` agent rather than
//!   to Flare, and macOS permission prompts are handled by the system
//!   on Flare's behalf only when using the proper framework API.
//!   [`NotificationManager::request_permission`] is the place where a
//!   future `UNUserNotificationCenter` binding should request
//!   authorization; it is invoked automatically on first use.
//! - `display notification` cannot attach a click action, so clicks
//!   cannot be delivered back to the app directly. The registered
//!   [`NotificationHandler`] is invoked via
//!   [`NotificationManager::notification_clicked`], which a future
//!   notification-delegate integration (or the app itself) can call
//!   with the `channel_id` of the clicked notification.

#[cfg(target_os = "macos")]
use std::process::Command;
use std::sync::Mutex;

use anyhow::Result;

/// Callback invoked when the user clicks a notification.
///
/// Receives the `channel_id` that was passed to
/// [`NotificationManager::show_notification`], so the app can navigate
/// to the corresponding channel (mirroring the `app.notification-clicked`
/// action of the GTK version).
pub type NotificationHandler = std::sync::Arc<dyn Fn(&str) + Send + Sync + 'static>;

/// Posts notifications to the macOS Notification Center.
///
/// Carries the click-handler registration and the first-use permission
/// state; cheap to share behind an `Arc`.
#[derive(Default)]
pub struct NotificationManager {
    /// Registered click handler, if any.
    handler: Mutex<Option<NotificationHandler>>,
    /// Whether the first-use permission request already ran.
    permission_requested: Mutex<bool>,
}

impl std::fmt::Debug for NotificationManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationManager")
            .field("handler_registered", &self.handler.lock().unwrap().is_some())
            .field(
                "permission_requested",
                &self.permission_requested.lock().unwrap(),
            )
            .finish()
    }
}

impl NotificationManager {
    /// Create a new notification manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register the callback invoked when a notification is clicked.
    ///
    /// Replaces any previously registered handler.
    pub fn set_notification_handler<F>(&self, handler: F)
    where
        F: Fn(&str) + Send + Sync + 'static,
    {
        *self.handler.lock().unwrap() = Some(std::sync::Arc::new(handler));
    }

    /// Post a notification to the Notification Center.
    ///
    /// `channel_id` identifies the channel the notification belongs to;
    /// it is handed back to the registered [`NotificationHandler`] when
    /// the notification is clicked (see
    /// [`NotificationManager::notification_clicked`]).
    ///
    /// On first use, [`NotificationManager::request_permission`] is
    /// invoked automatically.
    #[cfg(target_os = "macos")]
    pub fn show_notification(&self, title: &str, body: &str, channel_id: &str) -> Result<()> {
        self.request_permission();

        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            escape_applescript(body),
            escape_applescript(title),
        );
        log::trace!("Posting notification for channel {channel_id:?}");

        let output = Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output()
            .map_err(|e| anyhow::anyhow!("failed to run osascript: {e}"))?;

        if output.status.success() {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "osascript failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }

    /// Post a notification to the Notification Center (non-macOS stub).
    #[cfg(not(target_os = "macos"))]
    pub fn show_notification(&self, title: &str, body: &str, channel_id: &str) -> Result<()> {
        log::trace!(
            "notifications are only supported on macOS, skipping \"{title}\": \"{body}\" ({channel_id})"
        );
        Ok(())
    }

    /// Invoke the registered handler for a clicked notification.
    ///
    /// Call this with the `channel_id` of the clicked notification once
    /// a click is detected (currently: by the app itself, since
    /// `osascript` notifications do not deliver click events; a future
    /// `UserNotifications` delegate should call this from
    /// `userNotificationCenter:didReceiveNotificationResponse:`).
    pub fn notification_clicked(&self, channel_id: &str) {
        let handler = self.handler.lock().unwrap().clone();
        if let Some(handler) = handler {
            log::trace!("Notification clicked for channel {channel_id:?}");
            handler(channel_id);
        }
    }

    /// Request notification permissions.
    ///
    /// Runs at most once, automatically triggered by the first
    /// [`NotificationManager::show_notification`] call.
    ///
    /// With the osascript transport there is no per-app authorization
    /// prompt to trigger (the system attributes the notification to the
    /// `osascript` agent), so this currently only records that the
    /// first use happened. A future `UNUserNotificationCenter` binding
    /// should call `requestAuthorizationWithOptions:` here.
    pub fn request_permission(&self) {
        let mut requested = self.permission_requested.lock().unwrap();
        if *requested {
            return;
        }
        *requested = true;
        log::debug!(
            "first notification use; permission requests need a \
             UserNotifications framework binding (currently using osascript)"
        );
    }
}

/// Escape a string for embedding into an AppleScript string literal.
///
/// AppleScript string literals escape `\` and `"` with a backslash;
/// line breaks are replaced by spaces since `display notification`
/// renders them poorly anyway.
#[cfg(target_os = "macos")]
fn escape_applescript(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' | '\r' => escaped.push(' '),
            c => escaped.push(c),
        }
    }
    escaped
}
