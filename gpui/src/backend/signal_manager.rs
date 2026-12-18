//! Real Signal backend for the GPUI port.
//!
//! This module bridges the pure-Rust backend abstraction ([`Store`],
//! [`BackendEvent`], [`SetupState`]) to the actual Signal protocol
//! implementation provided by the flare-backend crates (`fmanager`,
//! `fstore`, `ftypes`), mirroring how `src/backend/manager.rs` wraps
//! `fmanager` in the GTK version — but without any glib/GTK dependencies.
//!
//! # Architecture
//!
//! ```text
//! GPUI main thread                         backend thread (dedicated)
//! ────────────────                         ─────────────────────────
//! SignalManager (cloneable handle)         tokio multi-thread runtime
//!   │  ▲ BackendEvent (mpsc)               │  ┌─ LocalSet ──────────────────┐
//!   │  │                                   │  │ fmanager::Manager::receive() │
//!   │  └── setup decisions (oneshot) ──────┼─▶│   (spawn_local tasks)       │
//!   └──── calls ──▶ dispatch ──────────────┼─▶│ SignalClientBridge           │
//!        (runtime.spawn + oneshot)         │  └───────────────────────────────┘
//!                                          │  SignalStore ──▶ sqlite (sqlx)
//! ```
//!
//! - [`SignalManager::start`] spawns a dedicated backend thread running a
//!   tokio runtime; the `fmanager` receive loop runs inside a
//!   [`tokio::task::LocalSet`] on that thread (the same pattern as
//!   `flare-repl` and the GTK version, required because `fmanager` uses
//!   `tokio::task::spawn_local` internally).
//! - The sqlx-based store requires a tokio reactor, so calls coming from
//!   foreign executors (e.g. the GPUI main thread) are dispatched onto the
//!   backend runtime via `Handle::spawn` and awaited through a oneshot
//!   channel. Calls already on a tokio runtime run inline.
//! - [`SignalClientBridge`] implements [`fmanager::SignalClient`] and
//!   translates the backend callbacks (setup requests, messages, errors)
//!   into [`BackendEvent`]s and [`SetupState`] changes; the UI answers
//!   setup requests through [`SignalManager::submit_setup_decision`] /
//!   [`SignalManager::submit_confirmation_code`], replacing the oneshot
//!   senders carried by `SetupResult` in the GTK version.
//!
//! # Why `SignalManager` wraps `ManagerHandle<DirectPresageWrapperStore>`
//!
//! Ideally `SignalStore` would also implement `ftypes::Store` so that the
//! manager handle could be `ManagerHandle<SignalStore>`. That is not
//! possible without adding a direct `libsignal-service`/`presage`
//! dependency to `Cargo.toml`: the supertrait
//! `ftypes::convert::from_presage::MessageConversionAdditionalDataProvider`
//! has a method (`profile_updated`) whose signature names
//! `libsignal_service::prelude::ProfileKey`, a type that is not re-exported
//! by `ftypes` and therefore cannot be named from this crate. Instead,
//! [`SignalStore`] wraps a *clone* of the same
//! [`fstore::DirectPresageWrapperStore`] that is handed to `fmanager`;
//! clones share the underlying sqlx connection pool, so both operate on
//! the same database.
//!
//! # ID mapping
//!
//! The crate models use plain [`Uuid`]s while `ftypes` uses structured ids
//! (`ThreadId`, `ContactId`, `MessageId`). The mapping is deterministic so
//! ids are stable across restarts:
//!
//! - contact threads and contacts map to the account's ACI uuid,
//! - group threads map to the first 16 bytes of the 32-byte group id,
//! - messages map to a uuid derived from sender uuid + timestamp + sub id.
//!
//! Reverse mappings (uuid → ftypes id) are remembered in an in-memory
//! cache that is populated on every forward conversion, with a store
//! query as fallback after a restart.

use std::collections::HashMap;
use std::future::Future;
use std::ops::Bound;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};

use anyhow::{anyhow, Context as _, Result};
use chrono::{DateTime, Utc};
use futures::StreamExt;
use uuid::Uuid;

use crate::models::{
    Attachment, Channel, ChannelId, Contact, ContactId, DeviceInfo, Message, MessageId,
    MessageStatus,
};

use super::{BackendEvent, ConnectionState, SetupDecision, SetupState, Store};

// Bring the ftypes Store trait into scope (anonymously, to avoid clashing
// with the crate's own [`Store`] trait) so its methods can be called on the
// inner `DirectPresageWrapperStore`.
use ftypes::Store as _;

/// Keychain service name for the store encryption password.
///
/// Matches the GTK application id (`de.schmidhuberj.Flare`).
const KEYRING_SERVICE: &str = "de.schmidhuberj.Flare";
/// Keychain account name for the store encryption password.
const KEYRING_ACCOUNT: &str = "encryption-password";
/// Default device name used when linking without an explicit name.
const DEFAULT_DEVICE_NAME: &str = "Flare GPUI";

/// Palette used to derive a deterministic contact color from its id
/// (the same colors as the demo data in [`super::MemoryStore`]).
const CONTACT_COLORS: [u32; 8] = [
    0x3e63dd, 0xe5484d, 0x30a46c, 0xf76b15, 0x8e4ec6, 0x0091ff, 0x8e8e93, 0xd6409f,
];

/// Convert a `ftypes` error into an `anyhow` error.
///
/// `ftypes::Error` does not implement `std::error::Error`, so the Display
/// implementation (which includes kind, message, context and source) is
/// used.
fn ftypes_err(error: ftypes::Error) -> anyhow::Error {
    anyhow!("{error}")
}

// --- ID mapping -----------------------------------------------------------

/// Deterministically map a ftypes thread id to a crate channel id.
fn thread_id_to_uuid(thread: &ftypes::ThreadId) -> ChannelId {
    match thread {
        ftypes::ThreadId::Contact(account_id) => account_id.0.raw_uuid(),
        ftypes::ThreadId::Group(group_id) => {
            // The group id is 32 bytes, a Uuid is 16; truncating is
            // deterministic and collision-resistant enough for UI ids.
            let mut bytes = [0u8; 16];
            bytes.copy_from_slice(&group_id.0[..16]);
            Uuid::from_bytes(bytes)
        }
    }
}

/// Deterministically map a ftypes contact id to a crate contact id.
///
/// Contacts are keyed by their account id only; group membership
/// (`in_group`) is not represented in the crate models.
fn contact_id_to_uuid(contact: &ftypes::ContactId) -> ContactId {
    contact.account_id.0.raw_uuid()
}

