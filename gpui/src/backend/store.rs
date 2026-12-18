//! Persistence abstraction for channels, messages and contacts.
//!
//! Mirrors the role of `fstore::DirectPresageWrapperStore` in the GTK
//! version (`src/backend/manager.rs`), but expressed purely in terms of
//! [`crate::models`] types — no glib, no GTK, no `ftypes`.
//!
//! The trait is async so that a wrapper around the real
//! `fstore::DirectPresageWrapperStore` can be plugged in later (when the
//! `fstore` dependency in `Cargo.toml` is uncommented) without changing
//! the trait surface or any UI code.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::models::{Channel, ChannelId, Contact, ContactId, Message, MessageStatus};

/// Abstraction over message/channel persistence.
///
/// Currently implemented by [`MemoryStore`] for demo/testing. Later a
/// `FstoreWrapper` struct can implement this trait by delegating to
/// `fstore::DirectPresageWrapperStore`; the [`Manager`](super::Manager)
/// and all views only depend on this trait.
///
/// Note: `async fn` in traits is not object-safe, so the manager is
/// generic over `S: Store` (static dispatch) rather than using
/// `Arc<dyn Store>`. If dynamic dispatch is ever needed, switch the
/// methods to return `Pin<Box<dyn Future<...> + Send>>`.
#[allow(async_fn_in_trait)]
pub trait Store: Send + Sync {
    /// List all known channels, sorted by last activity (newest first).
    async fn list_channels(&self) -> Result<Vec<Channel>>;

    /// Fetch a single channel by id.
    async fn get_channel(&self, id: ChannelId) -> Result<Option<Channel>>;

    /// Insert or update a channel.
    async fn save_channel(&self, channel: &Channel) -> Result<()>;

    /// List messages of a channel, newest first.
    ///
    /// If `before` is set, only messages older than that timestamp are
    /// returned (used for pagination, mirroring `Manager::messages` in
    /// the GTK version). At most `limit` messages are returned.
    async fn list_messages(
        &self,
        channel_id: ChannelId,
        before: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<Message>>;

    /// Insert or update a message.
    async fn save_message(&self, message: &Message) -> Result<()>;

    /// Mark a channel as read: resets its unread counter.
    async fn mark_channel_read(&self, channel_id: ChannelId) -> Result<()>;

    /// List all known contacts.
    async fn list_contacts(&self) -> Result<Vec<Contact>>;

    /// Fetch a single contact by id.
    async fn get_contact(&self, id: ContactId) -> Result<Option<Contact>>;

    /// Insert or update a contact.
    async fn save_contact(&self, contact: &Contact) -> Result<()>;

    /// Delete all stored data (used when clearing the registration,
    /// mirroring `Manager::clear_registration` in the GTK version).
    async fn clear(&self) -> Result<()>;
}

/// In-memory [`Store`] implementation for demo/testing.
///
/// This replaces the `screenshot`/`dummy.rs` backend of the GTK version.
/// All state is behind mutexes; no lock is held across an `.await`.
#[derive(Default)]
pub struct MemoryStore {
    channels: Mutex<HashMap<ChannelId, Channel>>,
    /// Messages per channel, kept sorted by timestamp ascending.
    messages: Mutex<HashMap<ChannelId, Vec<Message>>>,
    contacts: Mutex<HashMap<ContactId, Contact>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a store pre-filled with demo data.
    ///
    /// Mirrors `src/backend/dummy.rs` from the GTK version: a "Flare"
    /// group channel plus three 1:1 channels, with a few messages each.
    pub fn with_demo_data() -> Self {
        let store = Self::new();

        let contacts = demo_contacts();
        for contact in &contacts {
            store
                .contacts
                .lock()
                .unwrap()
                .insert(contact.id, contact.clone());
        }

        let own = demo_own_contact_id();
        let (channels, messages) = demo_channels_and_messages(&contacts, own);
        for channel in &channels {
            store
                .channels
                .lock()
                .unwrap()
                .insert(channel.id, channel.clone());
        }
        for (channel_id, msgs) in messages {
            store.messages.lock().unwrap().insert(channel_id, msgs);
        }

        store
    }
}

impl Store for MemoryStore {
    async fn list_channels(&self) -> Result<Vec<Channel>> {
        let channels = self.channels.lock().unwrap();
        let mut result: Vec<Channel> = channels.values().cloned().collect();
        // Newest activity first; channels without activity go last.
        result.sort_by_key(|c| std::cmp::Reverse(c.last_activity));
        Ok(result)
    }

