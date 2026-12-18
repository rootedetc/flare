use gpui::{
    div, prelude::*, px, rgb, Context, Div, Entity, FocusHandle, Render, SharedString, Window,
};

use crate::models::{Attachment, Message, MessageStatus};
use crate::theme::FlareTheme;
use crate::FlareApp;

/// Demo reply-to preview (would be looked up from the message store via `reply_to`).
struct ReplyPreview {
    sender: SharedString,
    body: SharedString,
}

/// A single message bubble — mirrors `src/gui/message_item.rs` from the GTK version.
///
/// Renders the message body, timestamp, sender avatar (incoming), delivery
/// status (outgoing), attachment placeholders, and a reply-to quote, with
/// hover-revealed action buttons (reply / react / more).
pub struct MessageItem {
    app: Entity<FlareApp>,
    message: Message,
    focus_handle: FocusHandle,
    /// Demo sender name — would come from the contact store in the real app.
    sender_name: SharedString,
    sender_initial: SharedString,
    reply_preview: Option<ReplyPreview>,
}

impl MessageItem {
    pub fn new(app: Entity<FlareApp>, message: Message, cx: &mut Context<Self>) -> Self {
        // Demo data — replace with real backend/contact data.
        let sender_name = SharedString::from("Alice Smith");
        let sender_initial = SharedString::from("A");
        let reply_preview = message.reply_to.map(|_| ReplyPreview {
            sender: SharedString::from("Alice Smith"),
            body: SharedString::from("Hey! How are you?"),
        });

        Self {
            app,
            message,
            focus_handle: cx.focus_handle(),
            sender_name,
            sender_initial,
            reply_preview,
        }
    }

    fn handle_reply(&mut self, _cx: &mut Context<Self>) {
        log::trace!("Reply to message {}", self.message.id);
    }

    fn handle_react(&mut self, _cx: &mut Context<Self>) {
        log::trace!("React to message {}", self.message.id);
    }

    fn handle_more(&mut self, _cx: &mut Context<Self>) {
        log::trace!("Open menu for message {}", self.message.id);
    }
}

impl Render for MessageItem {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let msg = &self.message;
        let is_outgoing = msg.is_outgoing;

        // Unique group name so hover actions only reveal for this item.
        let group_name = SharedString::from(format!("message-item-{}", msg.id));

        let bubble_bg = if is_outgoing {
            theme.message_outgoing
        } else {
            theme.message_incoming
        };
        let body_color = if is_outgoing {
            gpui::white()
        } else {
            theme.foreground
        };
        let subtle_color = if is_outgoing {
            gpui::white()
        } else {
            theme.muted_foreground
        };
        // Placeholder/quote surfaces inside the bubble.
        let raised_bg = if is_outgoing {
            rgb(0x0b74e0).into()
        } else {
            theme.background
        };
        let quote_bar = if is_outgoing {
            gpui::white()
        } else {
            theme.accent
        };

        // Delivery status indicator (outgoing only).
        let (status_glyph, status_color): (&'static str, gpui::Hsla) = match msg.status {
            MessageStatus::Sending => ("…", subtle_color),
            MessageStatus::Sent => ("✓", gpui::white()),
            MessageStatus::Delivered => ("✓✓", gpui::white()),
            MessageStatus::Read => ("✓✓", rgb(0x4cd964).into()),
            MessageStatus::Failed => ("⚠", theme.destructive),
        };

        let timestamp = SharedString::from(msg.timestamp.format("%H:%M").to_string());
        let body = SharedString::from(msg.body.clone());

