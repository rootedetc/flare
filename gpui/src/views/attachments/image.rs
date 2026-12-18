use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use super::{blurhash_color, caption};
use crate::models::Attachment;
use crate::FlareApp;

/// Image attachment viewer — mirrors `src/gui/components/attachment_image.rs`
/// from the GTK version.
///
/// Shows a placeholder tinted with the attachment's blurhash color until
/// real image loading is wired up. Clicking the image toggles between a
/// compact thumbnail and an expanded view (the GTK version opens a
/// full-screen image viewer).
pub struct AttachmentImage {
    app: Entity<FlareApp>,
    attachment: Attachment,
    focus_handle: FocusHandle,
    expanded: bool,
}

impl AttachmentImage {
    pub fn new(app: Entity<FlareApp>, attachment: Attachment, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            attachment,
            focus_handle: cx.focus_handle(),
            expanded: false,
        }
    }

    fn toggle_expanded(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        cx.notify();
    }
}

impl Render for AttachmentImage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let placeholder =
            blurhash_color(self.attachment.blurhash.as_deref(), theme.input_background);
        let (width, height) = if self.expanded {
            (px(480.0), px(320.0))
        } else {
            (px(240.0), px(160.0))
        };
        let element_id = self.attachment.id.as_u128() as u64;
        let dimensions = self
            .attachment
            .width
            .zip(self.attachment.height)
            .map(|(w, h)| SharedString::from(format!("{w}×{h}")));

        div()
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id(("attachment-image", element_id))
                    .w(width)
                    .h(height)
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(placeholder)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme.accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_expanded(window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .text_color(gpui::white())
                            .child(div().text_2xl().child("🖼"))
                            .children(dimensions.map(|dims| {
                                div()
                                    .text_xs()
                                    .text_color(gpui::white())
                                    .child(dims)
                            })),
                    ),
            )
            .child(caption(theme, &self.attachment))
    }
}
