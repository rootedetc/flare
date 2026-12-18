use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use super::{format_duration, mock_sample};
use crate::models::Attachment;
use crate::FlareApp;

/// Audio attachment viewer (voice messages) — mirrors
/// `src/gui/components/attachment_audio.rs` from the GTK version.
///
/// Shows a play/pause button next to a waveform placeholder and the
/// duration, like the GTK `MediaControls` (which requests a width of 250).
/// Clicking the button toggles a mock playback state until real audio
/// playback is wired up; the waveform bars are deterministic mock peaks
/// derived from the attachment id.
pub struct AttachmentAudio {
    app: Entity<FlareApp>,
    attachment: Attachment,
    focus_handle: FocusHandle,
    playing: bool,
}

impl AttachmentAudio {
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

impl Render for AttachmentAudio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let playing = self.playing;
        let element_id = self.attachment.id.as_u128() as u64;
        let seed = self.attachment.id.as_u128();
        let duration = self
            .attachment
            .duration
            .map(format_duration)
            .unwrap_or_else(|| "0:00".to_string());
        let bar_color = if playing {
            theme.accent
        } else {
            theme.muted_foreground
        };

        div()
            .track_focus(&self.focus_handle)
            .flex()
            .items_center()
            .gap_2()
            .w(px(250.0))
            .child(
                // Play/pause button.
                div()
                    .id(("attachment-audio-play", element_id))
                    .size(px(36.0))
                    .rounded_full()
                    .bg(theme.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(gpui::white())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.accent.alpha(0.8)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_playback(window, cx);
                    }))
                    .child(if playing { "❚❚" } else { "▶" }),
            )
            .child(
                // Waveform placeholder — mock peaks until real ones are available.
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .h(px(28.0))
                    .children((0..24).map(|i| {
                        let height = 6 + mock_sample(seed, i, 22);
                        div()
                            .w(px(3.0))
                            .h(px(height as f32))
                            .rounded_full()
                            .bg(bar_color)
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(duration)),
            )
    }
}
