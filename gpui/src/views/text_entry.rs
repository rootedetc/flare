use gpui::{
    div, prelude::*, px, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, Render,
    SharedString, Window,
};

use crate::FlareApp;

/// Events emitted by [`TextEntry`] — mirrors the signals of the GTK `TextEntry`
/// ("activate", "paste-file") plus the emoji picker trigger.
///
/// Subscribe with `cx.subscribe(&text_entry, |this, _, event, cx| { ... })`.
#[derive(Clone, Debug)]
pub enum TextEntryEvent {
    /// The user asked to send the current text (GTK: "activate").
    Send(String),
    /// The attachment button was clicked (GTK: "paste-file").
    Attach,
    /// The emoji picker trigger was clicked.
    EmojiPicker,
}

/// Message input bar — mirrors `src/gui/text_entry.rs` from the GTK version.
///
/// GPUI has no built-in text input element, so the text area is a styled div
/// backed by a plain `String`. Key events are handled manually: Enter sends,
/// Shift+Enter inserts a newline (mirroring the GTK `send_on_enter` behavior).
/// Typed characters are appended from `key_char` as a demo stand-in until a
/// real `EntityInputHandler`-based input field is implemented.
pub struct TextEntry {
    app: Entity<FlareApp>,
    focus_handle: FocusHandle,
    text: String,
    send_on_enter: bool,
}

impl EventEmitter<TextEntryEvent> for TextEntry {}

impl TextEntry {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self::with_focus_handle(app, cx.focus_handle(), cx)
    }

    pub fn with_focus_handle(
        app: Entity<FlareApp>,
        focus_handle: FocusHandle,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self {
            app,
            focus_handle,
            text: String::new(),
            send_on_enter: true,
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Current text — mirrors GTK `TextEntry::text()`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the text — mirrors GTK `TextEntry::set_text()`.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        cx.notify();
    }

    /// Clear the text — mirrors GTK `TextEntry::clear()`.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.text.clear();
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn send_on_enter(&self) -> bool {
        self.send_on_enter
    }

    pub fn set_send_on_enter(&mut self, send_on_enter: bool, cx: &mut Context<Self>) {
        self.send_on_enter = send_on_enter;
        cx.notify();
    }

    /// Append an emoji to the text — mirrors GTK `TextEntry::insert_emoji()`.
    pub fn insert_emoji(&mut self, emoji: &str, cx: &mut Context<Self>) {
        self.text.push_str(emoji);
        cx.notify();
    }

    /// Emit [`TextEntryEvent::Send`] with the current text and clear the entry.
    pub fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        cx.emit(TextEntryEvent::Send(text));
        self.text.clear();
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;

        if keystroke.key == "enter" {
            // Mirror the GTK logic: with send_on_enter, enter sends and
            // shift+enter / ctrl+enter yield a newline; otherwise ctrl+enter sends.
            let should_send = if self.send_on_enter {
                !keystroke.modifiers.shift && !keystroke.modifiers.control
            } else {
                keystroke.modifiers.control
            };
            if should_send {
                self.send(cx);
            } else {
                self.text.push('\n');
                cx.notify();
            }
            return;
        }

        // Demo text input stand-in (GPUI has no built-in input element yet):
        // append typed characters and handle backspace.
        match keystroke.key.as_str() {
            "backspace" => {
                self.text.pop();
                cx.notify();
            }
            _ => {
                if !keystroke.modifiers.control && !keystroke.modifiers.platform {
                    if let Some(key_char) = &keystroke.key_char {
                        self.text.push_str(key_char);
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl Render for TextEntry {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let is_empty = self.text.is_empty();
        let display_text = if is_empty {
            SharedString::from("Message...")
        } else {
            SharedString::from(self.text.clone())
        };

        div()
            .id("text-entry")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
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
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(TextEntryEvent::Attach);
                    }))
                    .child(
                        div()
                            .text_xl()
                            .child("+"),
                    ),
            )
            // Text input area
            .child(
                div()
                    .flex_1()
                    .min_h(px(36.0))
                    .max_h(px(120.0))
                    .px_3()
                    .py_2()
                    .rounded_full()
                    .bg(theme.input_background)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .cursor_text()
                    .child(
                        div()
                            .flex_1()
                            .text_color(if is_empty {
                                theme.muted_foreground
                            } else {
                                theme.foreground
                            })
                            .child(display_text),
                    )
                    // Emoji picker trigger
                    .child(
                        div()
                            .id("emoji-button")
                            .size(px(24.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.text_color(theme.foreground))
                            .cursor_pointer()
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(TextEntryEvent::EmojiPicker);
                            }))
                            .child("☺"),
                    ),
            )
            // Send button (GTK: "activate")
            .child(
                div()
                    .id("send-button")
                    .size(px(36.0))
                    .rounded_full()
                    .bg(if is_empty {
                        theme.muted_foreground
                    } else {
                        theme.accent
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(!is_empty, |el| el.hover(|s| s.opacity(0.8)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(cx);
                    }))
                    .child(
                        div()
                            .text_color(gpui::white())
                            .child("↑"),
                    ),
            )
    }
}