    async fn get_channel(&self, id: ChannelId) -> Result<Option<Channel>> {
        Ok(self.channels.lock().unwrap().get(&id).cloned())
    }

    async fn save_channel(&self, channel: &Channel) -> Result<()> {
        self.channels
            .lock()
            .unwrap()
            .insert(channel.id, channel.clone());
        Ok(())
    }

    async fn list_messages(
        &self,
        channel_id: ChannelId,
        before: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<Message>> {
        let messages = self.messages.lock().unwrap();
        let empty = Vec::new();
        let channel_messages = messages.get(&channel_id).unwrap_or(&empty);

        // Newest first, optionally paginated, limited.
        let result = channel_messages
            .iter()
            .rev()
            .filter(|m| before.is_none_or(|b| m.timestamp < b))
            .take(limit)
            .cloned()
            .collect();
        Ok(result)
    }

    async fn save_message(&self, message: &Message) -> Result<()> {
        let mut messages = self.messages.lock().unwrap();
        let channel_messages = messages.entry(message.channel_id).or_default();

        match channel_messages.binary_search_by_key(&message.timestamp, |m| m.timestamp) {
            // Replace an existing message with the same timestamp.
            Ok(idx) if channel_messages[idx].id == message.id => {
                channel_messages[idx] = message.clone();
            }
            Ok(idx) => channel_messages.insert(idx, message.clone()),
            Err(idx) => channel_messages.insert(idx, message.clone()),
        }
        Ok(())
    }

    async fn mark_channel_read(&self, channel_id: ChannelId) -> Result<()> {
        let mut channels = self.channels.lock().unwrap();
        if let Some(channel) = channels.get_mut(&channel_id) {
            channel.unread_count = 0;
        }
        Ok(())
    }

    async fn list_contacts(&self) -> Result<Vec<Contact>> {
        let contacts = self.contacts.lock().unwrap();
        let mut result: Vec<Contact> = contacts.values().cloned().collect();
        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }

    async fn get_contact(&self, id: ContactId) -> Result<Option<Contact>> {
        Ok(self.contacts.lock().unwrap().get(&id).cloned())
    }

    async fn save_contact(&self, contact: &Contact) -> Result<()> {
        self.contacts
            .lock()
            .unwrap()
            .insert(contact.id, contact.clone());
        Ok(())
    }

    async fn clear(&self) -> Result<()> {
        self.channels.lock().unwrap().clear();
        self.messages.lock().unwrap().clear();
        self.contacts.lock().unwrap().clear();
        Ok(())
    }
}

/// Contact id of the local user in the demo data.
///
/// Deterministic (like `Uuid::from_u128(0)` in `dummy.rs`) so that demo
/// messages sent by the local user can be attributed correctly.
pub fn demo_own_contact_id() -> ContactId {
    Uuid::from_u128(0)
}

fn demo_contacts() -> Vec<Contact> {
    vec![
        Contact {
            id: demo_own_contact_id(),
            name: "You".to_string(),
            phone_number: "+1 555 0100".to_string(),
            avatar_url: None,
            color: 0x8e8e93,
        },
        Contact {
            id: Uuid::from_u128(1),
            name: "Test1".to_string(),
            phone_number: "+1 555 0101".to_string(),
            avatar_url: None,
            color: 0x3e63dd,
        },
        Contact {
            id: Uuid::from_u128(2),
            name: "Test2".to_string(),
            phone_number: "+1 555 0102".to_string(),
            avatar_url: None,
            color: 0xe5484d,
        },
        Contact {
            id: Uuid::from_u128(3),
            name: "Test3".to_string(),
            phone_number: "+1 555 0103".to_string(),
            avatar_url: None,
            color: 0x30a46c,
        },
        Contact {
            id: Uuid::from_u128(4),
            name: "Fun1".to_string(),
            phone_number: "+1 555 0104".to_string(),
            avatar_url: None,
            color: 0xf76b15,
        },
        Contact {
            id: Uuid::from_u128(5),
            name: "Fun2".to_string(),
            phone_number: "+1 555 0105".to_string(),
            avatar_url: None,
            color: 0x8e4ec6,
        },
        Contact {
            id: Uuid::from_u128(6),
            name: "Fun3".to_string(),
            phone_number: "+1 555 0106".to_string(),
            avatar_url: None,
            color: 0x0091ff,
        },
    ]
}

/// Build the demo channels and their messages.
///
/// Returns the channels (with `last_message`/`last_activity` already
/// populated) and the messages grouped by channel id, sorted ascending.
fn demo_channels_and_messages(
    contacts: &[Contact],
    own: ContactId,
) -> (Vec<Channel>, Vec<(ChannelId, Vec<Message>)>) {
    let now = Utc::now();
    let contact = |n: u128| contacts[n as usize].id;

    let group_id = Uuid::from_u128(100);
    let fun1_id = Uuid::from_u128(101);
    let fun2_id = Uuid::from_u128(102);
    let fun3_id = Uuid::from_u128(103);

    let msg = |channel_id: ChannelId,
                   sender: ContactId,
                   minutes_ago: i64,
                   body: &str,
                   reply_to: Option<uuid::Uuid>| {
        let outgoing = sender == own;
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: sender,
            body: body.to_string(),
            timestamp: now - Duration::minutes(minutes_ago),
            is_outgoing: outgoing,
            status: if outgoing {
                MessageStatus::Read
            } else {
                MessageStatus::Delivered
            },
            attachments: vec![],
            reply_to,
        }
    };

