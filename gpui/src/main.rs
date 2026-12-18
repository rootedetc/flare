use gpui::{
    actions, div, prelude::*, px, size, App, AppContext, Bounds, Context, Entity, FocusHandle,
    SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use gpui_platform::application;

mod backend;
mod models;
mod platform;
mod theme;
mod views;

use backend::{BackendEvent, Manager, MemoryStore, SetupState};
use models::{Channel, ChannelId};
use theme::FlareTheme;
use views::{message_view::MessageView, setup_view::SetupView};

actions!(flare, [Quit, OpenSettings]);

/// Root application entity — holds global state shared across all windows.
pub struct FlareApp {
    theme: Entity<FlareTheme>,
    manager: Manager<MemoryStore>,
    is_setup_complete: bool,
}

impl FlareApp {
    fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            theme: FlareTheme::new(cx),
            manager: Manager::demo(),
            // Demo mode: the MemoryStore comes pre-filled, so skip the setup
            // flow and show the chat UI immediately. Wire this to
            // `manager.setup_state()` once the real backend is integrated.
            is_setup_complete: true,
        })
    }
}

/// Main application window — mirrors the GTK `Window` layout:
/// left sidebar (channel list) + right content area (messages).
struct MainWindow {
    app: Entity<FlareApp>,
    message_view: Entity<MessageView>,
    setup_view: Entity<SetupView>,
    channels: Vec<Channel>,
    selected_id: Option<ChannelId>,
    focus_handle: FocusHandle,
}

