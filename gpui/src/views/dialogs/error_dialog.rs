use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use crate::FlareApp;

use super::backdrop_color;

/// Error dialog — mirrors `src/gui/error_dialog.rs` from the GTK version.
/// An alert-style dialog with a heading, the error message, optional secondary
/// information and conditional "Report Issue" / "Relink" responses.
pub struct ErrorDialog {
    app: Entity<FlareApp>,
    title: String,
    body: String,
    secondary_error: Option<String>,
    should_report: bool,
    should_relink: bool,
    visible: bool,
    focus_handle: FocusHandle,
}

impl ErrorDialog {
    /// Create a dialog for an error, like `ErrorDialog::new` in the GTK version.
    pub fn for_error(
        app: Entity<FlareApp>,
        title: impl Into<String>,
        body: impl Into<String>,
        secondary_error: Option<String>,
        should_report: bool,
        should_relink: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            app,
            title: title.into(),
            body: body.into(),
            secondary_error,
            should_report,
            should_relink,
            visible: false,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Create a dialog with demo error content.
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self::for_error(
            app,
            "Something Went Wrong",
            "Failed to send the message. Please check your connection and try again.",
            Some("Network timeout after 30 seconds (error code 42)".to_string()),
            true,
            true,
            cx,
        )
    }

    pub fn open(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        cx.notify();
    }

    pub fn close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        cx.notify();
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    fn report(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // TODO: open the issue tracker URL, like the GTK UriLauncher.
        log::info!("Report issue requested");
        self.visible = false;
        cx.notify();
    }

    fn relink(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // TODO: activate the "unlink" action on the window, like the GTK version.
        log::info!("Relink requested");
        self.visible = false;
        cx.notify();
    }
}

impl Render for ErrorDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let visible = self.visible;

        let title = SharedString::from(self.title.clone());
        let body = SharedString::from(self.body.clone());
        let secondary = self.secondary_error.clone().map(SharedString::from);
        let should_report = self.should_report;
        let should_relink = self.should_relink;

        div()
            .id("error-dialog")
            .track_focus(&self.focus_handle)
            .when(visible, |el| {
                el.absolute()
                    .size_full()
                    .bg(backdrop_color())
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close(window, cx);
                    }))
                    .child(
                        div()
                            .id("error-dialog-panel")
                            .w(px(400.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_3()
                            .p_6()
                            .bg(theme.background)
                            .text_color(theme.foreground)
                            .border_1()
                            .border_color(theme.border)
                            .rounded_lg()
                            .shadow_lg()
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.stop_propagation();
                            }))
                            .child(
                                // Error icon
                                div()
                                    .size(px(56.0))
                                    .rounded_full()
                                    .bg(theme.destructive)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_2xl()
                                    .text_color(gpui::white())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("!"),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_center()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .text_center()
                                    .child(body),
                            )
                            .children(secondary.map(|secondary| {
                                div()
                                    .w_full()
                                    .p_2()
                                    .rounded_lg()
                                    .bg(theme.input_background)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .text_center()
                                    .child(secondary)
                            }))
                            .child(
                                // Responses
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .mt_2()
                                    .when(should_report, |el| {
                                        el.child(
                                            div()
                                                .id("error-dialog-report")
                                                .px_4()
                                                .py_2()
                                                .rounded_lg()
                                                .border_1()
                                                .border_color(theme.border)
                                                .text_sm()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(theme.sidebar_hover))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.report(window, cx);
                                                }))
                                                .child("Report Issue"),
                                        )
                                    })
                                    .when(should_relink, |el| {
                                        el.child(
                                            div()
                                                .id("error-dialog-relink")
                                                .px_4()
                                                .py_2()
                                                .rounded_lg()
                                                .border_1()
                                                .border_color(theme.border)
                                                .text_sm()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(theme.sidebar_hover))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.relink(window, cx);
                                                }))
                                                .child("Relink"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("error-dialog-ok")
                                            .px_4()
                                            .py_2()
                                            .rounded_lg()
                                            .bg(theme.accent)
                                            .text_sm()
                                            .text_color(gpui::white())
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close(window, cx);
                                            }))
                                            .child("OK"),
                                    ),
                            ),
                    )
            })
    }
}
