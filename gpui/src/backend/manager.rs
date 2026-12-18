//! The manager is the core of the backend logic.
//!
//! Mirrors `src/backend/manager.rs` from the GTK version: it wraps the
//! signal client and exposes an async API towards the UI. All glib/GTK
//! dependencies are stripped:
//!
//! - glib signals (`message`, `channel`, `setup-result`, `error`) are
//!   replaced by a [`std::sync::mpsc`]-based [event bus](EventBus)
//!   broadcasting [`BackendEvent`]s.
//! - The `fmanager::ManagerHandle` is replaced by this [`Manager`]
//!   struct, generic over a [`Store`]. When the `fmanager`/`fstore`
//!   crates are uncommented in `Cargo.toml`, the method bodies can
//!   delegate to `fmanager::ManagerHandle` and a `fstore` wrapper can
//!   implement [`Store`] — without changing the UI-facing API.
//! - The oneshot senders inside `SetupResult::Pending`/`Confirm` are
//!   replaced by explicit [`Manager::submit_setup_decision`] /
//!   [`Manager::submit_confirmation_code`] methods.

use std::sync::{mpsc, Arc, Mutex};

use anyhow::Result;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::models::{
    Channel, ChannelId, Contact, ContactId, DeviceInfo, Message, MessageStatus,
};

use super::store::{demo_own_contact_id, MemoryStore, Store};
use super::BackendEvent;

/// State of the setup state machine.
///
/// Mirrors `SetupResult` from the GTK version, but as plain data:
/// responses are submitted through the manager's methods instead of
/// oneshot senders carried inside the enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupState {
    /// Setup requires a decision: register as primary device or link.
    Pending,
    /// The manager is waiting for an SMS confirmation code.
    Confirm,
    /// Display a QR code (contains the linking URL) to link a device.
    DisplayLinkQR(String),
    /// Everything is finished.
    Finished,
}

/// The decision the user takes while setup is [`SetupState::Pending`].
///
/// Mirrors `fmanager::SetupDecision`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupDecision {
    /// Register this device as the primary device (phone number + SMS).
    RegisterPrimary,
    /// Link this device as a secondary device (QR code scan).
    LinkSecondary,
}

/// Connection state towards the Signal service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
}

/// A simple broadcast channel replacing glib signals.
///
/// Each subscriber gets their own `mpsc::Receiver`; emitted events are
/// cloned to all subscribers. Disconnected subscribers are dropped.
///
/// When `tokio` is enabled in `Cargo.toml`, this can be swapped for
/// `tokio::sync::broadcast` without changing the manager's API.
struct EventBus {
    subscribers: Mutex<Vec<mpsc::Sender<BackendEvent>>>,
}

impl EventBus {
    fn new() -> Self {
        Self {
            subscribers: Mutex::new(Vec::new()),
        }
    }

    fn subscribe(&self) -> mpsc::Receiver<BackendEvent> {
        let (tx, rx) = mpsc::channel();
        self.subscribers.lock().unwrap().push(tx);
        rx
    }

    fn emit(&self, event: &BackendEvent) {
        self.subscribers
            .lock()
            .unwrap()
            .retain(|tx| tx.send(event.clone()).is_ok());
    }
}

/// Internal mutable state of the manager.
struct ManagerState {
    setup: SetupState,
    connection: ConnectionState,
}

/// The manager wraps the signal client and is the core of the logic.
///
/// It is generic over the [`Store`] implementation: currently the demo
/// [`MemoryStore`] is used (see [`Manager::demo`]); later a wrapper
/// around `fstore::DirectPresageWrapperStore` can be plugged in.
///
/// Cloning a manager is cheap; all clones share the same store, event
/// bus and state.
pub struct Manager<S: Store> {
    store: Arc<S>,
    events: Arc<EventBus>,
    state: Arc<Mutex<ManagerState>>,
    own_contact_id: ContactId,
}

impl<S: Store> Clone for Manager<S> {
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            events: self.events.clone(),
            state: self.state.clone(),
            own_contact_id: self.own_contact_id,
        }
    }
}