/// Deterministically map a ftypes message id to a crate message id.
///
/// The sender uuid is mixed with the timestamp and sub id, so distinct
/// ftypes message ids produce distinct crate ids (with negligible
/// collision probability).
fn message_id_to_uuid(id: &ftypes::MessageId) -> MessageId {
    let mut bytes = id.sender.0.raw_uuid().into_bytes();
    let timestamp = id.timestamp.timestamp_millis() as u64;
    let sub_id = match id.sub_id {
        ftypes::MessageSubId::Primary => 0u64,
        ftypes::MessageSubId::Other(n) => n.get(),
    };
    for (i, b) in timestamp.to_be_bytes().iter().enumerate() {
        bytes[i] ^= b;
    }
    for (i, b) in sub_id.to_be_bytes().iter().enumerate() {
        bytes[8 + i] ^= b;
    }
    Uuid::from_bytes(bytes)
}

/// Derive a deterministic attachment id from its message id and index.
fn attachment_uuid(message_id: &MessageId, index: usize) -> Uuid {
    let mut bytes = message_id.into_bytes();
    for (i, b) in (index as u64).to_be_bytes().iter().enumerate() {
        bytes[8 + i] ^= b;
    }
    Uuid::from_bytes(bytes)
}

/// Pick a deterministic contact color from the palette.
fn color_for_uuid(id: &Uuid) -> u32 {
    CONTACT_COLORS[id.as_bytes()[0] as usize % CONTACT_COLORS.len()]
}

/// Convert a ftypes attachment (or pointer) into a crate attachment.
///
/// `local_path` is always `None`: attachment content is downloaded on
/// demand through the manager handle (not yet exposed by
/// [`SignalManager`]).
fn attachment_from_ftypes(
    attachment: &ftypes::AttachmentOrPointer,
    message_id: &MessageId,
    index: usize,
) -> Attachment {
    let properties = attachment.properties();
    let content_type = properties.content_type.clone().unwrap_or_default();
    let file_name = properties.file_name.clone().unwrap_or_else(|| {
        if let Some(subtype) = content_type.strip_prefix("image/") {
            format!("image.{subtype}")
        } else if let Some(subtype) = content_type.strip_prefix("video/") {
            format!("video.{subtype}")
        } else if let Some(subtype) = content_type.strip_prefix("audio/") {
            format!("audio.{subtype}")
        } else {
            "file".to_string()
        }
    });
    Attachment {
        id: attachment_uuid(message_id, index),
        content_type,
        file_name,
        size: u64::from(properties.size.unwrap_or_default()),
        local_path: None,
        blurhash: properties.blur_hash.clone(),
        width: properties.width,
        height: properties.height,
        duration: None,
    }
}

/// Convert a ftypes device into a crate device info.
fn device_info_from_ftypes(device: &ftypes::DeviceInfo) -> DeviceInfo {
    let raw_id = u32::from(device.id);
    DeviceInfo {
        id: Uuid::from_u128(u128::from(raw_id)),
        name: device
            .name
            .clone()
            .unwrap_or_else(|| format!("Device {raw_id}")),
        last_seen: Some(device.last_seen),
        // In Signal, device id 1 is always the primary device.
        is_primary: raw_id == 1,
    }
}

// --- SignalStore ----------------------------------------------------------

/// Reverse-mapping caches between crate model ids and ftypes ids.
///
/// Populated on every forward conversion; used to resolve crate ids back
/// to ftypes ids without querying the store.
#[derive(Default)]
struct IdCache {
    threads: Mutex<HashMap<ChannelId, ftypes::ThreadId>>,
    contacts: Mutex<HashMap<ContactId, ftypes::ContactId>>,
}

/// A [`Store`] implementation backed by the real Signal database
/// (`fstore::DirectPresageWrapperStore`).
///
/// All trait methods are safe to call from any executor: work is
/// dispatched onto the backend tokio runtime when the caller is not
/// already on one (see [`SignalStore::on_runtime`]).
///
/// Note that some trait methods are intentionally no-ops: the real backend
/// owns persistence (fmanager stores every sent and received message
/// itself, and presage syncs contacts and groups), so UI-side `save_*`
/// calls have nothing to persist. Read state is not tracked by `ftypes`
/// (the GTK version tracks it in the UI layer as well), so unread counts
/// are always 0 and [`Store::mark_channel_read`] does nothing.
///
/// Cloning is cheap; all clones share the same underlying database pool
/// and id caches.
#[derive(Clone)]
pub struct SignalStore {
    inner: fstore::DirectPresageWrapperStore,
    runtime: tokio::runtime::Handle,
    ids: Arc<IdCache>,
    own_account_id: Arc<Mutex<Option<ftypes::AccountId>>>,
}