    // Group channel "Flare" — mirrors `main_thread()` in dummy.rs.
    let announcement = msg(group_id, contact(1), 60, "Test Message", None);
    let announcement_id = announcement.id;
    let group_messages = vec![
        announcement,
        msg(group_id, contact(2), 59, "Noice", None),
        msg(group_id, contact(3), 58, "Reply", Some(announcement_id)),
        msg(group_id, own, 57, "Welcome everyone!", None),
    ];

    // 1:1 channels — mirror `fun_thread_1..3()` in dummy.rs.
    let fun1_messages = vec![msg(fun1_id, contact(4), 10, "Fun1", None)];
    let fun2_messages = vec![msg(fun2_id, contact(5), 20, "Fun2", None)];
    let fun3_messages = vec![msg(fun3_id, contact(6), 30, "Fun3", None)];

    let channel = |id: ChannelId,
                   name: &str,
                   is_group: bool,
                   participants: Vec<ContactId>,
                   messages: &[Message],
                   unread_count: u32| {
        let last_message = messages.last().cloned();
        Channel {
            id,
            name: name.to_string(),
            avatar_url: None,
            is_group,
            participants,
            last_activity: last_message.as_ref().map(|m| m.timestamp),
            last_message,
            unread_count,
            is_muted: false,
            is_archived: false,
        }
    };

    let channels = vec![
        channel(
            group_id,
            "Flare",
            true,
            vec![contact(0), contact(1), contact(2), contact(3)],
            &group_messages,
            3,
        ),
        channel(fun1_id, "Fun1", false, vec![contact(4)], &fun1_messages, 1),
        channel(fun2_id, "Fun2", false, vec![contact(5)], &fun2_messages, 0),
        channel(fun3_id, "Fun3", false, vec![contact(6)], &fun3_messages, 0),
    ];

    let messages = vec![
        (group_id, group_messages),
        (fun1_id, fun1_messages),
        (fun2_id, fun2_messages),
        (fun3_id, fun3_messages),
    ];

    (channels, messages)
}