        div()
            .group(group_name.clone())
            .track_focus(&self.focus_handle)
            .w_full()
            .flex()
            .flex_row()
            .items_end()
            .gap_2()
            .when(is_outgoing, |el| el.justify_end())
            // Sender avatar (incoming only)
            .when(!is_outgoing, |el| {
                el.child(
                    div()
                        .size(px(28.0))
                        .rounded_full()
                        .bg(theme.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(gpui::white())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(self.sender_initial.clone()),
                )
            })
            // Bubble column
            .child(
                div()
                    .flex()
                    .flex_col()
                    .max_w(px(420.0))
                    .when(is_outgoing, |el| el.items_end())
                    .when(!is_outgoing, |el| el.items_start())
                    // Sender name header (incoming only, like the GTK "header")
                    .when(!is_outgoing, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.accent)
                                .ml_1()
                                .mb_1()
                                .child(self.sender_name.clone()),
                        )
                    })
                    .child(
                        // Message bubble
                        div()
                            .id("message-bubble")
                            .flex()
                            .flex_col()
                            .gap_1()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .bg(bubble_bg)
                            .text_color(body_color)
                            .on_click(cx.listener(|_, _, _, cx| {
                                log::trace!("Message bubble clicked");
                                cx.notify();
                            }))
                            // Reply-to quote
                            .when(self.reply_preview.is_some(), |el| {
                                let preview = self.reply_preview.as_ref().unwrap();
                                el.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_2()
                                        .w_full()
                                        .p_2()
                                        .rounded_md()
                                        .bg(raised_bg)
                                        .child(
                                            div()
                                                .w(px(2.0))
                                                .self_stretch()
                                                .rounded_full()
                                                .bg(quote_bar)
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(quote_bar)
                                                        .child(preview.sender.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(subtle_color)
                                                        .truncate()
                                                        .child(preview.body.clone()),
                                                ),
                                        ),
                                )
                            })
                            // Attachment placeholders
                            .children(msg.attachments.iter().map(|att| {
                                attachment_placeholder(att, theme, is_outgoing, subtle_color)
                            }))
                            // Text body
                            .when(!msg.body.is_empty(), |el| {
                                el.child(div().text_sm().child(body.clone()))
                            })
                            // Footer: timestamp + delivery status
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_end()
                                    .gap_1()
                                    .self_end()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(subtle_color)
                                            .child(timestamp.clone()),
                                    )
                                    .when(is_outgoing, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(status_color)
                                                .child(status_glyph),
                                        )
                                    }),
                            ),
                    ),
            )
            // Hover-revealed action toolbar
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .pb_1()
                    .opacity(0.0)
                    .group_hover(group_name, |s| s.opacity(1.0))
                    .child(
                        div()
                            .id("msg-action-reply")
                            .size(px(26.0))
                            .rounded_full()
                            .bg(theme.input_background)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.border).text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, _, cx| this.handle_reply(cx)))
                            .child("↩"),
                    )
                    .child(
                        div()
                            .id("msg-action-react")
                            .size(px(26.0))
                            .rounded_full()
                            .bg(theme.input_background)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.border).text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, _, cx| this.handle_react(cx)))
                            .child("☺"),
                    )
                    .child(
                        div()
                            .id("msg-action-more")
                            .size(px(26.0))
                            .rounded_full()
                            .bg(theme.input_background)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.border).text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, _, cx| this.handle_more(cx)))
                            .child("⋯"),
                    ),
            )
    }
}

/// Attachment placeholder — mirrors the `attachment_*.rs` components from the
/// GTK version. Picks a placeholder based on the attachment's content type.
fn attachment_placeholder(
    att: &Attachment,
    theme: &FlareTheme,
    is_outgoing: bool,
    subtle_color: gpui::Hsla,
) -> Div {
    let raised_bg = if is_outgoing {
        rgb(0x0b74e0).into()
    } else {
        theme.background
    };
    let file_name = SharedString::from(att.file_name.clone());
    let content_type = att.content_type.to_lowercase();

    if content_type.starts_with("image/") {
        // Image placeholder (cf. `attachment_image.rs`)
        div()
            .w(px(240.0))
            .h(px(160.0))
            .rounded_md()
            .bg(raised_bg)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .child(div().text_2xl().child("🖼"))
            .child(
                div()
                    .text_xs()
                    .text_color(subtle_color)
                    .max_w(px(200.0))
                    .truncate()
                    .child(file_name),
            )
    } else if content_type.starts_with("video/") {
        // Video placeholder with play button overlay (cf. `attachment_video.rs`)
        div()
            .w(px(240.0))
            .h(px(160.0))
            .rounded_md()
            .bg(raised_bg)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(48.0))
                    .rounded_full()
                    .bg(gpui::black())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_lg()
                    .text_color(gpui::white())
                    .child("▶"),
            )
            .when(att.duration.is_some(), |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(gpui::white())
                        .child(SharedString::from(format_duration(att.duration.unwrap()))),
                )
            })
    } else if content_type.starts_with("audio/") {
        // Audio/voice-message placeholder (cf. `attachment_audio.rs`)
        let play_bg = if is_outgoing {
            gpui::white()
        } else {
            theme.accent
        };
        let play_fg = if is_outgoing {
            theme.accent
        } else {
            gpui::white()
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .py_1()
            .child(
                div()
                    .size(px(36.0))
                    .rounded_full()
                    .bg(play_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(play_fg)
                    .child("▶"),
            )
            .child(
                // Waveform placeholder bars
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .h(px(24.0))
                    .children((0..20).map(|i| {
                        let height = 4.0 + ((i * 7) % 16) as f32;
                        div()
                            .w(px(2.0))
                            .h(px(height))
                            .rounded_full()
                            .bg(subtle_color)
                    })),
            )
            .when(att.duration.is_some(), |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(subtle_color)
                        .child(SharedString::from(format_duration(att.duration.unwrap()))),
                )
            })
    } else {
        // Generic file placeholder (cf. `attachment_file.rs`)
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .w(px(220.0))
            .p_2()
            .rounded_md()
            .bg(raised_bg)
            .child(div().text_lg().child("📄"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .child(file_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(subtle_color)
                            .child(SharedString::from(format_size(att.size))),
                    ),
            )
    }
}

