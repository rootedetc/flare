use gpui::{
    div, prelude::*, px, App, Context, Entity, FocusHandle, Render, SharedString, Subscription,
    Window,
};

use crate::backend::{BackendEvent, Store};
use crate::models::{Channel, ChannelId, Message};
use crate::views::emoji_picker::EmojiPicker;
use crate::views::message_item::MessageItem;
use crate::views::text_input::{TextInput, TextInputEvent};
use crate::FlareApp;

/// Main message view — mirrors `src/gui/channel_messages.rs` from the GTK version.
///
/// Renders the header bar, the message list (one [`MessageItem`] entity per
/// message) and the [`TextInput`] input bar. Messages are loaded from the
/// backend manager when a channel is selected via [`MessageView::set_channel`];
/// new messages arrive in real time through [`MessageView::handle_backend_event`],
/// which `MainWindow` feeds from the backend event bus.
pub struct MessageView {
    app: Entity<FlareApp>,
    channel_id: Option<ChannelId>,
    channel: Option<Channel>,
    messages: Vec<Message>,
    message_items: Vec<Entity<MessageItem>>,
    text_input: Entity<TextInput>,
    emoji_picker: Entity<EmojiPicker>,
    show_emoji_picker: bool,
    show_attach_panel: bool,
    error: Option<SharedString>,
    focus_handle: FocusHandle,
    /// Keeps the TextInput subscription alive (dropping a `Subscription`
    /// cancels it).
    _subscriptions: Vec<Subscription>,
}

impl MessageView {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        let text_input = cx.new(|cx| TextInput::new(app.clone(), cx));
        let emoji_picker = cx.new(|cx| EmojiPicker::new(app.clone(), cx));

        // Wire emoji selection: insert the emoji into the text input and
        // close the picker (mirrors GTK `TextEntry::insert_emoji`).
        let weak_view = cx.weak_entity();
        let input = text_input.clone();
        emoji_picker.update(cx, |picker, _cx| {
            picker.set_on_emoji_selected(
                move |emoji: SharedString, window: &mut Window, app_cx: &mut App| {
                    input.update(app_cx, |input, cx| {
                        input.insert_str(emoji.as_str(), window, cx);
                    });
                    if let Some(view) = weak_view.upgrade() {
                        view.update(app_cx, |view, cx| {
                            view.show_emoji_picker = false;
                            cx.notify();
                        });
                    }
                },
            );
        });

        // Subscribe to the input field's events (send / changed / submit).
        let subscription = cx.subscribe(&text_input, |this, _entity, event, cx| {
            this.on_text_input_event(event, cx);
        });