impl SignalStore {
    /// Create a store wrapping the given ftypes store.
    ///
    /// `runtime` is the backend tokio runtime used to dispatch calls coming
    /// from foreign executors; it is normally obtained via
    /// [`tokio::runtime::Handle::current`] on the backend thread.
    pub fn new(
        inner: fstore::DirectPresageWrapperStore,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            inner,
            runtime,
            ids: Arc::new(IdCache::default()),
            own_account_id: Arc::new(Mutex::new(None)),
        }
    }

    /// Record the account id of the local user (called by the bridge when
    /// setup completes). Used to determine whether a message is outgoing.
    pub fn set_own_account_id(&self, id: ftypes::AccountId) {
        *self.own_account_id.lock().unwrap() = Some(id);
    }

    /// The account id of the local user, if known.
    pub fn own_account_id(&self) -> Option<ftypes::AccountId> {
        *self.own_account_id.lock().unwrap()
    }

    /// Map a ftypes thread id to a crate channel id, remembering the
    /// reverse mapping.
    pub fn channel_id_for_thread(&self, thread: &ftypes::ThreadId) -> ChannelId {
        let id = thread_id_to_uuid(thread);
        self.ids.threads.lock().unwrap().insert(id, *thread);
        id
    }

    /// Map a ftypes contact id to a crate contact id, remembering the
    /// reverse mapping.
    pub fn contact_id_for(&self, contact: &ftypes::ContactId) -> ContactId {
        let id = contact_id_to_uuid(contact);
        self.ids.contacts.lock().unwrap().insert(id, *contact);
        id
    }

    /// Map a ftypes message id to a crate message id.
    pub fn message_id_for(&self, id: &ftypes::MessageId) -> MessageId {
        message_id_to_uuid(id)
    }

    /// Resolve a crate channel id back to a ftypes thread id.
    ///
    /// Must be called on the backend runtime (or via a [`Store`] trait
    /// method, which dispatches automatically). Falls back to querying the
    /// store when the id is not in the cache (e.g. after a restart).
    pub async fn thread_for_channel_id(&self, id: ChannelId) -> Result<ftypes::ThreadId> {
        if let Some(thread) = self.ids.threads.lock().unwrap().get(&id) {
            return Ok(*thread);
        }
        let threads = self.inner.threads().await.map_err(ftypes_err)?;
        for thread in threads {
            let thread_id = thread.id();
            if thread_id_to_uuid(&thread_id) == id {
                self.ids.threads.lock().unwrap().insert(id, thread_id);
                return Ok(thread_id);
            }
        }
        Err(anyhow!("unknown channel id {id}"))
    }

    /// Resolve a crate contact id back to a ftypes contact id.
    ///
    /// Must be called on the backend runtime. Contacts outside of groups
    /// are keyed by account id only, so the reverse mapping is
    /// deterministic; group-member contacts are remembered in the cache.
    pub async fn ftypes_contact_for_id(&self, id: ContactId) -> Result<ftypes::ContactId> {
        if let Some(contact) = self.ids.contacts.lock().unwrap().get(&id) {
            return Ok(*contact);
        }
        let contact = ftypes::ContactId {
            account_id: ftypes::AccountId::from_raw(id),
            in_group: None,
        };
        self.ids.contacts.lock().unwrap().insert(id, contact);
        Ok(contact)
    }

    /// Convert a ftypes rich message into a crate message.
    ///
    /// This is a pure conversion (no store queries) and safe to call from
    /// any thread.
    pub fn rich_message_to_message(&self, rich: &ftypes::RichMessage) -> Message {
        let is_outgoing = self
            .own_account_id()
            .is_some_and(|own| own == rich.id.sender);
        let text = rich.active_text_message();
        let body = match &rich.content.inner {
            ftypes::MainMessageContent::Text(_) => {
                text.and_then(|t| t.body.clone()).unwrap_or_default()
            }
            ftypes::MainMessageContent::Deleted => "This message was deleted".to_string(),
            ftypes::MainMessageContent::Call(_) => "Call".to_string(),
            ftypes::MainMessageContent::CreatePoll(poll) => poll.question.clone(),
            ftypes::MainMessageContent::Story(_) => "Story".to_string(),
            ftypes::MainMessageContent::Payment(_) => "Payment".to_string(),
        };
        let message_id = message_id_to_uuid(&rich.id);
        let attachments = text
            .map(|t| {
                t.attachments
                    .iter()
                    .enumerate()
                    .map(|(i, a)| attachment_from_ftypes(a, &message_id, i))
                    .collect()
            })
            .unwrap_or_default();
        let reply_to = text
            .and_then(|t| t.quote.as_ref())
            .map(|q| message_id_to_uuid(&q.quoted_message));
        let status = if rich.has_read_receipt() {
            MessageStatus::Read
        } else if rich.has_delivery_receipt() {
            MessageStatus::Delivered
        } else if is_outgoing {
            MessageStatus::Sent
        } else {
            MessageStatus::Delivered
        };
        Message {
            id: message_id,
            channel_id: self.channel_id_for_thread(&rich.thread),
            sender_id: self.contact_id_for(&rich.sender()),
            body,
            timestamp: rich.id.timestamp,
            is_outgoing,
            status,
            attachments,
            reply_to,
        }
    }

    /// Convert a ftypes contact into a crate contact.
    pub fn contact_from_ftypes(&self, contact: &ftypes::Contact) -> Contact {
        let id = self.contact_id_for(&contact.id);
        Contact {
            id,
            name: contact.title().unwrap_or_else(|| "Unknown".to_string()),
            phone_number: contact
                .phone_number
                .as_ref()
                .map(|p| p.to_string())
                .unwrap_or_default(),
            // Avatars are fetched as bytes on demand through the manager
            // handle; there is no URL to store here.
            avatar_url: None,
            color: color_for_uuid(&id),
        }
    }

    /// Convert a ftypes thread into a crate channel, loading the last
    /// message for the preview.
    ///
    /// Must be called on the backend runtime.
    pub async fn thread_to_channel(&self, thread: ftypes::Thread) -> Result<Channel> {
        let thread_id = thread.id();
        let id = self.channel_id_for_thread(&thread_id);
        let (name, is_group, participants) = match &thread {
            ftypes::Thread::Contact(contact) => (
                contact.title().unwrap_or_else(|| "Unknown".to_string()),
                false,
                vec![self.contact_id_for(&contact.id)],
            ),
            ftypes::Thread::Group(group) => (
                group.name.clone(),
                true,
                group
                    .members
                    .iter()
                    .map(|m| self.contact_id_for(&m.id))
                    .collect(),
            ),
        };
        let last_message = self.last_message(&thread_id).await?;
        Ok(Channel {
            id,
            name,
            avatar_url: None,
            is_group,
            participants,
            last_activity: last_message.as_ref().map(|m| m.timestamp),
            last_message,
            // Read state is not tracked by the backend; see the struct docs.
            unread_count: 0,
            is_muted: false,
            is_archived: false,
        })
    }

    /// Load the newest message of a thread, if any.
    ///
    /// Must be called on the backend runtime.
    async fn last_message(&self, thread_id: &ftypes::ThreadId) -> Result<Option<Message>> {
        // The store yields messages newest-first.
        let stream = self.inner.messages(*thread_id, ..).await.map_err(ftypes_err)?;
        futures::pin_mut!(stream);
        match stream.next().await {
            Some(Ok(rich)) => Ok(Some(self.rich_message_to_message(&rich))),
            Some(Err(e)) => {
                log::warn!("failed to load the last message of {thread_id:?}: {e}");
                Ok(None)
            }
            None => Ok(None),
        }
    }

    /// Reload a message by its ftypes id and convert it.
    ///
    /// Must be called on the backend runtime.
    pub async fn message_by_id(&self, id: &ftypes::MessageId) -> Result<Option<Message>> {
        Ok(self
            .inner
            .message(*id)
            .await
            .map_err(ftypes_err)?
            .map(|rich| self.rich_message_to_message(&rich)))
    }

    /// Reload a contact by its ftypes id and convert it.
    ///
    /// Must be called on the backend runtime.
    pub async fn contact_by_ftypes_id(
        &self,
        id: &ftypes::ContactId,
    ) -> Result<Option<Contact>> {
        Ok(self
            .inner
            .contact(*id)
            .await
            .map_err(ftypes_err)?
            .map(|c| self.contact_from_ftypes(&c)))
    }

    /// Reload a thread by its ftypes id and convert it to a channel.
    ///
    /// Must be called on the backend runtime.
    pub async fn channel_by_thread_id(&self, id: &ftypes::ThreadId) -> Result<Option<Channel>> {
        match self.inner.thread(*id).await.map_err(ftypes_err)? {
            Some(thread) => Ok(Some(self.thread_to_channel(thread).await?)),
            None => Ok(None),
        }
    }

    /// Run `f` on a tokio runtime.
    ///
    /// The sqlx-based store requires a tokio reactor, so calls coming from
    /// foreign executors (e.g. the GPUI main thread) are dispatched onto
    /// the backend runtime and awaited through a oneshot channel. Calls
    /// already on a tokio runtime run inline (which also avoids recursive
    /// dispatch when called from backend-thread code).
    async fn on_runtime<T, F, Fut>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(SignalStore) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T>> + Send,
    {
        if tokio::runtime::Handle::try_current().is_ok() {
            f(self.clone()).await
        } else {
            let (sender, receiver) = futures::channel::oneshot::channel();
            let store = self.clone();
            let _ = self.runtime.spawn(async move {
                let result = f(store).await;
                let _ = sender.send(result);
            });
            receiver
                .await
                .map_err(|_| anyhow!("the backend runtime is shut down"))?
        }
    }
}

