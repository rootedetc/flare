//! Data models for the GPUI port.
//! These mirror the types from `src/backend/` in the GTK version,
//! but without the glib/GTK dependencies.

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Unique identifier for a channel/chat thread.
pub type ChannelId = Uuid;
/// Unique identifier for a contact.
pub type ContactId = Uuid;
/// Unique identifier for a message.
pub type MessageId = Uuid;

/// A chat channel (1:1 or group).
#[derive(Clone, Debug)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
    pub avatar_url: Option<String>,
    pub is_group: bool,
    pub participants: Vec<ContactId>,
    pub last_message: Option<Message>,
    pub last_activity: Option<DateTime<Utc>>,
    pub unread_count: u32,
    pub is_muted: bool,
    pub is_archived: bool,
}

/// A contact in the address book.
#[derive(Clone, Debug)]
pub struct Contact {
    pub id: ContactId,
    pub name: String,
    pub phone_number: String,
    pub avatar_url: Option<String>,
    pub color: u32,
}

/// A single message in a channel.
#[derive(Clone, Debug)]
pub struct Message {
    pub id: MessageId,
    pub channel_id: ChannelId,
    pub sender_id: ContactId,
    pub body: String,
    pub timestamp: DateTime<Utc>,
    pub is_outgoing: bool,
    pub status: MessageStatus,
    pub attachments: Vec<Attachment>,
    pub reply_to: Option<MessageId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MessageStatus {
    Sending,
    Sent,
    Delivered,
    Read,
    Failed,
}

/// A message attachment (image, video, audio, file).
#[derive(Clone, Debug)]
pub struct Attachment {
    pub id: Uuid,
    pub content_type: String,
    pub file_name: String,
    pub size: u64,
    pub local_path: Option<std::path::PathBuf>,
    pub blurhash: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<u32>,
}

/// Linked device information.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: Uuid,
    pub name: String,
    pub last_seen: Option<DateTime<Utc>>,
    pub is_primary: bool,
}
