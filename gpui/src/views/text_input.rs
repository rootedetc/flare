//! A proper text input field for GPUI, built on `EntityInputHandler`.
//!
//! Unlike `text_entry.rs` (which simulates typing by appending `key_char`
//! from raw key events), this component installs a real platform input
//! handler, so text arrives through the same path as in any native app:
//!
//! * Printable characters are delivered by the platform text input system
//!   (`insertText:` on macOS) via [`EntityInputHandler::replace_text_in_range`].
//! * IME composition (critical for CJK input) works through
//!   [`EntityInputHandler::replace_and_mark_text_in_range`] / `unmark_text`;
//!   the marked (composing) range is rendered with an underline, and the IME
//!   candidate window is positioned via [`EntityInputHandler::bounds_for_range`].
//! * Multi-line text with soft wrapping, Shift+Enter for a newline, and
//!   Enter to send (configurable via `send_on_enter`, mirroring the GTK
//!   `TextEntry` behavior).
//! * Placeholder text, mouse selection (click, shift-click, drag, double-click
//!   word, triple-click line), keyboard selection, clipboard (cmd-c/x/v),
//!   and a blinking caret.
//!
//! ## How it works
//!
//! `TextInput` is a view entity that implements [`EntityInputHandler`]. Its
//! [`Render`] impl draws a div hosting a custom [`Element`] (`TextInputElement`)
//! which shapes the text with the window text system, paints it, and — during
//! `paint` — calls [`Window::handle_input`] to install an
//! [`ElementInputHandler`] for the focused element. All ranges crossing the
//! platform boundary are UTF-16 code units; internally the component stores
//! UTF-8 byte offsets (see the `offset_to_utf16` / `offset_from_utf16`
//! helpers, adapted from GPUI's `examples/input.rs`).
//!
//! Editing keys (backspace, arrows, enter, cmd-c/x/v/a, ...) are handled in
//! `on_key_down` and stop propagation. This is required: on macOS, keys that
//! GPUI does not handle are forwarded to the platform input context, whose
//! `doCommandBySelector:` is a no-op for us — so unhandled editing keys would
//! be swallowed. Printable characters are deliberately *not* handled here;
//! they fall through to the input handler (or the IME first, when a non-ASCII
//! input source is active).
//!
//! ## Known limitations
//!
//! * Caret movement uses char boundaries, not grapheme clusters
//!   (`unicode-segmentation` is not among Flare's dependencies), so complex
//!   emoji sequences (ZWJ, flags) may take several caret stops.
//! * Vertical (up/down) caret movement does not remember a goal column.
//! * The component grows vertically without bound; parents that want a max
//!   height should wrap it in a div with `.id(..)` + `.max_h(..)` +
//!   `.overflow_y_scroll()`.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    div, fill, point, prelude::*, px, relative, size, App, AsyncApp, Autocapitalize,
    AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font,
    GlobalElementId, Hsla, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style, Task, TextAlign, TextInputAction,
    TextInputConfiguration, TextRun, UTF16Selection, UnderlineStyle, WeakEntity, Window,
    WrappedLine,
};

use crate::FlareApp;

/// Events emitted by [`TextInput`].
///
/// Subscribe with `cx.subscribe(&text_input, |this, _, event, cx| { ... })`.
#[derive(Clone, Debug)]
pub enum TextInputEvent {
    /// The user confirmed a non-empty text (Enter with `send_on_enter`,
    /// Ctrl+Enter otherwise, or an explicit [`TextInput::send`] call).
    /// The field is cleared after this event is emitted.
    Send(String),
    /// The content changed (typing, paste, deletion, programmatic edits).
    Changed(String),
    /// The user pressed Enter with an empty field, or Enter in a single-line
    /// field configured with `send_on_enter = false`.
    Submit,
}