impl Store for SignalStore {
    async fn list_channels(&self) -> Result<Vec<Channel>> {
        self.on_runtime(|store| async move {
            let threads = store.inner.threads().await.map_err(ftypes_err)?;
            let mut channels = Vec::with_capacity(threads.len());
            for thread in threads {
                match store.thread_to_channel(thread).await {
                    Ok(channel) => channels.push(channel),
                    Err(e) => log::warn!("failed to convert a thread to a channel: {e:#}"),
                }
            }
            // Newest activity first; channels without activity go last.
            channels.sort_by_key(|c| std::cmp::Reverse(c.last_activity));
            Ok(channels)
        })
        .await
    }

    async fn get_channel(&self, id: ChannelId) -> Result<Option<Channel>> {
        self.on_runtime(move |store| async move {
            let thread_id = store.thread_for_channel_id(id).await?;
            store.channel_by_thread_id(&thread_id).await
        })
        .await
    }

    async fn save_channel(&self, _channel: &Channel) -> Result<()> {
        // Channel persistence is owned by the real backend (fmanager and
        // presage update the store themselves); there is nothing to save
        // from the UI side.
        Ok(())
    }

    async fn list_messages(
        &self,
        channel_id: ChannelId,
        before: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        self.on_runtime(move |store| async move {
            let thread_id = store.thread_for_channel_id(channel_id).await?;
            let range = (
                Bound::Unbounded,
                before.map(Bound::Excluded).unwrap_or(Bound::Unbounded),
            );
            // The store yields messages newest-first; the stream is lazy,
            // so taking `limit` items stops the underlying batch queries.
            let stream = store
                .inner
                .messages(thread_id, range)
                .await
                .map_err(ftypes_err)?;
            futures::pin_mut!(stream);
            let mut messages = Vec::new();
            while messages.len() < limit {
                let Some(item) = stream.next().await else {
                    break;
                };
                match item {
                    Ok(rich) => messages.push(store.rich_message_to_message(&rich)),
                    Err(e) => log::warn!("failed to load a message: {e}"),
                }
            }
            messages.sort_by_key(|m| std::cmp::Reverse(m.timestamp));
            Ok(messages)
        })
        .await
    }

    async fn save_message(&self, _message: &Message) -> Result<()> {
        // Messages are persisted by fmanager itself: it stores every sent
        // and received message before notifying the client. There is
        // nothing to save from the UI side.
        Ok(())
    }

    async fn mark_channel_read(&self, _channel_id: ChannelId) -> Result<()> {
        // The ftypes store does not track read state (the GTK version
        // tracks it in the UI layer as well), so there is nothing to mark.
        Ok(())
    }

    async fn list_contacts(&self) -> Result<Vec<Contact>> {
        self.on_runtime(|store| async move {
            let contacts = store.inner.contacts().await.map_err(ftypes_err)?;
            let mut result: Vec<Contact> = contacts
                .iter()
                .map(|c| store.contact_from_ftypes(c))
                .collect();
            result.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(result)
        })
        .await
    }

    async fn get_contact(&self, id: ContactId) -> Result<Option<Contact>> {
        self.on_runtime(move |store| async move {
            let ftypes_id = store.ftypes_contact_for_id(id).await?;
            if let Some(contact) = store.contact_by_ftypes_id(&ftypes_id).await? {
                return Ok(Some(contact));
            }
            // The contact may only be known as a group member; search all
            // contacts by account uuid as a fallback.
            let contacts = store.inner.contacts().await.map_err(ftypes_err)?;
            Ok(contacts
                .iter()
                .find(|c| contact_id_to_uuid(&c.id) == id)
                .map(|c| store.contact_from_ftypes(c)))
        })
        .await
    }

    async fn save_contact(&self, _contact: &Contact) -> Result<()> {
        // Contacts are owned by the backend (presage syncs them); UI-side
        // changes cannot be persisted through ftypes.
        Ok(())
    }

    async fn clear(&self) -> Result<()> {
        self.on_runtime(|store| async move {
            store.inner.clear_contents().await.map_err(ftypes_err)?;
            store.inner.clear_registration().await.map_err(ftypes_err)?;
            Ok(())
        })
        .await
    }
}

// --- Setup decision types -------------------------------------------------

/// The decision the user takes while setup is pending, including the data
/// the real backend needs.
///
/// Unlike the demo [`SetupDecision`] (which carries no payload), the real
/// [`fmanager::SetupDecision`] requires a phone number and captcha for
/// registration, or a device name for linking.
#[derive(Clone, Debug)]
pub enum SignalSetupDecision {
    /// Register this device as the primary device (phone number + SMS).
    Register {
        /// The phone number to register, e.g. `+1 415 555 2671`.
        phone_number: String,
        /// The captcha token from
        /// <https://signalcaptchas.org/challenge/generate.html>; a full
        /// `signalcaptcha://` link is also accepted (the prefix is
        /// stripped, mirroring the GTK version).
        captcha: String,
    },
    /// Link this device as a secondary device (QR code scan).
    Link {
        /// The name shown for this device in the linked-devices list.
        device_name: String,
    },
}

