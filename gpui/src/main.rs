use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, SharedString, TitlebarOptions,
    Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, size,
};
use gpui_platform::application;

mod theme;
mod models;
mod views;
mod backend;

use theme::FlareTheme;
use views::{
    channel_list::ChannelList,
    message_view::MessageView,
    setup_view::SetupView,
};

actions!(flare, [Quit, OpenSettings]);

/// Root application entity — holds global state shared across all windows.
pub struct FlareApp {
    theme: Entity<FlareTheme>,
    is_setup_complete: bool,
}

impl FlareApp {
    fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            theme: FlareTheme::new(cx),
            is_setup_complete: false,
        })
    }
}

/// Main application window — mirrors the GTK `Window` layout:
/// left sidebar (channel list) + right content area (messages).
struct MainWindow {
    app: Entity<FlareApp>,
    channel_list: Entity<ChannelList>,
    message_view: Entity<MessageView>,
    setup_view: Entity<SetupView>,
    focus_handle: FocusHandle,
}

impl MainWindow {
    fn new(app: Entity<FlareApp>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let channel_list = cx.new(|cx| ChannelList::new(app.clone(), cx));
        let message_view = cx.new(|cx| MessageView::new(app.clone(), cx));
        let setup_view = cx.new(|cx| SetupView::new(app.clone(), cx));

        Self {
            app,
            channel_list,
            message_view,
            setup_view,
            focus_handle: cx.focus_handle(),
        }
    }

    fn quit(&mut self, _: &Quit, _window: &mut Window, cx: &mut Context<Self>) {
        cx.quit();
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let is_setup = self.app.read(cx).is_setup_complete;

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(".SystemUIFont")
            .on_action(cx.listener(Self::quit))
            .children(if is_setup {
                Some(
                    div()
                        .size_full()
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .w(px(280.0))
                                .h_full()
                                .border_r_1()
                                .border_color(theme.sidebar_border)
                                .bg(theme.sidebar_background)
                                .child(self.channel_list.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .child(self.message_view.clone()),
                        ),
                )
            } else {
                Some(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(self.setup_view.clone()),
                )
            })
    }
}

fn main() {
    env_logger::init();

    application().run(|cx: &mut App| {
        let app = FlareApp::new(cx);

        let bounds = Bounds::centered(None, size(px(1000.0), px(700.0)), cx);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("Flare")),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| MainWindow::new(app.clone(), window, cx)),
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
