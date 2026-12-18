use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use super::{blurhash_color, caption, format_duration};
use crate::models::Attachment;
use crate::FlareApp;

/// Video attachment viewer — mirrors `src/gui/components/attachment_video.rs`
/// from the GTK version.
///
/// Shows a thumbnail placeholder tinted with the attachment's blurhash color
/// and a play button overlay, like the GTK `MediaControls`. Clicking toggles
/// a mock playback state until real media playback is wired up.
pub struct AttachmentVideo {
    app: Entity<FlareApp>,
    attachment: Attachment,
    focus_handle: FocusHandle,
    playing: bool,
}

impl AttachmentVideo {
    pub fn new(app: Entity<FlareApp>, attachment: Attachment, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            attachment,
            focus_handle: cx.focus_handle(),
            playing: false,
        }
    }

    fn toggle_playback(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.playing = !self.playing;
        cx.notify();
    }
}

impl Render for AttachmentVideo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let placeholder =
            blurhash_color(self.attachment.blurhash.as_deref(), theme.input_background);
        let playing = self.playing;
        let element_id = self.attachment.id.as_u128() as u64;
        let duration = self
            .attachment
            .duration
            .map(|d| SharedString::from(format_duration(d)));

        div()
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id(("attachment-video", element_id))
                    .w(px(280.0))
                    .h(px(160.0))
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(placeholder)
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme.accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_playback(window, cx);
                    }))
                    .child(
                        // Play/pause button overlay, centered on the thumbnail.
                        div()
                            .absolute()
                            .top(px(56.0))
                            .left(px(116.0))
                            .size(px(48.0))
                            .rounded_full()
                            .bg(theme.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_lg()
                            .text_color(gpui::white())
                            .child(if playing { "❚❚" } else { "▶" }),
                    )
                    .children(duration.map(|duration| {
                        // Duration badge in the bottom-right corner.
                        div()
                            .absolute()
                            .bottom(px(8.0))
                            .right(px(8.0))
                            .px_2()
                            .py_1()
                            .rounded_lg()
                            .bg(gpui::black().alpha(0.6))
                            .text_xs()
                            .text_color(gpui::white())
                            .child(duration)
                    })),
            )
            .child(caption(theme, &self.attachment))
    }
}