impl<S: Store> Manager<S> {
    /// Create a new manager on top of the given store.
    ///
    /// `own_contact_id` is the contact representing the local user
    /// (mirrors `Manager::account_id` in the GTK version).
    pub fn new(store: Arc<S>, own_contact_id: ContactId) -> Self {
        Self {
            store,
            events: Arc::new(EventBus::new()),
            state: Arc::new(Mutex::new(ManagerState {
                setup: SetupState::Pending,
                connection: ConnectionState::Disconnected,
            })),
            own_contact_id,
        }
    }

    /// Subscribe to backend events.
    ///
    /// This replaces connecting to glib signals in the GTK version.
    /// Events are delivered in order; the receiver is unbounded.
    pub fn subscribe(&self) -> mpsc::Receiver<BackendEvent> {
        self.events.subscribe()
    }

    /// The contact id of the local user.
    pub fn own_contact_id(&self) -> ContactId {
        self.own_contact_id
    }

    /// Current state of the setup state machine.
    pub fn setup_state(&self) -> SetupState {
        self.state.lock().unwrap().setup.clone()
    }

    /// Current connection state.
    pub fn connection_state(&self) -> ConnectionState {
        self.state.lock().unwrap().connection
    }

    /// Whether setup has completed (mirrors the `finished-setup`
    /// property of the GTK version).
    pub fn is_setup_finished(&self) -> bool {
        self.setup_state() == SetupState::Finished
    }

    /// Access the underlying store for direct queries.
    pub fn store(&self) -> &Arc<S> {
        &self.store
    }

    fn set_setup_state(&self, state: SetupState) {
        self.state.lock().unwrap().setup = state.clone();
        self.events.emit(&BackendEvent::SetupResult(state));
    }

    fn set_connection_state(&self, state: ConnectionState) {
        self.state.lock().unwrap().connection = state;
        self.events
            .emit(&BackendEvent::ConnectionChanged(state));
    }

    // --- Setup state machine ---

    /// Begin setup: transitions to [`SetupState::Pending`], where the
    /// user must decide between registering as primary or linking.
    pub async fn begin_setup(&self) -> Result<()> {
        self.set_connection_state(ConnectionState::Connecting);
        self.set_setup_state(SetupState::Pending);
        Ok(())
    }