/// A multi-line text input field with real platform text input and IME
/// support. See the module docs for the design.
pub struct TextInput {
    app: Entity<FlareApp>,
    focus_handle: FocusHandle,
    /// The text content, as UTF-8 bytes. All internal ranges are byte offsets.
    content: SharedString,
    placeholder: SharedString,
    /// Selected range, in UTF-8 byte offsets. Empty range = caret.
    selected_range: Range<usize>,
    /// Whether the caret (head) is at the start of `selected_range`.
    selection_reversed: bool,
    /// IME composition (marked) range, in UTF-8 byte offsets.
    marked_range: Option<Range<usize>>,
    send_on_enter: bool,
    multi_line: bool,
    /// Layout from the last painted frame, used for hit-testing and for
    /// answering platform geometry queries. Written by `TextInputElement`.
    last_layout: Option<ShapedTextLayout>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    /// Focus/caret-blink state, tracked in `render`.
    focused: bool,
    cursor_visible: bool,
    blink_task: Option<Task<()>>,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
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
            content: SharedString::default(),
            placeholder: SharedString::from("Message..."),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            send_on_enter: true,
            multi_line: true,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            focused: false,
            cursor_visible: true,
            blink_task: None,
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Focus this input.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Current text — mirrors GTK `TextEntry::text()`.
    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replace the whole text, placing the caret at the end.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.content = SharedString::from(text);
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(self.content.to_string()));
        cx.notify();
    }

    /// Clear the text — mirrors GTK `TextEntry::clear()`.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text("", window, cx);
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    pub fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }

    pub fn set_placeholder(&mut self, placeholder: &str, cx: &mut Context<Self>) {
        self.placeholder = SharedString::from(placeholder);
        cx.notify();
    }

    pub fn send_on_enter(&self) -> bool {
        self.send_on_enter
    }

    pub fn set_send_on_enter(&mut self, send_on_enter: bool, cx: &mut Context<Self>) {
        self.send_on_enter = send_on_enter;
        cx.notify();
    }

    pub fn multi_line(&self) -> bool {
        self.multi_line
    }

    pub fn set_multi_line(&mut self, multi_line: bool, cx: &mut Context<Self>) {
        self.multi_line = multi_line;
        cx.notify();
    }

    /// Insert text at the caret (replacing the selection) — e.g. to insert an
    /// emoji from an emoji picker. Mirrors GTK `TextEntry::insert_emoji()`.
    pub fn insert_str(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    /// Emit [`TextInputEvent::Send`] with the current (trimmed) text and clear
    /// the field; emits [`TextInputEvent::Submit`] if the text is empty.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.content.trim().to_string();
        if text.is_empty() {
            cx.emit(TextInputEvent::Submit);
            return;
        }
        cx.emit(TextInputEvent::Send(text));
        self.content = SharedString::default();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(String::new()));
        cx.notify();
    }

    /// The text that is actually shaped and painted: the content, or the
    /// placeholder when the content is empty.
    fn display_text(&self) -> SharedString {
        if self.content.is_empty() {
            self.placeholder.clone()
        } else {
            self.content.clone()
        }
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    // --- UTF-16 <-> UTF-8 conversion (platform ranges are UTF-16 code units) ---

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    // --- Caret movement helpers (char boundaries; see module docs) ---

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset]
            .char_indices()
            .last()
            .map(|(idx, _)| idx)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..]
            .char_indices()
            .nth(1)
            .map(|(idx, _)| offset + idx)
            .unwrap_or(self.content.len())
    }

    fn previous_word_boundary(&self, offset: usize) -> usize {
        let mut seen_non_whitespace = false;
        for (idx, ch) in self.content[..offset].char_indices().rev() {
            if ch.is_whitespace() {
                if seen_non_whitespace {
                    return idx + ch.len_utf8();
                }
            } else {
                seen_non_whitespace = true;
            }
        }
        0
    }

    fn next_word_boundary(&self, offset: usize) -> usize {
        let mut seen_non_whitespace = false;
        for (idx, ch) in self.content[offset..].char_indices() {
            if ch.is_whitespace() {
                if seen_non_whitespace {
                    return offset + idx;
                }
            } else {
                seen_non_whitespace = true;
            }
        }
        self.content.len()
    }

    fn line_start_offset(&self, offset: usize) -> usize {
        self.content[..offset]
            .rfind('\n')
            .map(|idx| idx + 1)
            .unwrap_or(0)
    }

    fn line_end_offset(&self, offset: usize) -> usize {
        self.content[offset..]
            .find('\n')
            .map(|idx| offset + idx)
            .unwrap_or(self.content.len())
    }

    /// Whitespace-delimited word around `offset`, for double-click selection.
    fn word_range_around(&self, offset: usize) -> Range<usize> {
        let offset = offset.min(self.content.len());
        let mut start = offset;
        for (idx, ch) in self.content[..offset].char_indices().rev() {
            if ch.is_whitespace() {
                break;
            }
            start = idx;
        }
        let mut end = offset;
        for (idx, ch) in self.content[offset..].char_indices() {
            if ch.is_whitespace() {
                break;
            }
            end = offset + idx + ch.len_utf8();
        }
        start..end
    }

    /// Line around `offset` (including the trailing newline), for
    /// triple-click selection.
    fn line_range_around(&self, offset: usize) -> Range<usize> {
        let start = self.line_start_offset(offset);
        let end = self.line_end_offset(offset);
        let end = if end < self.content.len() {
            end + 1
        } else {
            end
        };
        start..end
    }

    // --- Selection primitives ---

    fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn set_selection(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = range;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    /// Document byte offset for a window point, using the last painted layout.
    fn document_index_for_point(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.last_layout.as_ref()?;
        if layout.display_text != self.display_text() {
            return None;
        }
        let bounds = self.last_bounds?;
        layout.document_index_for_point(bounds, position)
    }

    /// Move the caret vertically (up/down arrow), preserving the x position.
    fn move_vertical(
        &mut self,
        down: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.last_layout.as_ref() else {
            return;
        };
        if layout.display_text != self.display_text() || layout.lines.is_empty() {
            return;
        }

        let cursor = self.cursor_offset().min(self.content.len());
        let (line_ix, local_idx) = layout.line_and_local_index(cursor);
        let Some(pos) = layout.lines[line_ix].position_for_index(local_idx, layout.line_height)
        else {
            return;
        };

        let last_ix = layout.lines.len() - 1;
        let target_ix = if down {
            (line_ix + 1).min(last_ix)
        } else {
            line_ix.saturating_sub(1)
        };

        let target = if target_ix == line_ix {
            // Already on the first/last line: jump to the document edge,
            // mirroring macOS behavior.
            if down {
                self.content.len()
            } else {
                0
            }
        } else {
            let target_line = &layout.lines[target_ix];
            let local_point = point(pos.x, px(0.));
            let idx = target_line
                .closest_index_for_position(local_point, layout.line_height)
                .unwrap_or_else(|edge| edge);
            layout.line_starts[target_ix] + idx.min(target_line.text.len())
        };

        if extend {
            self.select_to(target, window, cx);
        } else {
            self.move_to(target, window, cx);
        }
    }

    // --- Mouse handling ---

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();

        let offset = self
            .document_index_for_point(event.position)
            .unwrap_or(self.content.len());

        match event.click_count {
            2 => {
                let range = self.word_range_around(offset);
                if range.is_empty() {
                    self.move_to(offset, window, cx);
                } else {
                    self.set_selection(range, window, cx);
                }
            }
            3 => {
                let range = self.line_range_around(offset);
                self.set_selection(range, window, cx);
            }
            _ => {
                if event.modifiers.shift {
                    self.select_to(offset, window, cx);
                } else {
                    self.move_to(offset, window, cx);
                }
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let offset = self
                .document_index_for_point(event.position)
                .unwrap_or(self.content.len());
            self.select_to(offset, window, cx);
        }
    }

    // --- Keyboard handling ---
    //
    // Only *editing* keys are handled here (and stop propagation). Printable
    // characters are left to fall through to the platform input handler /
    // IME, which delivers them via `replace_text_in_range`.

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // While an IME composition is active, let the input method handle
        // everything (the platform routes keys to the IME first anyway; this
        // guard covers keys that reach us via doCommandBySelector:).
        if self.marked_range.is_some() {
            return;
        }

        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let command = modifiers.platform;
        let key = keystroke.key.as_str();

        match key {
            "backspace" => {
                if self.selected_range.is_empty() {
                    let cursor = self.cursor_offset();
                    let previous = if command {
                        self.line_start_offset(cursor)
                    } else if modifiers.alt {
                        self.previous_word_boundary(cursor)
                    } else {
                        self.previous_boundary(cursor)
                    };
                    if previous == cursor {
                        window.play_system_bell();
                        cx.stop_propagation();
                        return;
                    }
                    self.select_to(previous, window, cx);
                }
                self.replace_text_in_range(None, "", window, cx);
                cx.stop_propagation();
            }
            "delete" => {
                if self.selected_range.is_empty() {
                    let cursor = self.cursor_offset();
                    let next = if command {
                        self.line_end_offset(cursor)
                    } else if modifiers.alt {
                        self.next_word_boundary(cursor)
                    } else {
                        self.next_boundary(cursor)
                    };
                    if next == cursor {
                        window.play_system_bell();
                        cx.stop_propagation();
                        return;
                    }
                    self.select_to(next, window, cx);
                }
                self.replace_text_in_range(None, "", window, cx);
                cx.stop_propagation();
            }
            "left" | "right" => {
                let forward = key == "right";
                let cursor = self.cursor_offset();

                // Without modifiers or shift, arrows collapse a selection to
                // its edge instead of moving from the caret.
                if !modifiers.shift && !command && !modifiers.alt && !self.selected_range.is_empty()
                {
                    let target = if forward {
                        self.selected_range.end
                    } else {
                        self.selected_range.start
                    };
                    self.move_to(target, window, cx);
                    cx.stop_propagation();
                    return;
                }

                let target = if command {
                    if forward {
                        self.line_end_offset(cursor)
                    } else {
                        self.line_start_offset(cursor)
                    }
                } else if modifiers.alt {
                    if forward {
                        self.next_word_boundary(cursor)
                    } else {
                        self.previous_word_boundary(cursor)
                    }
                } else if forward {
                    self.next_boundary(cursor)
                } else {
                    self.previous_boundary(cursor)
                };

                if modifiers.shift {
                    self.select_to(target, window, cx);
                } else {
                    self.move_to(target, window, cx);
                }
                cx.stop_propagation();
            }
            "up" | "down" => {
                self.move_vertical(key == "down", modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "home" => {
                if modifiers.shift {
                    self.select_to(0, window, cx);
                } else {
                    self.move_to(0, window, cx);
                }
                cx.stop_propagation();
            }
            "end" => {
                let end = self.content.len();
                if modifiers.shift {
                    self.select_to(end, window, cx);
                } else {
                    self.move_to(end, window, cx);
                }
                cx.stop_propagation();
            }
            "enter" => {
                // Mirror the GTK logic: with send_on_enter, enter sends and
                // shift+enter / ctrl+enter yield a newline; otherwise
                // ctrl+enter sends.
                let send_intent = if self.send_on_enter {
                    !modifiers.shift && !modifiers.control
                } else {
                    modifiers.control
                };
                if send_intent {
                    self.send(window, cx);
                } else if self.multi_line {
                    self.replace_text_in_range(None, "\n", window, cx);
                } else {
                    cx.emit(TextInputEvent::Submit);
                }
                cx.stop_propagation();
            }
            "a" if command => {
                self.move_to(0, window, cx);
                let end = self.content.len();
                self.select_to(end, window, cx);
                cx.stop_propagation();
            }
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_text_in_range(None, &text, window, cx);
                }
                cx.stop_propagation();
            }
            "c" if command => {
                if !self.selected_range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.content[self.selected_range.clone()].to_string(),
                    ));
                }
                cx.stop_propagation();
            }
            "x" if command => {
                if !self.selected_range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.content[self.selected_range.clone()].to_string(),
                    ));
                    self.replace_text_in_range(None, "", window, cx);
                }
                cx.stop_propagation();
            }
            "space" if command && modifiers.control => {
                window.show_character_palette();
                cx.stop_propagation();
            }
            _ => {
                // Everything else (printable characters, escape, tab, ...)
                // propagates: printable text is delivered through the input
                // handler, and escape/tab remain available to parent views.
            }
        }
    }

    /// Start or stop the caret blink task based on focus changes. Called from
    /// `render`, which is the earliest place both `window` and `cx` are
    /// available without changing the constructor signature.
    fn update_focus_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus_handle.is_focused(window);
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        self.cursor_visible = true;
        self.blink_task.take();
        if focused {
            self.blink_task = Some(cx.spawn(
                async move |this: WeakEntity<TextInput>, cx: &mut AsyncApp| loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    let Some(entity) = this.upgrade() else {
                        break;
                    };
                    cx.update(|app| {
                        entity.update(app, |this, cx| {
                            this.cursor_visible = !this.cursor_visible;
                            cx.notify();
                        });
                    });
                },
            ));
        }
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        // Single-line fields replace newlines with spaces (e.g. when pasting).
        let new_text = if self.multi_line {
            new_text.to_string()
        } else {
            new_text.replace('\n', " ")
        };

        self.content =
            (self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(self.content.to_string()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let new_text = if self.multi_line {
            new_text.to_string()
        } else {
            new_text.replace('\n', " ")
        };

        self.content =
            (self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        // `new_selected_range_utf16` is relative to the inserted text.
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextInputEvent::Changed(self.content.to_string()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        if layout.display_text != self.display_text() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let start = layout.position_for_document_index(element_bounds, range.start)?;
        let end = layout.position_for_document_index(element_bounds, range.end)?;
        // Union of caret-sized rectangles at both ends; used by the platform
        // to position the IME candidate window.
        Some(Bounds::from_corners(
            point(
                if start.x < end.x { start.x } else { end.x },
                if start.y < end.y { start.y } else { end.y },
            ),
            point(
                if start.x > end.x { start.x } else { end.x },
                (if start.y > end.y { start.y } else { end.y }) + layout.line_height,
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let Some(layout) = self.last_layout.as_ref() else {
            return Vec::new();
        };
        if layout.display_text != self.display_text() {
            return Vec::new();
        }
        let range = self.range_from_utf16(&range_utf16);
        let mut rects = Vec::new();

        for (line_ix, line) in layout.lines.iter().enumerate() {
            let line_start = layout.line_starts[line_ix];
            let line_end = line_start + line.text.len();
            if range.start > line_end || range.end < line_start {
                continue;
            }
            let local_sel_start = range.start.max(line_start) - line_start;
            let local_sel_end = range.end.min(line_end) - line_start;
            if local_sel_start >= local_sel_end {
                continue;
            }

            // Byte range of each visual row, derived from glyph indices.
            let rows: Vec<_> = line.rows().collect();
            let row_starts: Vec<usize> = rows
                .iter()
                .map(|row| {
                    row.runs()
                        .next()
                        .and_then(|(_, glyphs)| glyphs.first())
                        .map(|glyph| glyph.index)
                        .unwrap_or(0)
                })
                .collect();
            for row_ix in 0..rows.len() {
                let row_start = row_starts[row_ix];
                let row_end = if row_ix + 1 < rows.len() {
                    row_starts[row_ix + 1]
                } else {
                    line.text.len()
                };
                let start = local_sel_start.max(row_start);
                let end = local_sel_end.min(row_end);
                if start >= end {
                    continue;
                }
                let x0 = line.unwrapped_layout.x_for_index(start) - rows[row_ix].start_x();
                let x1 = line.unwrapped_layout.x_for_index(end) - rows[row_ix].start_x();
                let y = layout.line_y_offsets[line_ix] + layout.line_height * row_ix;
                rects.push(Bounds::new(
                    point(element_bounds.left() + x0, element_bounds.top() + y),
                    size(x1 - x0, layout.line_height),
                ));
            }
        }

        rects
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let layout = self.last_layout.as_ref()?;
        if layout.display_text != self.display_text() {
            return None;
        }
        let bounds = self.last_bounds?;
        let document_idx = layout.document_index_for_point(bounds, point)?;
        Some(self.offset_to_utf16(document_idx))
    }

    fn text_input_configuration(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration {
            autocorrect: true,
            autocapitalize: Autocapitalize::Sentences,
            suggestions: true,
            input_action: if self.send_on_enter {
                TextInputAction::Send
            } else {
                TextInputAction::Enter
            },
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Copy the colors out of the theme up front so the borrow of `cx`
        // ends before `update_focus_state` needs it mutably.
        let (text_color, placeholder_color, selection_color, cursor_color, input_background) = {
            let theme = self.app.read(cx).theme.read(cx);
            (
                theme.foreground,
                theme.muted_foreground,
                theme.accent.opacity(0.35),
                theme.accent,
                theme.input_background,
            )
        };

        self.update_focus_state(window, cx);

        div()
            .key_context("FlareTextInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .flex()
            .flex_col()
            .w_full()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(input_background)
            .text_color(text_color)
            .text_size(px(14.))
            .line_height(px(20.))
            .child(TextInputElement {
                input: cx.entity(),
                text_color,
                placeholder_color,
                selection_color,
                cursor_color,
            })
    }
}

/// The shaped text of one painted frame, kept on the entity so that event
/// handlers and platform geometry queries can map between byte offsets and
/// window coordinates without re-shaping.
struct ShapedTextLayout {
    lines: Vec<WrappedLine>,
    /// Document byte offset of each line's first character.
    line_starts: Vec<usize>,
    /// Y offset of each line relative to the element bounds' top.
    line_y_offsets: Vec<Pixels>,
    line_height: Pixels,
    /// The text that was shaped (content, or placeholder when empty). Used to
    /// detect stale layouts.
    display_text: SharedString,
}

impl ShapedTextLayout {
    /// Locate the line containing document byte offset `idx`, and the offset
    /// within that line's text.
    fn line_and_local_index(&self, idx: usize) -> (usize, usize) {
        let line_ix = self
            .line_starts
            .partition_point(|&start| start <= idx)
            .saturating_sub(1)
            .min(self.lines.len() - 1);
        let local = idx
            .saturating_sub(self.line_starts[line_ix])
            .min(self.lines[line_ix].text.len());
        (line_ix, local)
    }

    /// Window point of the caret at document byte offset `idx`.
    fn position_for_document_index(
        &self,
        bounds: Bounds<Pixels>,
        idx: usize,
    ) -> Option<Point<Pixels>> {
        if self.lines.is_empty() {
            return None;
        }
        let (line_ix, local) = self.line_and_local_index(idx);
        let pos = self.lines[line_ix].position_for_index(local, self.line_height)?;
        Some(point(
            bounds.left() + pos.x,
            bounds.top() + self.line_y_offsets[line_ix] + pos.y,
        ))
    }

    /// Document byte offset closest to a window point.
    fn document_index_for_point(
        &self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
    ) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let local = bounds.localize(&position)?;
        let line_ix = self
            .line_y_offsets
            .partition_point(|&offset| offset <= local.y)
            .saturating_sub(1)
            .min(self.lines.len() - 1);
        let line = &self.lines[line_ix];
        let line_local = point(local.x, local.y - self.line_y_offsets[line_ix]);
        let idx = line
            .closest_index_for_position(line_local, self.line_height)
            .unwrap_or_else(|edge| edge);
        Some(self.line_starts[line_ix] + idx.min(line.text.len()))
    }
}

/// Build the [`TextRun`]s covering `display_len` bytes: the selection gets a
/// background color, the IME marked (composing) range gets an underline.
/// Painting the runs' backgrounds highlights the selection per visual row,
/// which handles soft-wrapped lines correctly.
fn build_text_runs(
    input: &TextInput,
    display_len: usize,
    font: &Font,
    color: Hsla,
    selection_color: Hsla,
    placeholder_shown: bool,
) -> Vec<TextRun> {
    if display_len == 0 {
        return Vec::new();
    }

    // Selection/marked ranges are content coordinates; they only apply when
    // the content itself is displayed (not the placeholder).
    let selection = if placeholder_shown || input.selected_range.is_empty() {
        None
    } else {
        Some(input.selected_range.clone())
    };
    let marked = if placeholder_shown {
        None
    } else {
        input.marked_range.clone()
    };

    let mut boundaries = vec![0, display_len];
    if let Some(selection) = &selection {
        boundaries.push(selection.start.min(display_len));
        boundaries.push(selection.end.min(display_len));
    }
    if let Some(marked) = &marked {
        boundaries.push(marked.start.min(display_len));
        boundaries.push(marked.end.min(display_len));
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut runs = Vec::new();
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if end <= start {
            continue;
        }
        let in_selection = selection
            .as_ref()
            .is_some_and(|sel| start >= sel.start && end <= sel.end);
        let in_marked = marked
            .as_ref()
            .is_some_and(|marked| start >= marked.start && end <= marked.end);
        runs.push(TextRun {
            len: end - start,
            font: font.clone(),
            color,
            background_color: in_selection.then_some(selection_color),
            underline: in_marked.then_some(UnderlineStyle {
                color: Some(color),
                thickness: px(1.),
                wavy: false,
            }),
            strikethrough: None,
        });
    }
    runs
}

/// The custom element that shapes, measures, and paints the text, and installs
/// the platform input handler during `paint`.
struct TextInputElement {
    input: Entity<TextInput>,
    text_color: Hsla,
    placeholder_color: Hsla,
    selection_color: Hsla,
    cursor_color: Hsla,
}

struct TextInputPrepaintState {
    layout: Option<ShapedTextLayout>,
    cursor: Option<PaintQuad>,
}

impl Element for TextInputElement {
    type RequestLayoutState = ();
    type PrepaintState = TextInputPrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // Capture the text style now: the measure closure runs during the
        // layout solve, when the window's text style stack is no longer ours.
        let input = self.input.clone();
        let text_style = window.text_style();
        let font = text_style.font();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let color = text_style.color;

        let mut style = Style::default();
        style.size.width = relative(1.).into();

        let layout_id = window.request_measured_layout(
            style,
            move |known_dimensions, available_space, window, cx| {
                let display_text = input.read(cx).display_text();
                let wrap_width = known_dimensions.width.or(match &available_space.width {
                    AvailableSpace::Definite(width) => Some(*width),
                    _ => None,
                });
                let run = TextRun {
                    len: display_text.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let lines = window
                    .text_system()
                    .shape_text(display_text, font_size, &[run], wrap_width, None)
                    .unwrap_or_default();
                let rows: usize = lines.iter().map(|line| line.row_count()).sum();
                let height = line_height * rows.max(1);
                let width = known_dimensions.width.unwrap_or_else(|| {
                    wrap_width.unwrap_or_else(|| {
                        lines.iter().map(|line| line.width()).fold(px(0.), |a, b| {
                            if b > a {
                                b
                            } else {
                                a
                            }
                        })
                    })
                });
                size(width, height)
            },
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let display_text = input.display_text();
        let placeholder_shown = input.content.is_empty();
        let text_style = window.text_style();
        let font = text_style.font();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let base_color = if placeholder_shown {
            self.placeholder_color
        } else {
            self.text_color
        };

        let runs = build_text_runs(
            input,
            display_text.len(),
            &font,
            base_color,
            self.selection_color,
            placeholder_shown,
        );

        let wrap_width = if bounds.size.width > px(0.) {
            Some(bounds.size.width)
        } else {
            None
        };
        let lines: Vec<WrappedLine> = window
            .text_system()
            .shape_text(display_text.clone(), font_size, &runs, wrap_width, None)
            .unwrap_or_default()
            .into_iter()
            .collect();

        let mut line_starts = Vec::with_capacity(lines.len());
        let mut line_y_offsets = Vec::with_capacity(lines.len());
        let mut start = 0usize;
        let mut y = px(0.);
        for line in &lines {
            line_starts.push(start);
            line_y_offsets.push(y);
            start += line.text.len() + 1; // +1 for the '\n' (shape_text splits on it)
            y += line_height * line.row_count();
        }

        let layout = ShapedTextLayout {
            lines,
            line_starts,
            line_y_offsets,
            line_height,
            display_text,
        };

        let cursor = if input.selected_range.is_empty() && input.cursor_visible {
            let cursor_offset = input.cursor_offset().min(input.content.len());
            layout
                .position_for_document_index(bounds, cursor_offset)
                .map(|pos| {
                    fill(
                        Bounds::new(pos, size(px(2.), line_height)),
                        self.cursor_color,
                    )
                })
        } else {
            None
        };

        TextInputPrepaintState {
            layout: Some(layout),
            cursor,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Install the platform input handler for the focused element.
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        if let Some(layout) = prepaint.layout.as_ref() {
            let line_height = layout.line_height;
            // Selection backgrounds first, then the text itself.
            for (line_ix, line) in layout.lines.iter().enumerate() {
                let origin = point(bounds.left(), bounds.top() + layout.line_y_offsets[line_ix]);
                if let Err(err) =
                    line.paint_background(origin, line_height, TextAlign::Left, None, window, cx)
                {
                    log::warn!("text input background paint failed: {err}");
                }
            }
            for (line_ix, line) in layout.lines.iter().enumerate() {
                let origin = point(bounds.left(), bounds.top() + layout.line_y_offsets[line_ix]);
                if let Err(err) = line.paint(origin, line_height, TextAlign::Left, None, window, cx)
                {
                    log::warn!("text input paint failed: {err}");
                }
            }
        }

        let input = self.input.read(cx);
        if input.focused && input.cursor_visible && focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }

        // Keep the layout around for hit-testing and platform geometry queries.
        self.input.update(cx, |input, _cx| {
            input.last_layout = prepaint.layout.take();
            input.last_bounds = Some(bounds);
        });
    }
}