impl MainWindow {
    fn new(app: Entity<FlareApp>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message_view = cx.new(|cx| MessageView::new(app.clone(), cx));
        let setup_view = cx.new(|cx| SetupView::new(app.clone(), cx));

        // Load the channel list from the backend and select the first
        // channel so the demo is usable right away.
        let manager = app.read(cx).manager.clone();
        cx.spawn(async move |this, cx| {
            let channels = manager.list_channels().await.unwrap_or_default();
            log::debug!("Loaded {} channels from the backend", channels.len());
            let _ = this.update(cx, |this, cx| {
                this.channels = channels;
                if this.selected_id.is_none() {
                    if let Some(first) = this.channels.first() {
                        let channel_id = first.id;
                        this.select_channel(channel_id, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();

        // Bridge the backend's std::sync::mpsc event bus into the GPUI event
        // loop: a blocking thread forwards events into a futures channel,
        // and a GPUI task applies them to the UI. The task exits (and takes
        // the thread down with it) once this window is released.
        let backend_rx = app.read(cx).manager.subscribe();
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<BackendEvent>();
        std::thread::spawn(move || {
            while let Ok(event) = backend_rx.recv() {
                if tx.unbounded_send(event).is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(event) = rx.next().await {
                let alive = this
                    .update(cx, |this, cx| this.handle_backend_event(event, cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        Self {
            app,
            message_view,
            setup_view,
            channels: Vec::new(),
            selected_id: None,
            focus_handle: cx.focus_handle(),
        }
    }

    fn select_channel(&mut self, channel_id: ChannelId, cx: &mut Context<Self>) {
        log::debug!("Selected channel {channel_id}");
        self.selected_id = Some(channel_id);
        self.message_view
            .update(cx, |view, cx| view.set_channel(channel_id, cx));

        // Mark the channel as read; the backend broadcasts ChannelUpdated,
        // which refreshes the sidebar through the event bridge.
        let manager = self.app.read(cx).manager.clone();
        cx.spawn(async move |_this, _cx| {
            if let Err(error) = manager.mark_read(channel_id).await {
                log::error!("Failed to mark channel as read: {error}");
            }
        })
        .detach();

        cx.notify();
    }

    /// Apply a backend event to the UI state.
    fn handle_backend_event(&mut self, event: BackendEvent, cx: &mut Context<Self>) {
        match &event {
            BackendEvent::NewMessage(_) => {
                self.message_view.update(cx, |view, cx| {
                    view.handle_backend_event(&event, cx);
                });
            }
            BackendEvent::ChannelUpdated(channel) => {
                let channel = channel.clone();
                if let Some(existing) = self.channels.iter_mut().find(|c| c.id == channel.id) {
                    *existing = channel;
                }
                cx.notify();
            }
            BackendEvent::SetupResult(state) => {
                if *state == SetupState::Finished {
                    self.app.update(cx, |app, _cx| {
                        app.is_setup_complete = true;
                    });
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn quit(&mut self, _: &Quit, _window: &mut Window, cx: &mut Context<Self>) {
        cx.quit();
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let setup_complete = self.app.read(cx).is_setup_complete;

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(".SystemUIFont")
            .on_action(cx.listener(Self::quit))
            .children(if setup_complete {
                Some(
                    div()
                        .size_full()
                        .flex()
                        .flex_row()
                        // Sidebar — rendered inline from backend data.
                        //
                        // NOTE: `views/channel_list.rs` currently renders
                        // hardcoded demo channels whose ids do not exist in
                        // the backend store, and emits no selection events,
                        // so it cannot be wired to the MessageView yet.
                        // Once ChannelList loads channels from the Manager
                        // and emits a selection event, replace this block
                        // with the ChannelList entity and subscribe to that
                        // event here in MainWindow.
                        .child(
                            div()
                                .w(px(280.0))
                                .h_full()
                                .flex()
                                .flex_col()
                                .border_r_1()
                                .border_color(theme.sidebar_border)
                                .bg(theme.sidebar_background)
                                .child(
                                    // Header
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_4()
                                        .py_3()
                                        .border_b_1()
                                        .border_color(theme.sidebar_border)
                                        .child(
                                            div()
                                                .text_lg()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .child("Flare"),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child("Signal"),
                                        ),
                                )
                                .child(
                                    // Channel list items
                                    div()
                                        .id("channel-list-scroll")
                                        .flex_1()
                                        .overflow_y_scroll()
                                        .children(self.channels.iter().enumerate().map(
                                            |(idx, channel)| {
                                                let is_selected =
                                                    self.selected_id == Some(channel.id);
                                                let bg = if is_selected {
                                                    theme.sidebar_selected
                                                } else {
                                                    theme.sidebar_background
                                                };
                                                let channel_id = channel.id;
                                                let name =
                                                    SharedString::from(channel.name.clone());
                                                let initial = SharedString::from(
                                                    channel
                                                        .name
                                                        .chars()
                                                        .next()
                                                        .map(|c| c.to_string())
                                                        .unwrap_or_default(),
                                                );
                                                let last_msg = channel
                                                    .last_message
                                                    .as_ref()
                                                    .map(|m| SharedString::from(m.body.clone()))
                                                    .unwrap_or_default();
                                                let unread = channel.unread_count;

                                                div()
                                                    .id(("channel-item", idx))
                                                    .flex()
                                                    .items_center()
                                                    .gap_3()
                                                    .px_4()
                                                    .py_2()
                                                    .bg(bg)
                                                    .hover(|s| s.bg(theme.sidebar_hover))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        move |this, _, _window, cx| {
                                                            this.select_channel(channel_id, cx);
                                                        },
                                                    ))
                                                    .child(
                                                        // Avatar placeholder
                                                        div()
                                                            .size(px(40.0))
                                                            .rounded_full()
                                                            .bg(theme.accent)
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_color(gpui::white())
                                                            .font_weight(
                                                                gpui::FontWeight::SEMIBOLD,
                                                            )
                                                            .child(initial),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .flex()
                                                            .flex_col()
                                                            .overflow_hidden()
                                                            .child(
                                                                div()
                                                                    .font_weight(
                                                                        gpui::FontWeight::MEDIUM,
                                                                    )
                                                                    .truncate()
                                                                    .child(name),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_sm()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .truncate()
                                                                    .child(last_msg),
                                                            ),
                                                    )
                                                    .when(unread > 0, |el| {
                                                        el.child(
                                                            div()
                                                                .size(px(20.0))
                                                                .rounded_full()
                                                                .bg(theme.accent)
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .text_xs()
                                                                .text_color(gpui::white())
                                                                .child(SharedString::from(
                                                                    unread.to_string(),
                                                                )),
                                                        )
                                                    })
                                            },
                                        )),
                                ),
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