impl SignalSetupDecision {
    /// Convert to the backend's setup decision, using the production
    /// Signal servers (mirroring the GTK default).
    pub fn to_fmanager(&self) -> Result<fmanager::SetupDecision> {
        Ok(match self {
            SignalSetupDecision::Register {
                phone_number,
                captcha,
            } => {
                let phone_number: ftypes::PhoneNumber = phone_number
                    .parse()
                    .map_err(|_| anyhow!("invalid phone number: {phone_number}"))?;
                let captcha = captcha
                    .strip_prefix("signalcaptcha://")
                    .unwrap_or(captcha);
                fmanager::SetupDecision::Register(fmanager::RegisterSetup {
                    servers: ftypes::SignalServers::Production,
                    phone_number,
                    captcha: captcha.to_string(),
                })
            }
            SignalSetupDecision::Link { device_name } => {
                fmanager::SetupDecision::Link(fmanager::LinkSetup {
                    servers: ftypes::SignalServers::Production,
                    device_name: device_name.clone(),
                })
            }
        })
    }
}

/// Map a backend setup decision to the demo [`SetupDecision`], dropping the
/// payload (e.g. to display which flow is in progress).
pub fn setup_decision_from_fmanager(decision: &fmanager::SetupDecision) -> SetupDecision {
    match decision {
        fmanager::SetupDecision::Register(_) => SetupDecision::RegisterPrimary,
        fmanager::SetupDecision::Link(_) => SetupDecision::LinkSecondary,
    }
}

// --- Shared state ---------------------------------------------------------

/// Internal state of the manager.
struct SharedState {
    setup: SetupState,
    connection: ConnectionState,
}

/// State shared between the UI-facing [`SignalManager`] handle, the
/// backend thread and the [`SignalClientBridge`].
struct Shared {
    state: Mutex<SharedState>,
    subscribers: Mutex<Vec<mpsc::Sender<BackendEvent>>>,
    pending_setup_decision:
        Mutex<Option<futures::channel::oneshot::Sender<fmanager::SetupDecision>>>,
    pending_confirmation_code: Mutex<Option<futures::channel::oneshot::Sender<String>>>,
    handle: Mutex<Option<fmanager::ManagerHandle<fstore::DirectPresageWrapperStore>>>,
    store: Mutex<Option<SignalStore>>,
    runtime: Mutex<Option<tokio::runtime::Handle>>,
    own_contact_id: Mutex<Option<ContactId>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            state: Mutex::new(SharedState {
                setup: SetupState::Pending,
                connection: ConnectionState::Disconnected,
            }),
            subscribers: Mutex::new(Vec::new()),
            pending_setup_decision: Mutex::new(None),
            pending_confirmation_code: Mutex::new(None),
            handle: Mutex::new(None),
            store: Mutex::new(None),
            runtime: Mutex::new(None),
            own_contact_id: Mutex::new(None),
        }
    }

    /// Broadcast an event to all subscribers; disconnected subscribers are
    /// dropped. (Mirrors the private `EventBus` in [`super::manager`].)
    fn emit(&self, event: &BackendEvent) {
        self.subscribers
            .lock()
            .unwrap()
            .retain(|tx| tx.send(event.clone()).is_ok());
    }

    fn subscribe(&self) -> mpsc::Receiver<BackendEvent> {
        let (tx, rx) = mpsc::channel();
        self.subscribers.lock().unwrap().push(tx);
        rx
    }

    fn setup_state(&self) -> SetupState {
        self.state.lock().unwrap().setup.clone()
    }

    fn connection_state(&self) -> ConnectionState {
        self.state.lock().unwrap().connection
    }

    fn set_setup_state(&self, state: SetupState) {
        self.state.lock().unwrap().setup = state.clone();
        self.emit(&BackendEvent::SetupResult(state));
    }

    fn set_connection_state(&self, state: ConnectionState) {
        self.state.lock().unwrap().connection = state;
        self.emit(&BackendEvent::ConnectionChanged(state));
    }

    fn store(&self) -> Result<SignalStore> {
        self.store
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("the backend is not initialized yet"))
    }

    fn handle(&self) -> Result<fmanager::ManagerHandle<fstore::DirectPresageWrapperStore>> {
        self.handle
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("setup is not complete yet"))
    }

    fn runtime(&self) -> Result<tokio::runtime::Handle> {
        self.runtime
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("the backend is not started"))
    }

    /// Run `f` on the backend tokio runtime, dispatching via
    /// `Handle::spawn` + oneshot when the caller is on a foreign executor
    /// (e.g. the GPUI main thread). Calls already on a tokio runtime run
    /// inline.
    async fn on_runtime<T, F, Fut>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<T>> + Send,
    {
        let runtime = self.runtime()?;
        if tokio::runtime::Handle::try_current().is_ok() {
            f().await
        } else {
            let (sender, receiver) = futures::channel::oneshot::channel();
            let _ = runtime.spawn(async move {
                let result = f().await;
                let _ = sender.send(result);
            });
            receiver
                .await
                .map_err(|_| anyhow!("the backend runtime is shut down"))?
        }
    }
}

// --- SignalClient bridge --------------------------------------------------

/// Bridges the [`fmanager::SignalClient`] callbacks (invoked on the backend
/// thread) to the UI-facing [`Shared`] state and [`BackendEvent`] bus.
///
/// This replaces the glib signal emissions of the GTK version: setup
/// requests become [`SetupState`] changes plus oneshot senders that the UI
/// answers through [`SignalManager`], and messages/errors become
/// [`BackendEvent`]s.
struct SignalClientBridge {
    shared: Arc<Shared>,
    store: SignalStore,
}

impl fmanager::SignalClient<fstore::DirectPresageWrapperStore> for SignalClientBridge {
    fn request_setup_decision(
        &self,
    ) -> impl Future<Output = fmanager::SetupDecision> {
        let (sender, receiver) = futures::channel::oneshot::channel();
        *self.shared.pending_setup_decision.lock().unwrap() = Some(sender);
        self.shared.set_connection_state(ConnectionState::Connecting);
        self.shared.set_setup_state(SetupState::Pending);
        async move {
            receiver.await.unwrap_or_else(|_| {
                // The UI dropped the request (e.g. it was shut down);
                // fall back to linking so the backend does not hang.
                log::error!(
                    "the UI dropped the setup decision request; falling back to linking"
                );
                fmanager::SetupDecision::Link(fmanager::LinkSetup {
                    servers: ftypes::SignalServers::Production,
                    device_name: DEFAULT_DEVICE_NAME.to_string(),
                })
            })
        }
    }