    /// Submit the user's setup decision.
    ///
    /// Mirrors answering the oneshot sender in `SetupResult::Pending`
    /// of the GTK version. The real backend would now either start the
    /// registration (requesting an SMS code) or return the linking URL.
    pub async fn submit_setup_decision(&self, decision: SetupDecision) -> Result<()> {
        match decision {
            SetupDecision::RegisterPrimary => {
                self.set_setup_state(SetupState::Confirm);
            }
            SetupDecision::LinkSecondary => {
                // Demo URL; the real backend returns the actual
                // `sgnl://linkdevice?...` URL from `fmanager`.
                self.set_setup_state(SetupState::DisplayLinkQR(
                    "sgnl://linkdevice?uuid=demo".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Submit the SMS confirmation code.
    ///
    /// Mirrors answering the oneshot sender in `SetupResult::Confirm`
    /// of the GTK version. The real backend would verify the code
    /// against the Signal service.
    pub async fn submit_confirmation_code(&self, _code: String) -> Result<()> {
        self.finish_setup().await
    }

    /// Complete setup.
    ///
    /// Mirrors `setup_complete`/`queue_empty` in the GTK version: the
    /// initial channels are loaded and the connection is established.
    pub async fn finish_setup(&self) -> Result<()> {
        self.set_setup_state(SetupState::Finished);
        self.set_connection_state(ConnectionState::Connected);
        Ok(())
    }

    // --- Channels & messages ---

    /// List all available channels (mirrors `available_channels`).
    pub async fn list_channels(&self) -> Result<Vec<Channel>> {
        self.store.list_channels().await
    }

    /// Load messages of a channel, newest first.
    ///
    /// Mirrors `Manager::messages` in the GTK version; `before` can be
    /// used to paginate towards older messages.
    pub async fn get_messages(
        &self,
        channel_id: ChannelId,
        before: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        self.store.list_messages(channel_id, before, limit).await
    }

    /// Send a text message to a channel.
    ///
    /// Mirrors `Manager::send_message` in the GTK version. The message
    /// is stored with [`MessageStatus::Sending`] and broadcast as
    /// [`BackendEvent::NewMessage`]; the real backend would hand it to
    /// `fmanager::ManagerHandle::send_text_message` and later report
    /// delivery status changes.
    pub async fn send_message(&self, channel_id: ChannelId, body: String) -> Result<Message> {
        let message = Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: self.own_contact_id,
            body,
            timestamp: Utc::now(),
            is_outgoing: true,
            status: MessageStatus::Sending,
            attachments: vec![],
            reply_to: None,
        };

        self.store.save_message(&message).await?;
        self.events.emit(&BackendEvent::NewMessage(message.clone()));

        // Update the channel's last message and activity.
        if let Some(mut channel) = self.store.get_channel(channel_id).await? {
            channel.last_message = Some(message.clone());
            channel.last_activity = Some(message.timestamp);
            self.store.save_channel(&channel).await?;
            self.events.emit(&BackendEvent::ChannelUpdated(channel));
        }

        Ok(message)
    }

    /// Mark all messages in a channel as read.
    ///
    /// Mirrors `Channel::mark_as_read` in the GTK version.
    pub async fn mark_read(&self, channel_id: ChannelId) -> Result<()> {
        self.store.mark_channel_read(channel_id).await?;
        if let Some(channel) = self.store.get_channel(channel_id).await? {
            self.events.emit(&BackendEvent::ChannelUpdated(channel));
        }
        Ok(())
    }

    // --- Contacts ---

    /// List all known contacts.
    pub async fn list_contacts(&self) -> Result<Vec<Contact>> {
        self.store.list_contacts().await
    }

    /// Persist a changed contact and notify subscribers.
    ///
    /// Mirrors `Manager::update_contact` in the GTK version.
    pub async fn update_contact(&self, contact: &Contact) -> Result<()> {
        self.store.save_contact(contact).await?;
        self.events
            .emit(&BackendEvent::ContactUpdated(contact.clone()));
        Ok(())
    }

    /// Persist a changed channel and notify subscribers.
    ///
    /// Mirrors `Manager::update_channel` in the GTK version.
    pub async fn update_channel(&self, channel: &Channel) -> Result<()> {
        self.store.save_channel(channel).await?;
        self.events
            .emit(&BackendEvent::ChannelUpdated(channel.clone()));
        Ok(())
    }

    // --- Devices ---

    /// List linked devices.
    ///
    /// Mirrors `Manager::devices` in the GTK version; currently returns
    /// demo data. The real backend queries
    /// `fmanager::ManagerHandle::linked_devices`.
    pub async fn devices(&self) -> Result<Vec<DeviceInfo>> {
        Ok(vec![DeviceInfo {
            id: Uuid::new_v4(),
            name: "This device".to_string(),
            last_seen: Some(Utc::now()),
            is_primary: true,
        }])
    }

    // --- Lifecycle ---

    /// Remove all stored data and reset the setup state.
    ///
    /// Mirrors `Manager::clear_registration` in the GTK version.
    pub async fn clear_registration(&self) -> Result<()> {
        self.store.clear().await?;
        self.set_setup_state(SetupState::Pending);
        self.set_connection_state(ConnectionState::Disconnected);
        Ok(())
    }
}

impl Manager<MemoryStore> {
    /// Create a manager backed by the in-memory demo store.
    ///
    /// This is the entry point for the GPUI port until the real
    /// `fmanager`/`fstore` crates are integrated.
    pub fn demo() -> Self {
        Self::new(
            Arc::new(MemoryStore::with_demo_data()),
            demo_own_contact_id(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};

    /// Minimal `block_on` for tests: all backend futures are
    /// immediately ready (no real I/O), so a no-op waker suffices.
    struct NoopWake;
    impl Wake for NoopWake {
        fn wake(self: Arc<Self>) {}
    }

    fn block_on<F: Future>(mut fut: F) -> F::Output {
        let waker: Waker = Arc::new(NoopWake).into();
        let mut cx = Context::from_waker(&waker);
        // Safe: `fut` stays pinned on this stack frame until completion.
        let mut fut = unsafe { std::pin::Pin::new_unchecked(&mut fut) };
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn demo_store_lists_channels_by_activity() {
        let manager = Manager::demo();
        let channels = block_on(manager.list_channels()).expect("list channels");
        assert_eq!(channels.len(), 4);
        // Sorted by last activity, newest first.
        assert!(channels
            .windows(2)
            .all(|w| w[0].last_activity >= w[1].last_activity));
        assert!(channels.iter().any(|c| c.name == "Flare" && c.is_group));
    }

    #[test]
    fn send_message_emits_events_and_persists() {
        let manager = Manager::demo();
        let rx = manager.subscribe();

        let channels = block_on(manager.list_channels()).expect("list channels");
        let channel_id = channels[0].id;

        let message =
            block_on(manager.send_message(channel_id, "Hello GPUI".to_string())).expect("send");
        assert!(message.is_outgoing);
        assert_eq!(message.status, MessageStatus::Sending);

        // Subscriber saw NewMessage followed by ChannelUpdated.
        match rx.try_recv().expect("new message event") {
            BackendEvent::NewMessage(m) => assert_eq!(m.id, message.id),
            other => panic!("expected NewMessage, got {other:?}"),
        }
        match rx.try_recv().expect("channel updated event") {
            BackendEvent::ChannelUpdated(c) => {
                assert_eq!(c.id, channel_id);
                assert_eq!(c.last_message.expect("last message").id, message.id);
            }
            other => panic!("expected ChannelUpdated, got {other:?}"),
        }

        // The message was persisted and is returned newest-first.
        let messages = block_on(manager.get_messages(channel_id, None, 10)).expect("messages");
        assert_eq!(messages[0].id, message.id);
        assert_eq!(messages[0].body, "Hello GPUI");
    }

    #[test]
    fn setup_state_machine_emits_events() {
        let manager = Manager::demo();
        let rx = manager.subscribe();

        block_on(manager.begin_setup()).expect("begin setup");
        assert_eq!(manager.setup_state(), SetupState::Pending);
        assert!(matches!(
            rx.try_recv().expect("connection event"),
            BackendEvent::ConnectionChanged(ConnectionState::Connecting)
        ));
        assert!(matches!(
            rx.try_recv().expect("setup event"),
            BackendEvent::SetupResult(SetupState::Pending)
        ));

        block_on(manager.submit_setup_decision(SetupDecision::RegisterPrimary))
            .expect("decision");
        assert_eq!(manager.setup_state(), SetupState::Confirm);
        assert!(matches!(
            rx.try_recv().expect("setup event"),
            BackendEvent::SetupResult(SetupState::Confirm)
        ));

        block_on(manager.submit_confirmation_code("123456".to_string())).expect("confirm");
        assert!(manager.is_setup_finished());
        assert_eq!(manager.connection_state(), ConnectionState::Connected);

        // Linking a secondary device shows a QR URL instead.
        let manager = Manager::demo();
        block_on(manager.submit_setup_decision(SetupDecision::LinkSecondary))
            .expect("decision");
        assert!(matches!(
            manager.setup_state(),
            SetupState::DisplayLinkQR(url) if url.starts_with("sgnl://")
        ));
    }

    #[test]
    fn mark_read_resets_unread_count() {
        let manager = Manager::demo();
        let rx = manager.subscribe();

        let channels = block_on(manager.list_channels()).expect("list channels");
        let group = channels
            .iter()
            .find(|c| c.is_group)
            .expect("group channel")
            .clone();
        assert!(group.unread_count > 0);

        block_on(manager.mark_read(group.id)).expect("mark read");

        match rx.try_recv().expect("channel updated event") {
            BackendEvent::ChannelUpdated(c) => assert_eq!(c.unread_count, 0),
            other => panic!("expected ChannelUpdated, got {other:?}"),
        }
        let updated = block_on(manager.store().get_channel(group.id))
            .expect("get channel")
            .expect("channel exists");
        assert_eq!(updated.unread_count, 0);
    }
}
