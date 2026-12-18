//! Attachment viewers — GPUI port of `src/gui/attachment.rs` and the
//! `src/gui/components/attachment_*.rs` components from the GTK version.
//!
//! Each viewer renders a placeholder until real media loading is wired up:
//! - [`AttachmentImage`]: blurhash-tinted placeholder, click to expand
//! - [`AttachmentVideo`]: thumbnail placeholder with a play button overlay
//! - [`AttachmentAudio`]: waveform placeholder with a play/pause button
//! - [`AttachmentFile`]: file icon, name and size with a download affordance

pub mod audio;
pub mod file;
pub mod image;
pub mod video;

pub use audio::AttachmentAudio;
pub use file::AttachmentFile;
pub use image::AttachmentImage;
pub use video::AttachmentVideo;

use gpui::{div, prelude::*, px, rgb, App, Context, Div, Entity, Hsla, SharedString, Window};

use crate::models::Attachment;
use crate::theme::FlareTheme;
use crate::FlareApp;

/// The kind of viewer an attachment should be rendered with.
/// Mirrors `AttachmentType` in the GTK backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Video,
    Audio,
    File,
}

/// Determines the viewer kind from the attachment's content type.
/// GIFs are handled by the image viewer, like in the GTK version.
pub fn attachment_kind(attachment: &Attachment) -> AttachmentKind {
    let content_type = attachment.content_type.to_ascii_lowercase();
    if content_type.starts_with("image/") {
        AttachmentKind::Image
    } else if content_type.starts_with("video/") {
        AttachmentKind::Video
    } else if content_type.starts_with("audio/") {
        AttachmentKind::Audio
    } else {
        AttachmentKind::File
    }
}

/// A renderable attachment viewer, dispatching to the concrete viewer
/// based on the attachment's content type.
///
/// Mirrors `backend_to_gui` in `src/gui/attachment.rs` from the GTK version.
pub enum AttachmentView {
    Image(Entity<AttachmentImage>),
    Video(Entity<AttachmentVideo>),
    Audio(Entity<AttachmentAudio>),
    File(Entity<AttachmentFile>),
}

impl AttachmentView {
    /// Creates the right viewer for `attachment`, mirroring the GTK
    /// `backend_to_gui` dispatch.
    pub fn new(app: Entity<FlareApp>, attachment: Attachment, cx: &mut App) -> Self {
        match attachment_kind(&attachment) {
            AttachmentKind::Image => {
                Self::Image(cx.new(|cx| AttachmentImage::new(app, attachment, cx)))
            }
            AttachmentKind::Video => {
                Self::Video(cx.new(|cx| AttachmentVideo::new(app, attachment, cx)))
            }
            AttachmentKind::Audio => {
                Self::Audio(cx.new(|cx| AttachmentAudio::new(app, attachment, cx)))
            }
            AttachmentKind::File => {
                Self::File(cx.new(|cx| AttachmentFile::new(app, attachment, cx)))
            }
        }
    }
}

impl Render for AttachmentView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        match self {
            Self::Image(view) => div().child(view.clone()),
            Self::Video(view) => div().child(view.clone()),
            Self::Audio(view) => div().child(view.clone()),
            Self::File(view) => div().child(view.clone()),
        }
    }
}

/// Caption row shown below media attachments: file name and size.
pub(crate) fn caption(theme: &FlareTheme, attachment: &Attachment) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(
            div()
                .max_w(px(180.0))
                .truncate()
                .child(SharedString::from(attachment.file_name.clone())),
        )
        .child(SharedString::from(format_size(attachment.size)))
}

/// Formats a byte size in human-readable form (e.g. "1.2 MB").
pub(crate) fn format_size(size: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let size = size as f64;
    if size >= GB {
        format!("{:.1} GB", size / GB)
    } else if size >= MB {
        format!("{:.1} MB", size / MB)
    } else if size >= KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{} B", size as u64)
    }
}

/// Formats a duration in seconds as `m:ss` (e.g. "3:07").
pub(crate) fn format_duration(duration_secs: u32) -> String {
    let mins = duration_secs / 60;
    let secs = duration_secs % 60;
    format!("{}:{:02}", mins, secs)
}

/// Placeholder color for media attachments.
///
/// The GTK version decodes the blurhash into a preview texture; until image
/// decoding is wired up in the GPUI port, we derive a deterministic muted
/// color from the blurhash string so every attachment keeps a stable tint.
pub(crate) fn blurhash_color(blurhash: Option<&str>, fallback: Hsla) -> Hsla {
    let Some(blurhash) = blurhash else {
        return fallback;
    };

    // FNV-1a hash of the blurhash string.
    let mut hash: u32 = 2166136261;
    for byte in blurhash.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }

    // Map the hash onto a palette of muted colors.
    const PALETTE: [u32; 8] = [
        0x5b6b7a, 0x7a5b6b, 0x6b7a5b, 0x5b7a6b, 0x6b5b7a, 0x7a6b5b, 0x4f6b7a, 0x7a4f5b,
    ];
    rgb(PALETTE[hash as usize % PALETTE.len()]).into()
}

/// Deterministic pseudo-random sample in `0..max`, derived from `seed` and
/// `index`. Used for mock waveform bars until real audio peaks are available.
pub(crate) fn mock_sample(seed: u128, index: u32, max: u32) -> u32 {
    let mut x = seed
        .wrapping_add(index as u128)
        .wrapping_mul(0x9E3779B97F4A7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 27;
    (x as u32) % max
}