    fn request_qrcode_scan(&self, url: url::Url) -> impl Future<Output = ()> {
        self.shared
            .set_setup_state(SetupState::DisplayLinkQR(url.to_string()));
        std::future::ready(())
    }

    fn request_confirmation_code(&self) -> impl Future<Output = String> {
        let (sender, receiver) = futures::channel::oneshot::channel();
        *self.shared.pending_confirmation_code.lock().unwrap() = Some(sender);
        self.shared.set_setup_state(SetupState::Confirm);
        async move { receiver.await.unwrap_or_default() }
    }

    fn setup_complete(
        &self,
        handle: fmanager::ManagerHandle<fstore::DirectPresageWrapperStore>,
    ) -> impl Future<Output = ()> {
        log::info!("received setup-complete from the backend");
        let own_account_id = handle.own_account_id();
        self.store.set_own_account_id(own_account_id);
        *self.shared.own_contact_id.lock().unwrap() = Some(own_account_id.0.raw_uuid());
        *self.shared.handle.lock().unwrap() = Some(handle);
        self.shared.set_setup_state(SetupState::Finished);
        std::future::ready(())
    }

    fn queue_empty(&self) -> impl Future<Output = ()> {
        log::info!("received queue-empty from the backend");
        self.shared.set_connection_state(ConnectionState::Connected);
        std::future::ready(())
    }

    fn error(&self, error: ftypes::Error) -> impl Future<Output = ()> {
        if error.kind() == ftypes::ErrorKind::NoInternet {
            // Transient; mirroring the GTK version, which does not surface
            // these as error signals.
            log::warn!("backend error (no internet): {error}");
        } else {
            log::error!("backend error: {error}");
            self.shared.emit(&BackendEvent::Error(error.to_string()));
        }
        std::future::ready(())
    }

    fn on_message(&self, message: ftypes::ReceivedMessage) -> impl Future<Output = ()> {
        let shared = self.shared.clone();
        let store = self.store.clone();
        async move {
            if let Err(e) = handle_received_message(&shared, &store, message).await {
                log::error!("failed to handle a received message: {e:#}");
            }
        }
    }
}

/// Handle a message received from the backend, converting it to crate
/// models and emitting the corresponding events.
///
/// Mirrors `Manager::on_message_maybe_pending` from the GTK version. Runs
/// on the backend thread. Note that fmanager has already persisted the
/// message before invoking this callback.
///
/// Subscribers should treat [`BackendEvent::NewMessage`] as an upsert
/// keyed by message id: amendments (receipts, edits, deletions) re-emit
/// already-known messages with updated content.
async fn handle_received_message(
    shared: &Arc<Shared>,
    store: &SignalStore,
    message: ftypes::ReceivedMessage,
) -> Result<()> {
    if let Some(rich) = message.as_rich_message() {
        log::trace!("received a rich message {:?}", rich.id);
        let message = store.rich_message_to_message(&rich);
        shared.emit(&BackendEvent::NewMessage(message));

        // Update the channel preview (last message / activity).
        match store.channel_by_thread_id(&rich.thread).await {
            Ok(Some(channel)) => shared.emit(&BackendEvent::ChannelUpdated(channel)),
            Ok(None) => log::warn!("received a message for an unknown thread"),
            Err(e) => log::warn!("failed to reload the channel of a message: {e:#}"),
        }
    } else if let Some(amendment) = message.as_amendment_message() {
        log::trace!("received an amendment message {:?}", amendment.id);
        // Receipts, edits and deletions amend already-known messages;
        // reload them so the UI can update status and body.
        for amended_id in amendment.amends() {
            match store.message_by_id(&amended_id).await {
                Ok(Some(message)) => {
                    shared.emit(&BackendEvent::NewMessage(message));
                }
                Ok(None) => log::trace!("amendment for an unknown message; ignoring"),
                Err(e) => log::warn!("failed to reload an amended message: {e:#}"),
            }
        }
    } else {
        match &message.content {
            ftypes::ReceivedMessageContent::Meta(ftypes::MetaMessageContent::ContactChange(
                change,
            )) => {
                if let Ok(Some(contact)) = store.contact_by_ftypes_id(&change.contact).await {
                    shared.emit(&BackendEvent::ContactUpdated(contact));
                }
                // The 1:1 channel with this contact may have changed too.
                let thread = ftypes::ThreadId::Contact(change.contact.account_id);
                if let Ok(Some(channel)) = store.channel_by_thread_id(&thread).await {
                    shared.emit(&BackendEvent::ChannelUpdated(channel));
                }
            }
            ftypes::ReceivedMessageContent::Meta(ftypes::MetaMessageContent::GroupChange(
                change,
            )) => {
                let thread = ftypes::ThreadId::Group(change.group);
                if let Ok(Some(channel)) = store.channel_by_thread_id(&thread).await {
                    shared.emit(&BackendEvent::ChannelUpdated(channel));
                }
            }
            // Typing notifications, pins and session resets are not modeled
            // by the crate types yet; ignore them (like the GTK version
            // does for messages it cannot handle).
            other => log::trace!("ignoring a meta message: {other:?}"),
        }
    }
    Ok(())
}

// --- Backend thread -------------------------------------------------------

/// Query the encryption password from the macOS keychain, storing a newly
/// generated one if none exists.
///
/// Mirrors `encryption_password` from the GTK version (which uses
/// libsecret via oo7); the GPUI port uses the `keyring` crate with the
/// apple-native backend. This function blocks, so it must be run via
/// [`tokio::task::spawn_blocking`].
fn encryption_password() -> Result<String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT)
        .map_err(|e| anyhow!("failed to open the keychain: {e}"))?;
    match entry.get_password() {
        Ok(password) => Ok(password),
        Err(keyring::Error::NoEntry) => {
            // Generate a new 64-character secret from UUIDv4 randomness
            // (the `rand` crate is not a dependency).
            let password = format!(
                "{}{}",
                Uuid::new_v4().simple(),
                Uuid::new_v4().simple()
            );
            entry
                .set_password(&password)
                .map_err(|e| anyhow!("failed to store the encryption password: {e}"))?;
            Ok(password)
        }
        Err(e) => Err(anyhow!("failed to query the encryption password: {e}")),
    }
}