/// Format a byte count as a human-readable string.
fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Format a duration in seconds as `m:ss`.
fn format_duration(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Demo data — replace with real backend data.
#[allow(dead_code)]
fn demo_messages() -> Vec<Message> {
    use chrono::Utc;
    use uuid::Uuid;

    let channel_id = Uuid::new_v4();
    let contact_id = Uuid::new_v4();
    let replied_to = Uuid::new_v4();

    vec![
        // Plain incoming text
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Hey! How are you?".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(30),
            is_outgoing: false,
            status: MessageStatus::Read,
            attachments: vec![],
            reply_to: None,
        },
        // Outgoing text with delivery status
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Doing great! Just testing out this new Flare port to macOS.".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(25),
            is_outgoing: true,
            status: MessageStatus::Delivered,
            attachments: vec![],
            reply_to: None,
        },
        // Incoming reply with a quote preview
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "That's awesome! How's the native performance?".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(20),
            is_outgoing: false,
            status: MessageStatus::Read,
            attachments: vec![],
            reply_to: Some(replied_to),
        },
        // Outgoing image attachment
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Check out this screenshot".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(15),
            is_outgoing: true,
            status: MessageStatus::Read,
            attachments: vec![Attachment {
                id: Uuid::new_v4(),
                content_type: "image/png".into(),
                file_name: "screenshot.png".into(),
                size: 248_000,
                local_path: None,
                blurhash: None,
                width: Some(1280),
                height: Some(800),
                duration: None,
            }],
            reply_to: None,
        },
        // Incoming voice message
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: String::new(),
            timestamp: Utc::now() - chrono::Duration::minutes(10),
            is_outgoing: false,
            status: MessageStatus::Read,
            attachments: vec![Attachment {
                id: Uuid::new_v4(),
                content_type: "audio/aac".into(),
                file_name: "voice-message.m4a".into(),
                size: 96_000,
                local_path: None,
                blurhash: None,
                width: None,
                height: None,
                duration: Some(42),
            }],
            reply_to: None,
        },
        // Incoming video + file attachments
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Video and the doc you asked for".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(5),
            is_outgoing: false,
            status: MessageStatus::Read,
            attachments: vec![
                Attachment {
                    id: Uuid::new_v4(),
                    content_type: "video/mp4".into(),
                    file_name: "demo.mp4".into(),
                    size: 8_400_000,
                    local_path: None,
                    blurhash: None,
                    width: Some(1920),
                    height: Some(1080),
                    duration: Some(75),
                },
                Attachment {
                    id: Uuid::new_v4(),
                    content_type: "application/pdf".into(),
                    file_name: "quarterly-report.pdf".into(),
                    size: 1_250_000,
                    local_path: None,
                    blurhash: None,
                    width: None,
                    height: None,
                    duration: None,
                },
            ],
            reply_to: None,
        },
        // Failed outgoing message
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "This one failed to send".into(),
            timestamp: Utc::now(),
            is_outgoing: true,
            status: MessageStatus::Failed,
            attachments: vec![],
            reply_to: None,
        },
    ]
}
