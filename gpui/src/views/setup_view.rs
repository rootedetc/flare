use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, Window};

use crate::FlareApp;

/// Setup/linking view — mirrors `src/gui/setup_window.rs` from the GTK version.
/// Shown when the app is not yet linked to a Signal account.
pub struct SetupView {
    app: Entity<FlareApp>,
    focus_handle: FocusHandle,
}

impl SetupView {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for SetupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .p_12()
            .child(
                // Logo / icon
                div()
                    .size(px(80.0))
                    .rounded_full()
                    .bg(theme.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_3xl()
                            .text_color(gpui::white())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("F"),
                    ),
            )
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Welcome to Flare"),
            )
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .text_center()
                    .max_w(px(400.0))
                    .child(
                        "Link this device to your Signal account to start messaging. \
                         Open Signal on your phone and scan the QR code.",
                    ),
            )
            .child(
                // QR code placeholder
                div()
                    .size(px(200.0))
                    .bg(gpui::white())
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_color(gpui::black())
                            .child("QR Code"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .id("link-primary")
                            .px_6()
                            .py_2()
                            .rounded_lg()
                            .bg(theme.accent)
                            .text_color(gpui::white())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .cursor_pointer()
                            .child("Link as Primary Device"),
                    )
                    .child(
                        div()
                            .id("link-existing")
                            .px_6()
                            .py_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .child("Link Existing Device"),
                    ),
            )
    }
}