/// Entry point of the backend thread: open the store, then run the
/// fmanager receive loop until shutdown.
async fn run_backend(shared: Arc<Shared>, data_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(data_dir)
        .with_context(|| format!("failed to create data directory {}", data_dir.display()))?;

    let password = tokio::task::spawn_blocking(encryption_password)
        .await
        .context("failed to join the keyring task")?
        .context("failed to query the encryption password")?;

    let path = data_dir.join("db.sqlite");
    let path = path
        .to_str()
        .ok_or_else(|| anyhow!("the store path is not valid UTF-8"))?;
    log::info!("opening the Signal store at {path}");
    let inner = fstore::DirectPresageWrapperStore::new(path, Some(&password))
        .await
        .map_err(ftypes_err)?;

    // The store handed to fmanager and the one wrapped by `SignalStore`
    // are clones sharing the same underlying connection pool.
    let store = SignalStore::new(inner.clone(), tokio::runtime::Handle::current());
    *shared.store.lock().unwrap() = Some(store.clone());

    let bridge = SignalClientBridge {
        shared: shared.clone(),
        store,
    };
    let manager = fmanager::Manager::new(inner, bridge);
    log::info!("starting the fmanager receive loop");
    manager.receive().await.map_err(ftypes_err)?;
    Ok(())
}

// --- SignalManager --------------------------------------------------------

/// A backend manager wrapping the real Signal client (`fmanager`).
///
/// Mirrors the API of the demo [`super::Manager`] but delegates to the
/// actual Signal protocol implementation:
///
/// - channels, messages and contacts are loaded from the real Signal
///   database through [`SignalStore`],
/// - sending goes through `fmanager::ManagerHandle::send_text_message`,
/// - the setup flow is driven by the backend: when registration is
///   required, the bridge emits [`SetupState::Pending`] and the UI answers
///   with [`SignalManager::submit_setup_decision`]; the linking URL arrives
///   as [`SetupState::DisplayLinkQR`] and the SMS code request as
///   [`SetupState::Confirm`],
/// - received messages, channel/contact changes and errors are broadcast
///   as [`BackendEvent`]s (subscribe via [`SignalManager::subscribe`]).
///
/// Unlike the demo manager, setup starts automatically when the backend
/// finds no existing registration — there is no `begin_setup` call.
///
/// Cloning is cheap; all clones share the same backend thread, store and
/// event bus.
#[derive(Clone)]
pub struct SignalManager {
    shared: Arc<Shared>,
}

impl SignalManager {
    /// Start the backend thread and open the Signal store in `data_dir`.
    ///
    /// The store database lives at `data_dir/db.sqlite`, encrypted with a
    /// password stored in the macOS keychain (created on first run). The
    /// backend immediately starts connecting to Signal; if no registration
    /// exists, a setup decision is requested via the event bus.
    pub fn start(data_dir: &Path) -> Result<Self> {
        let shared = Arc::new(Shared::new());

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .thread_name("flare-backend-worker")
            .build()
            .context("failed to build the backend tokio runtime")?;
        *shared.runtime.lock().unwrap() = Some(runtime.handle().clone());

        let thread_shared = shared.clone();
        let data_dir = data_dir.to_owned();
        std::thread::Builder::new()
            .name("flare-backend".to_string())
            .spawn(move || {
                // fmanager uses `tokio::task::spawn_local` internally, so
                // its receive loop must run inside a `LocalSet`.
                let local = tokio::task::LocalSet::new();
                let result =
                    runtime.block_on(local.run_until(run_backend(thread_shared.clone(), &data_dir)));
                if let Err(e) = result {
                    log::error!("the backend thread exited with an error: {e:#}");
                    thread_shared.emit(&BackendEvent::Error(format!("backend exited: {e:#}")));
                }
            })
            .context("failed to spawn the backend thread")?;

        Ok(Self { shared })
    }

    /// Subscribe to backend events.
    ///
    /// This replaces connecting to glib signals in the GTK version. Events
    /// are delivered in order; the receiver is unbounded.
    pub fn subscribe(&self) -> mpsc::Receiver<BackendEvent> {
        self.shared.subscribe()
    }

    /// Current state of the setup state machine.
    pub fn setup_state(&self) -> SetupState {
        self.shared.setup_state()
    }

    /// Current connection state.
    pub fn connection_state(&self) -> ConnectionState {
        self.shared.connection_state()
    }

    /// Whether setup has completed.
    pub fn is_setup_finished(&self) -> bool {
        self.setup_state() == SetupState::Finished
    }

    /// The contact id of the local user, once setup has completed.
    pub fn own_contact_id(&self) -> Option<ContactId> {
        *self.shared.own_contact_id.lock().unwrap()
    }

    // --- Setup ---

