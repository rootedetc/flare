use gpui::{
    div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window,
};

use crate::models::{ChannelId, Message};
use crate::FlareApp;

/// Main message view — mirrors `src/gui/channel_messages.rs` from the GTK version.
pub struct MessageView {
    app: Entity<FlareApp>,
    channel_id: Option<ChannelId>,
    messages: Vec<Message>,
    focus_handle: FocusHandle,
}

impl MessageView {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            channel_id: None,
            messages: demo_messages(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_channel(&mut self, id: ChannelId, messages: Vec<Message>, cx: &mut Context<Self>) {
        self.channel_id = Some(id);
        self.messages = messages;
        cx.notify();
    }
}

impl Render for MessageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(
                // Header bar
                div()
                    .flex()
                    .items_center()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Alice Smith"),
                    ),
            )
            .child(
                // Messages area
                div()
                    .id("messages-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.messages.iter().enumerate().map(|(idx, msg)| {
                        let is_outgoing = msg.is_outgoing;
                        let bubble_bg = if is_outgoing {
                            theme.message_outgoing
                        } else {
                            theme.message_incoming
                        };
                        let body = SharedString::from(msg.body.clone());
                        let time = SharedString::from(msg.timestamp.format("%H:%M").to_string());

                        div()
                            .id(("message", idx))
                            .flex()
                            .flex_col()
                            .when(is_outgoing, |el| el.items_end())
                            .when(!is_outgoing, |el| el.items_start())
                            .child(
                                div()
                                    .max_w(px(400.0))
                                    .px_3()
                                    .py_2()
                                    .rounded_lg()
                                    .bg(bubble_bg)
                                    .when(is_outgoing, |el| el.text_color(gpui::white()))
                                    .child(body),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .mt_1()
                                    .child(time),
                            )
                    })),
            )
            .child(
                // Message input area
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex_1()
                            .h(px(36.0))
                            .px_3()
                            .rounded_full()
                            .bg(theme.input_background)
                            .flex()
                            .items_center()
                            .text_color(theme.muted_foreground)
                            .child("Message..."),
                    )
                    .child(
                        div()
                            .id("send-button")
                            .size(px(36.0))
                            .rounded_full()
                            .bg(theme.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(
                                div()
                                    .text_color(gpui::white())
                                    .child("↑"),
                            ),
                    ),
            )
    }
}

/// Demo data — replace with real backend data.
fn demo_messages() -> Vec<Message> {
    use crate::models::*;
    use chrono::Utc;
    use uuid::Uuid;

    let channel_id = Uuid::new_v4();
    let contact_id = Uuid::new_v4();

    vec![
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
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Doing great! Just testing out this new Flare port to macOS. The GPUI framework is really fast.".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(25),
            is_outgoing: true,
            status: MessageStatus::Read,
            attachments: vec![],
            reply_to: None,
        },
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "That's awesome! How's the native performance?".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(20),
            is_outgoing: false,
            status: MessageStatus::Read,
            attachments: vec![],
            reply_to: None,
        },
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Super smooth. GPU-accelerated rendering makes a huge difference compared to GTK on Mac.".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(15),
            is_outgoing: true,
            status: MessageStatus::Delivered,
            attachments: vec![],
            reply_to: None,
        },
        Message {
            id: Uuid::new_v4(),
            channel_id,
            sender_id: contact_id,
            body: "Are we still on for tonight?".into(),
            timestamp: Utc::now() - chrono::Duration::minutes(5),
            is_outgoing: false,
            status: MessageStatus::Delivered,
            attachments: vec![],
            reply_to: None,
        },
    ]
}
