use gpui::{
    div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window,
};

use crate::models::{Channel, ChannelId};
use crate::FlareApp;

/// Sidebar channel list — mirrors `src/gui/channel_list.rs` from the GTK version.
pub struct ChannelList {
    app: Entity<FlareApp>,
    channels: Vec<Channel>,
    selected_id: Option<ChannelId>,
    focus_handle: FocusHandle,
}

impl ChannelList {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            channels: demo_channels(),
            selected_id: None,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn select_channel(&mut self, id: ChannelId, _window: &mut Window, cx: &mut Context<Self>) {
        self.selected_id = Some(id);
        cx.notify();
    }
}

impl Render for ChannelList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar_background)
            .child(
                // Header
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Flare"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("Signal"),
                    ),
            )
            .child(
                // Channel list items
                div()
                    .id("channel-list-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .children(self.channels.iter().enumerate().map(|(idx, channel)| {
                        let is_selected = self.selected_id == Some(channel.id);
                        let bg = if is_selected {
                            theme.sidebar_selected
                        } else {
                            theme.sidebar_background
                        };
                        let channel_id = channel.id;
                        let name = SharedString::from(channel.name.clone());
                        let initial = SharedString::from(
                            channel
                                .name
                                .chars()
                                .next()
                                .map(|c| c.to_string())
                                .unwrap_or_default(),
                        );
                        let last_msg = channel
                            .last_message
                            .as_ref()
                            .map(|m| SharedString::from(m.body.clone()))
                            .unwrap_or_default();
                        let unread = channel.unread_count;

                        div()
                            .id(("channel-item", idx))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_2()
                            .bg(bg)
                            .hover(|s| s.bg(theme.sidebar_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_channel(channel_id, window, cx);
                            }))
                            .child(
                                // Avatar placeholder
                                div()
                                    .size(px(40.0))
                                    .rounded_full()
                                    .bg(theme.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(gpui::white())
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(initial),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .truncate()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .truncate()
                                            .child(last_msg),
                                    ),
                            )
                            .when(unread > 0, |el| {
                                el.child(
                                    div()
                                        .size(px(20.0))
                                        .rounded_full()
                                        .bg(theme.accent)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .text_color(gpui::white())
                                        .child(SharedString::from(unread.to_string())),
                                )
                            })
                    })),
            )
    }
}

/// Demo data — replace with real backend data.
fn demo_channels() -> Vec<Channel> {
    use crate::models::*;
    use chrono::Utc;
    use uuid::Uuid;

    vec![
        Channel {
            id: Uuid::new_v4(),
            name: "Alice Smith".into(),
            avatar_url: None,
            is_group: false,
            participants: vec![],
            last_message: Some(Message {
                id: Uuid::new_v4(),
                channel_id: Uuid::new_v4(),
                sender_id: Uuid::new_v4(),
                body: "Hey, are we still on for tonight?".into(),
                timestamp: Utc::now(),
                is_outgoing: false,
                status: MessageStatus::Read,
                attachments: vec![],
                reply_to: None,
            }),
            last_activity: Some(Utc::now()),
            unread_count: 2,
            is_muted: false,
            is_archived: false,
        },
        Channel {
            id: Uuid::new_v4(),
            name: "Team Standup".into(),
            avatar_url: None,
            is_group: true,
            participants: vec![],
            last_message: Some(Message {
                id: Uuid::new_v4(),
                channel_id: Uuid::new_v4(),
                sender_id: Uuid::new_v4(),
                body: "Bob: Shipping the new release today".into(),
                timestamp: Utc::now(),
                is_outgoing: false,
                status: MessageStatus::Read,
                attachments: vec![],
                reply_to: None,
            }),
            last_activity: Some(Utc::now()),
            unread_count: 0,
            is_muted: false,
            is_archived: false,
        },
        Channel {
            id: Uuid::new_v4(),
            name: "Mom".into(),
            avatar_url: None,
            is_group: false,
            participants: vec![],
            last_message: Some(Message {
                id: Uuid::new_v4(),
                channel_id: Uuid::new_v4(),
                sender_id: Uuid::new_v4(),
                body: "Call me when you get a chance".into(),
                timestamp: Utc::now(),
                is_outgoing: false,
                status: MessageStatus::Delivered,
                attachments: vec![],
                reply_to: None,
            }),
            last_activity: Some(Utc::now()),
            unread_count: 1,
            is_muted: false,
            is_archived: false,
        },
    ]
}