    /// Submit the user's setup decision, answering the backend's setup
    /// request ([`SetupState::Pending`]).
    ///
    /// This replaces answering the oneshot sender inside `SetupResult::Pending`
    /// of the GTK version. For registration, the backend will next request
    /// an SMS confirmation code ([`SetupState::Confirm`]); for linking, it
    /// will emit the linking URL ([`SetupState::DisplayLinkQR`]).
    pub async fn submit_setup_decision(&self, decision: SignalSetupDecision) -> Result<()> {
        let decision = decision.to_fmanager()?;
        let sender = self
            .shared
            .pending_setup_decision
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| anyhow!("no setup decision was requested by the backend"))?;
        sender
            .send(decision)
            .map_err(|_| anyhow!("the backend dropped the setup decision request"))
    }

    /// Submit the SMS confirmation code, answering the backend's code
    /// request ([`SetupState::Confirm`]).
    pub async fn submit_confirmation_code(&self, code: String) -> Result<()> {
        let sender = self
            .shared
            .pending_confirmation_code
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| anyhow!("no confirmation code was requested by the backend"))?;
        sender
            .send(code)
            .map_err(|_| anyhow!("the backend dropped the confirmation code request"))
    }

    // --- Channels & messages ---

    /// List all available channels, sorted by last activity (newest first).
    pub async fn list_channels(&self) -> Result<Vec<Channel>> {
        self.shared.store()?.list_channels().await
    }

    /// Load messages of a channel, newest first.
    ///
    /// `before` can be used to paginate towards older messages; at most
    /// `limit` messages are returned.
    pub async fn get_messages(
        &self,
        channel_id: ChannelId,
        before: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        self.shared
            .store()?
            .list_messages(channel_id, before, limit)
            .await
    }

    /// Send a text message to a channel.
    ///
    /// Returns the pending message (with [`MessageStatus::Sending`]) for
    /// immediate display; the backend will emit [`BackendEvent::NewMessage`]
    /// once the message has been processed, and further updates as delivery
    /// and read receipts arrive. Send failures are reported as
    /// [`BackendEvent::Error`].
    pub async fn send_message(&self, channel_id: ChannelId, body: String) -> Result<Message> {
        let store = self.shared.store()?;
        let handle = self.shared.handle()?;
        self.shared
            .on_runtime(move || async move {
                let thread_id = store.thread_for_channel_id(channel_id).await?;
                let received = handle
                    .send_text_message(
                        thread_id,
                        ftypes::TextMessage {
                            body: Some(body),
                            attachments: vec![],
                            quote: None,
                            body_ranges: vec![],
                            previews: vec![],
                            contacts: vec![],
                            is_view_once: false,
                        },
                    )
                    .await;
                let rich = received
                    .as_rich_message()
                    .ok_or_else(|| anyhow!("the sent message was not a text message"))?;
                let mut message = store.rich_message_to_message(&rich);
                // The message has not been acknowledged by the server yet.
                message.status = MessageStatus::Sending;
                Ok(message)
            })
            .await
    }

    /// Mark all messages in a channel as read.
    ///
    /// The real backend does not track read state, so this only re-emits
    /// the current channel state (mirroring the demo manager's behavior).
    pub async fn mark_read(&self, channel_id: ChannelId) -> Result<()> {
        let store = self.shared.store()?;
        store.mark_channel_read(channel_id).await?;
        if let Some(channel) = store.get_channel(channel_id).await? {
            self.shared.emit(&BackendEvent::ChannelUpdated(channel));
        }
        Ok(())
    }

    // --- Contacts ---

    /// List all known contacts.
    pub async fn list_contacts(&self) -> Result<Vec<Contact>> {
        self.shared.store()?.list_contacts().await
    }

    // --- Devices ---

    /// List linked devices.
    pub async fn devices(&self) -> Result<Vec<DeviceInfo>> {
        let handle = self.shared.handle()?;
        self.shared
            .on_runtime(move || async move {
                let devices = handle.linked_devices().await.map_err(ftypes_err)?;
                Ok(devices.iter().map(device_info_from_ftypes).collect())
            })
            .await
    }

    // --- Lifecycle ---

    /// Remove all stored data and reset the setup state.
    ///
    /// Mirrors `Manager::clear_registration` in the GTK version.
    pub async fn clear_registration(&self) -> Result<()> {
        self.shared.store()?.clear().await?;
        *self.shared.handle.lock().unwrap() = None;
        *self.shared.own_contact_id.lock().unwrap() = None;
        self.shared.set_setup_state(SetupState::Pending);
        self.shared.set_connection_state(ConnectionState::Disconnected);
        Ok(())
    }

    /// Shut down the backend receive loop.
    ///
    /// After this, the backend thread exits and further calls fail.
    pub async fn shutdown(&self) -> Result<()> {
        let handle = self.shared.handle()?;
        self.shared
            .on_runtime(move || async move {
                handle.shutdown_receive().await;
                Ok(())
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZero;

    use super::*;

    #[test]
    fn thread_id_mapping_is_deterministic() {
        let account = ftypes::AccountId::from_raw(Uuid::from_u128(42));
        let thread = ftypes::ThreadId::Contact(account);
        // Contact threads map to the account's ACI uuid directly.
        assert_eq!(thread_id_to_uuid(&thread), Uuid::from_u128(42));

        let group = ftypes::ThreadId::Group(ftypes::GroupId([7u8; 32]));
        assert_eq!(thread_id_to_uuid(&group), thread_id_to_uuid(&group));
        assert_ne!(thread_id_to_uuid(&group), Uuid::from_u128(0));
        // Contact and group id spaces do not overlap for these inputs.
        assert_ne!(thread_id_to_uuid(&group), thread_id_to_uuid(&thread));
    }

    #[test]
    fn message_id_mapping_is_deterministic_and_distinct() {
        let sender = ftypes::AccountId::from_raw(Uuid::from_u128(1));
        let timestamp = DateTime::from_timestamp_millis(1_700_000_000_000).unwrap();
        let a = ftypes::MessageId {
            sender,
            timestamp,
            sub_id: ftypes::MessageSubId::Primary,
        };
        let b = ftypes::MessageId {
            sender,
            timestamp,
            sub_id: ftypes::MessageSubId::Other(NonZero::new(1).unwrap()),
        };
        let c = ftypes::MessageId {
            sender,
            timestamp: timestamp + chrono::Duration::milliseconds(1),
            sub_id: ftypes::MessageSubId::Primary,
        };
        assert_eq!(message_id_to_uuid(&a), message_id_to_uuid(&a));
        assert_ne!(message_id_to_uuid(&a), message_id_to_uuid(&b));
        assert_ne!(message_id_to_uuid(&a), message_id_to_uuid(&c));
    }

    #[test]
    fn contact_colors_are_deterministic() {
        let id = Uuid::from_u128(5);
        assert_eq!(color_for_uuid(&id), color_for_uuid(&id));
        assert!(CONTACT_COLORS.contains(&color_for_uuid(&id)));
    }

    #[test]
    fn setup_decision_mapping_drops_payload() {
        let register = fmanager::SetupDecision::Register(fmanager::RegisterSetup {
            servers: ftypes::SignalServers::Production,
            phone_number: "+14155552671".parse().unwrap(),
            captcha: "token".to_string(),
        });
        assert_eq!(
            setup_decision_from_fmanager(&register),
            SetupDecision::RegisterPrimary
        );

        let link = fmanager::SetupDecision::Link(fmanager::LinkSetup {
            servers: ftypes::SignalServers::Production,
            device_name: "Flare".to_string(),
        });
        assert_eq!(
            setup_decision_from_fmanager(&link),
            SetupDecision::LinkSecondary
        );
    }

    #[test]
    fn signal_setup_decision_converts_to_fmanager() {
        let link = SignalSetupDecision::Link {
            device_name: "Flare GPUI".to_string(),
        };
        match link.to_fmanager().unwrap() {
            fmanager::SetupDecision::Link(link) => {
                assert_eq!(link.device_name, "Flare GPUI");
            }
            _ => panic!("expected a link decision"),
        }

        let register = SignalSetupDecision::Register {
            phone_number: "+14155552671".to_string(),
            captcha: "signalcaptcha://token".to_string(),
        };
        match register.to_fmanager().unwrap() {
            fmanager::SetupDecision::Register(register) => {
                // The signalcaptchas:// prefix is stripped.
                assert_eq!(register.captcha, "token");
            }
            _ => panic!("expected a register decision"),
        }

        let invalid = SignalSetupDecision::Register {
            phone_number: "not-a-number".to_string(),
            captcha: "token".to_string(),
        };
        assert!(invalid.to_fmanager().is_err());
    }
}