        Self {
            app,
            channel_id: None,
            channel: None,
            messages: Vec::new(),
            message_items: Vec::new(),
            text_input,
            emoji_picker,
            show_emoji_picker: false,
            show_attach_panel: false,
            error: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![subscription],
        }
    }

    /// Select a channel and load its metadata and messages from the backend.
    pub fn set_channel(&mut self, channel_id: ChannelId, cx: &mut Context<Self>) {
        if self.channel_id == Some(channel_id) {
            return;
        }
        self.channel_id = Some(channel_id);
        self.channel = None;
        self.messages.clear();
        self.message_items.clear();
        self.show_emoji_picker = false;
        self.show_attach_panel = false;
        self.error = None;
        cx.notify();

        let manager = self.app.read(cx).manager.clone();
        cx.spawn(async move |this, cx| {
            let channel = manager.store().get_channel(channel_id).await.ok().flatten();
            let messages = manager
                .get_messages(channel_id, None, 100)
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                // Ignore stale loads if the user already switched channels.
                if this.channel_id != Some(channel_id) {
                    return;
                }
                this.channel = channel;
                // The backend returns newest first; display chronologically.
                this.messages = messages.into_iter().rev().collect();
                log::debug!(
                    "Loaded {} messages for channel {channel_id}",
                    this.messages.len()
                );
                this.rebuild_message_items(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Handle an event from the backend event bus. `MainWindow` routes
    /// [`BackendEvent`]s here so new messages show up in real time.
    pub fn handle_backend_event(&mut self, event: &BackendEvent, cx: &mut Context<Self>) {
        if let BackendEvent::NewMessage(message) = event {
            if Some(message.channel_id) != self.channel_id {
                return;
            }
            if self.messages.iter().any(|m| m.id == message.id) {
                return;
            }
            self.messages.push(message.clone());
            self.error = None;
            let app = self.app.clone();
            let item = cx.new(|cx| MessageItem::new(app, message.clone(), cx));
            self.message_items.push(item);
            cx.notify();
        }
    }

    /// Recreate the [`MessageItem`] entities from the current message list.
    fn rebuild_message_items(&mut self, cx: &mut Context<Self>) {
        let app = self.app.clone();
        let messages = self.messages.clone();
        self.message_items = messages
            .into_iter()
            .map(|message| cx.new(|cx| MessageItem::new(app.clone(), message, cx)))
            .collect();
    }

    fn on_text_input_event(&mut self, event: &TextInputEvent, cx: &mut Context<Self>) {
        match event {
            TextInputEvent::Send(text) => {
                let Some(channel_id) = self.channel_id else {
                    return;
                };
                let manager = self.app.read(cx).manager.clone();
                let body = text.clone();
                cx.spawn(async move |this, cx| {
                    match manager.send_message(channel_id, body).await {
                        Ok(message) => {
                            log::debug!("Sent message {} to channel {channel_id}", message.id);
                        }
                        Err(error) => {
                            log::error!("Failed to send message: {error}");
                            let _ = this.update(cx, |this, cx| {
                                this.error =
                                    Some(SharedString::from(format!("Failed to send: {error}")));
                                cx.notify();
                            });
                        }
                    }
                })
                .detach();
                // The sent message comes back through BackendEvent::NewMessage
                // (routed here by MainWindow), which appends it to the list.
            }
            TextInputEvent::Changed(_) => {
                // Re-render so the send button's enabled state tracks the
                // field's content.
                cx.notify();
            }
            TextInputEvent::Submit => {
                // Enter pressed with an empty field — nothing to send.
            }
        }
    }
}

impl Render for MessageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let channel_name = self
            .channel
            .as_ref()
            .map(|channel| SharedString::from(channel.name.clone()))
            .unwrap_or_else(|| SharedString::from("Flare"));
        let is_group = self.channel.as_ref().is_some_and(|c| c.is_group);
        let error = self.error.clone();
        let input_is_empty = self.text_input.read(cx).is_empty();

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            // Header bar
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(channel_name),
                    )
                    .when(is_group, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Group"),
                        )
                    }),
            )
            // Error banner
            .children(error.map(|error| {
                div()
                    .px_4()
                    .py_2()
                    .bg(theme.destructive)
                    .text_color(gpui::white())
                    .text_sm()
                    .child(error)
            }))
            // Messages area
            .child(
                div()
                    .id("messages-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(self.message_items.is_empty(), |el| {
                        el.child(
                            div()
                                .h_full()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme.muted_foreground)
                                .child(if self.channel_id.is_some() {
                                    SharedString::from("No messages yet — say hi!")
                                } else {
                                    SharedString::from("Select a channel to start chatting")
                                }),
                        )
                    })
                    .children(self.message_items.iter().cloned()),
            )
            // Attachment panel (demo — the backend cannot send attachments yet)
            .when(self.show_attach_panel, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child("Attach:"),
                        )
                        .children(
                            [("🖼", "Photo"), ("🎬", "Video"), ("🎙", "Audio"), ("📄", "File")]
                                .into_iter()
                                .enumerate()
                                .map(|(idx, (icon, label))| {
                                    div()
                                        .id(("attach-option", idx))
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_3()
                                        .py_1()
                                        .rounded_full()
                                        .bg(theme.input_background)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.sidebar_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            log::info!("Attach option picked (demo)");
                                            this.show_attach_panel = false;
                                            cx.notify();
                                        }))
                                        .child(div().child(icon))
                                        .child(div().text_sm().child(label))
                                }),
                        ),
                )
            })
            // Emoji picker
            .when(self.show_emoji_picker, |el| {
                el.child(
                    div()
                        .flex()
                        .justify_end()
                        .px_3()
                        .pb_2()
                        .child(self.emoji_picker.clone()),
                )
            })
            // Input bar: [attach] [text input] [emoji] [send]
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    // Attachment button (GTK: "paste-file")
                    .child(
                        div()
                            .id("attach-button")
                            .size(px(36.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.bg(theme.sidebar_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_attach_panel = !this.show_attach_panel;
                                this.show_emoji_picker = false;
                                cx.notify();
                            }))
                            .child(div().text_xl().child("+")),
                    )
                    // Text input field. The scroll wrapper caps the height
                    // (TextInput grows vertically without bound — see its
                    // module docs for the recommended wrapper pattern).
                    .child(
                        div()
                            .id("message-input-scroll")
                            .flex_1()
                            .max_h(px(120.0))
                            .overflow_y_scroll()
                            .child(self.text_input.clone()),
                    )
                    // Emoji picker trigger
                    .child(
                        div()
                            .id("emoji-button")
                            .size(px(36.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.bg(theme.sidebar_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_emoji_picker = !this.show_emoji_picker;
                                this.show_attach_panel = false;
                                cx.notify();
                            }))
                            .child("☺"),
                    )
                    // Send button (GTK: "activate"). TextInput::send no-ops
                    // (emits Submit) when the field is empty, so the button
                    // stays clickable but is styled muted while empty.
                    .child(
                        div()
                            .id("send-button")
                            .size(px(36.0))
                            .rounded_full()
                            .bg(if input_is_empty {
                                theme.muted_foreground
                            } else {
                                theme.accent
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(!input_is_empty, |el| el.hover(|s| s.opacity(0.8)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let input = this.text_input.clone();
                                input.update(cx, |input, cx| {
                                    input.send(window, cx);
                                });
                            }))
                            .child(div().text_color(gpui::white()).child("↑")),
                    ),
            )
    }
}
