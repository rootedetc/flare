use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use super::format_size;
use crate::models::Attachment;
use crate::FlareApp;

/// File attachment viewer — mirrors `src/gui/components/attachment_file.rs`
/// from the GTK version.
///
/// Shows a file icon tile with the file extension, the file name and size,
/// and a download indicator. Clicking the row toggles a mock downloaded
/// state (the GTK version opens a save dialog and downloads the file).
pub struct AttachmentFile {
    app: Entity<FlareApp>,
    attachment: Attachment,
    focus_handle: FocusHandle,
    downloaded: bool,
}

impl AttachmentFile {
    pub fn new(app: Entity<FlareApp>, attachment: Attachment, cx: &mut Context<Self>) -> Self {
        let downloaded = attachment.local_path.is_some();
        Self {
            app,
            attachment,
            focus_handle: cx.focus_handle(),
            downloaded,
        }
    }

    fn toggle_downloaded(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.downloaded = !self.downloaded;
        cx.notify();
    }
}

impl Render for AttachmentFile {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let downloaded = self.downloaded;
        let element_id = self.attachment.id.as_u128() as u64;
        let file_name = SharedString::from(self.attachment.file_name.clone());
        let size = SharedString::from(format_size(self.attachment.size));
        let extension = SharedString::from(file_extension(&self.attachment.file_name));

        div()
            .track_focus(&self.focus_handle)
            .id(("attachment-file", element_id))
            .flex()
            .items_center()
            .gap_3()
            .w(px(280.0))
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.input_background)
            .cursor_pointer()
            .hover(|s| s.border_color(theme.accent))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.toggle_downloaded(window, cx);
            }))
            .child(
                // File icon tile with the extension as label.
                div()
                    .size(px(40.0))
                    .rounded_lg()
                    .bg(theme.sidebar_background)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme.muted_foreground)
                    .child(extension),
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
                            .child(file_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(size),
                    ),
            )
            .child(
                // Download / downloaded indicator.
                div()
                    .size(px(28.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(downloaded, |el| el.text_color(theme.accent))
                    .when(!downloaded, |el| el.text_color(theme.muted_foreground))
                    .child(if downloaded { "✓" } else { "⬇" }),
            )
    }
}

/// Uppercase file extension (at most 4 characters) for the icon tile,
/// e.g. "PDF" for "document.pdf". Falls back to "FILE".
fn file_extension(file_name: &str) -> String {
    match file_name.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => ext.chars().take(4).collect::<String>().to_uppercase(),
        _ => "FILE".to_string(),
    }
}
