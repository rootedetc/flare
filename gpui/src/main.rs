//! Flare GPUI port — application entry point and central integration point.
//!
//! This module wires everything together:
//!
//! - the macOS menu bar ([`set_app_menus`]) and keyboard shortcuts
//!   ([`bind_key_bindings`]), whose actions are handled either globally
//!   ([`register_global_actions`]) or by [`MainWindow`],
//! - the backend: the in-memory demo store by default, or the real
//!   [`SignalManager`] when `FLARE_BACKEND=signal` is set (see
//!   [`FlareApp::create_backend`]),
//! - UI routing between the setup flow ([`SetupView`]) and the chat UI
//!   based on the backend's [`SetupState`],
//! - all modal dialogs as overlays on top of the main content.

use std::path::PathBuf;
use std::sync::mpsc;

use anyhow::Result;
use gpui::{
    actions, div, prelude::*, px, size, AnyWindowHandle, App, AppContext, Bounds, Context, Entity,
    FocusHandle, KeyBinding, Menu, MenuItem, OsAction, SharedString, Subscription, SystemMenuType,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use gpui_platform::application;

mod backend;
mod models;
mod platform;
mod theme;
mod views;

use backend::{BackendEvent, Manager, MemoryStore, SetupState, SignalManager};
use models::{Channel, ChannelId};
use theme::FlareTheme;
use views::channel_list::{ChannelList, ChannelListEvent};
use views::dialogs::{
    ChannelInfoDialog, ErrorDialog, LinkedDevicesDialog, NewChannelDialog, PreferencesDialog,
};
use views::{message_view::MessageView, setup_view::SetupView};

actions!(flare, [
    Quit,
    About,
    OpenPreferences,
    OpenLinkedDevices,
    OpenDocumentation,
    ReportIssue,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    ToggleSidebar,
    ToggleDarkMode,
    NewChannel,
    ChannelInfo,
    MarkAllRead,
    MinimizeWindow,
    ZoomWindow,
    CloseWindow,
    FocusSearch,
    CloseDialog,
]);

/// Which backend the app is running against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackendKind {
    /// In-memory demo store — the default, works without Signal credentials.
    Demo,
    /// Real Signal backend ([`SignalManager`]), selected with
    /// `FLARE_BACKEND=signal`.
    Signal,
}

/// The backend `MainWindow` talks to.
///
/// This is deliberately separate from `FlareApp::manager`: the views
/// (`MessageView`, `SetupView`) are written against the concrete
/// `Manager<MemoryStore>` API — `SetupView` even stores
/// `app.read(cx).manager.clone()` in a `Manager<MemoryStore>` field — so
/// `FlareApp::manager` stays the demo manager and this enum selects what
/// `MainWindow` itself uses (event subscription, channel list, mark-read).
/// In demo mode (the default) both are the same demo manager; with
/// `FLARE_BACKEND=signal` `MainWindow` talks to the real [`SignalManager`].
///
/// NOTE: because the views still use the demo manager, in real-backend mode
/// the message list and setup view are not yet backed by Signal data —
/// switching them over requires changes in their own files (their owners
/// have noted the same in their doc comments).
#[derive(Clone)]
enum ActiveBackend {
    Demo(Manager<MemoryStore>),
    Signal(SignalManager),
}

impl ActiveBackend {
    fn subscribe(&self) -> mpsc::Receiver<BackendEvent> {
        match self {
            Self::Demo(manager) => manager.subscribe(),
            Self::Signal(manager) => manager.subscribe(),
        }
    }

    async fn list_channels(&self) -> Result<Vec<Channel>> {
        match self {
            Self::Demo(manager) => manager.list_channels().await,
            Self::Signal(manager) => manager.list_channels().await,
        }
    }

    async fn mark_read(&self, channel_id: ChannelId) -> Result<()> {
        match self {
            Self::Demo(manager) => manager.mark_read(channel_id).await,
            Self::Signal(manager) => manager.mark_read(channel_id).await,
        }
    }
}

/// Root application entity — holds global state shared across all windows.
pub struct FlareApp {
    theme: Entity<FlareTheme>,
    /// The demo backend (in-memory store). This field keeps its original
    /// name and concrete type because the views are written against the
    /// `Manager<MemoryStore>` API (see [`ActiveBackend`]); in demo mode it
    /// is also the active backend.
    manager: Manager<MemoryStore>,
    /// The real Signal backend, started when `FLARE_BACKEND=signal` is set.
    signal_manager: Option<SignalManager>,
    backend_kind: BackendKind,
    /// Current state of the setup state machine; drives the routing between
    /// the setup view and the chat UI. Updated on `BackendEvent::SetupResult`.
    setup_state: SetupState,
    dark_mode: bool,
}

impl FlareApp {
    fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let (signal_manager, backend_kind) = Self::create_backend();
            log::info!("Flare starting with the {backend_kind:?} backend");
            let manager = Manager::demo();
            let setup_state = match backend_kind {
                // Demo mode: the MemoryStore comes pre-filled, so skip the
                // setup flow and show the chat UI immediately.
                BackendKind::Demo => SetupState::Finished,
                // Real backend: route on the backend's actual setup state;
                // it emits SetupResult events as the state machine advances.
                BackendKind::Signal => signal_manager
                    .as_ref()
                    .map(|m| m.setup_state())
                    .unwrap_or(SetupState::Pending),
            };
            Self {
                theme: FlareTheme::new(cx),
                manager,
                signal_manager,
                backend_kind,
                setup_state,
                dark_mode: true,
            }
        })
    }

    /// The backend `MainWindow` should talk to (see [`ActiveBackend`]).
    fn active_backend(&self) -> ActiveBackend {
        match &self.signal_manager {
            Some(manager) => ActiveBackend::Signal(manager.clone()),
            None => ActiveBackend::Demo(self.manager.clone()),
        }
    }

    /// Choose the backend from the environment: `FLARE_BACKEND=signal`
    /// starts the real Signal backend (data dir from `FLARE_DATA_DIR`,
    /// defaulting to `~/.local/share/flare-gpui`); anything else — or a
    /// startup failure — falls back to the in-memory demo store so the app
    /// always launches. Returns the Signal manager (if started) and the
    /// effective backend kind.
    fn create_backend() -> (Option<SignalManager>, BackendKind) {
        let want_signal = std::env::var("FLARE_BACKEND").as_deref() == Ok("signal");
        if want_signal {
            let data_dir = std::env::var("FLARE_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| default_data_dir());
            if let Err(error) = std::fs::create_dir_all(&data_dir) {
                log::error!("Failed to create data directory {data_dir:?}: {error}");
            }
            match SignalManager::start(&data_dir) {
                Ok(manager) => {
                    log::info!("Started the Signal backend (data dir: {data_dir:?})");
                    return (Some(manager), BackendKind::Signal);
                }
                Err(error) => {
                    log::error!(
                        "Failed to start the Signal backend: {error:#} — falling back to demo mode"
                    );
                }
            }
        }
        (None, BackendKind::Demo)
    }

    /// Whether setup has completed — drives the setup/chat UI routing.
    fn is_setup_complete(&self) -> bool {
        self.setup_state == SetupState::Finished
    }

    fn set_setup_state(&mut self, state: SetupState, cx: &mut Context<Self>) {
        self.setup_state = state;
        cx.notify();
    }

    fn toggle_dark_mode(&mut self, cx: &mut Context<Self>) {
        self.dark_mode = !self.dark_mode;
        let dark_mode = self.dark_mode;
        self.theme = cx.new(|_| {
            if dark_mode {
                FlareTheme::dark()
            } else {
                FlareTheme::light()
            }
        });
        // Notifying this entity re-renders every view that read it (all of
        // them read `app.theme` in their render method).
        cx.notify();
    }
}

/// Default data directory for the real backend: `~/.local/share/flare-gpui`.
fn default_data_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".local").join("share").join("flare-gpui"))
        .unwrap_or_else(|| std::env::temp_dir().join("flare-gpui"))
}

/// Main application window — mirrors the GTK `Window` layout:
/// left sidebar (channel list) + right content area (messages), with the
/// setup view shown instead until setup completes, and modal dialogs
/// rendered as overlays on top.
struct MainWindow {
    app: Entity<FlareApp>,
    message_view: Entity<MessageView>,
    setup_view: Entity<SetupView>,
    /// Sidebar channel list. It loads its channels from the manager passed
    /// to [`ChannelList::new`] and emits [`ChannelListEvent::Selected`],
    /// which `MainWindow` subscribes to (see [`MainWindow::new`]).
    channel_list: Entity<ChannelList>,
    channels: Vec<Channel>,
    selected_id: Option<ChannelId>,
    sidebar_visible: bool,
    about_visible: bool,
    preferences_dialog: Entity<PreferencesDialog>,
    new_channel_dialog: Entity<NewChannelDialog>,
    channel_info_dialog: Entity<ChannelInfoDialog>,
    linked_devices_dialog: Entity<LinkedDevicesDialog>,
    error_dialog: Entity<ErrorDialog>,
    /// Handle to this window, used to open dialogs from backend events
    /// (which only have an entity context, no `&mut Window`).
    window_handle: AnyWindowHandle,
    focus_handle: FocusHandle,
    /// Keeps entity subscriptions alive (dropping a `Subscription` cancels it).
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
    fn new(app: Entity<FlareApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        log::debug!("Using the {:?} backend", app.read(cx).backend_kind);

        let message_view = cx.new(|cx| MessageView::new(app.clone(), cx));
        let setup_view = cx.new(|cx| SetupView::new(app.clone(), cx));
        // The sidebar channel list. Like the other views it is written
        // against the concrete `Manager<MemoryStore>` API, so it gets the
        // demo manager — in real-backend mode the sidebar therefore still
        // shows demo channels until ChannelList itself is switched over
        // (it has a `set_manager` method for that).
        let channel_list = cx.new(|cx| {
            ChannelList::new(app.clone(), app.read(cx).manager.clone(), cx)
        });
        let preferences_dialog = cx.new(|cx| PreferencesDialog::new(app.clone(), cx));
        let new_channel_dialog = cx.new(|cx| NewChannelDialog::new(app.clone(), cx));
        let channel_info_dialog = cx.new(|cx| ChannelInfoDialog::new(app.clone(), cx));
        let linked_devices_dialog = cx.new(|cx| LinkedDevicesDialog::new(app.clone(), cx));
        let error_dialog = cx.new(|cx| ErrorDialog::new(app.clone(), cx));

        // Wire the sidebar selection to the message view: clicking a channel
        // in the list emits `ChannelListEvent::Selected`, which selects the
        // channel here (mirrors the GTK "channel-selected" signal).
        let channel_list_subscription = cx.subscribe(&channel_list, |this, _entity, event, cx| {
            let ChannelListEvent::Selected(channel_id) = event;
            this.apply_channel_selection(*channel_id, cx);
        });

        // Pick up the channel chosen in the New Channel dialog: the dialog
        // closes itself on selection and notifies, so observe it and take
        // the selected channel (mirrors the GTK "channel" signal).
        //
        // NOTE: the dialog currently lists hardcoded demo channels whose ids
        // do not exist in the backend store; once it loads real channels
        // from the backend, this wiring selects them end-to-end.
        let new_channel_subscription = cx.observe(&new_channel_dialog, |this, dialog, cx| {
            let selected = dialog.update(cx, |dialog, _cx| dialog.take_selected_channel());
            if let Some(channel_id) = selected {
                this.select_channel(channel_id, cx);
            }
        });

        let mut this = Self {
            app,
            message_view,
            setup_view,
            channel_list,
            channels: Vec::new(),
            selected_id: None,
            sidebar_visible: true,
            about_visible: false,
            preferences_dialog,
            new_channel_dialog,
            channel_info_dialog,
            linked_devices_dialog,
            error_dialog,
            window_handle: window.window_handle(),
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![channel_list_subscription, new_channel_subscription],
        };
        this.load_channels(cx);
        this.subscribe_backend_events(cx);
        this
    }

    /// Load the channel list from the active backend and select the first
    /// channel so the demo is usable right away. Called at startup and again
    /// when setup finishes (in real-backend mode the store is only ready
    /// after setup).
    fn load_channels(&mut self, cx: &mut Context<Self>) {
        let backend = self.app.read(cx).active_backend();
        cx.spawn(async move |this, cx| {
            let channels = backend.list_channels().await.unwrap_or_default();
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
    }

    /// Bridge the backend's std::sync::mpsc event bus into the GPUI event
    /// loop: a blocking thread forwards events into a futures channel,
    /// and a GPUI task applies them to the UI. The task exits (and takes
    /// the thread down with it) once this window is released.
    fn subscribe_backend_events(&mut self, cx: &mut Context<Self>) {
        let backend_rx = self.app.read(cx).active_backend().subscribe();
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
    }

    /// Select a channel programmatically (initial selection, New Channel
    /// dialog): apply the selection and update the sidebar's visual
    /// selection to match.
    fn select_channel(&mut self, channel_id: ChannelId, cx: &mut Context<Self>) {
        log::debug!("Selected channel {channel_id}");
        self.apply_channel_selection(channel_id, cx);

        // `ChannelList::select_channel` needs a `&mut Window`, which an
        // entity update doesn't have; defer to the end of the effect cycle
        // and go through the window handle (same pattern as the error
        // dialog). This emits `ChannelListEvent::Selected`, which runs
        // `apply_channel_selection` again — idempotent, and it does not call
        // back into the list, so there is no recursion.
        let list = self.channel_list.clone();
        let window_handle = self.window_handle;
        cx.defer(move |cx: &mut App| {
            let _ = window_handle.update(cx, |_, window, cx| {
                list.update(cx, |list, cx| list.select_channel(channel_id, window, cx));
            });
        });
    }

    /// Apply a channel selection to the window state, the message view and
    /// the backend (mark as read). Called for user clicks in the sidebar
    /// (via [`ChannelListEvent::Selected`]) and for programmatic selection.
    fn apply_channel_selection(&mut self, channel_id: ChannelId, cx: &mut Context<Self>) {
        self.selected_id = Some(channel_id);
        self.message_view
            .update(cx, |view, cx| view.set_channel(channel_id, cx));

        // Mark the channel as read; the backend broadcasts ChannelUpdated,
        // which refreshes the sidebar through the event bridge.
        let backend = self.app.read(cx).active_backend();
        cx.spawn(async move |_this, _cx| {
            if let Err(error) = backend.mark_read(channel_id).await {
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
                } else {
                    self.channels.push(channel);
                }
                cx.notify();
            }
            BackendEvent::SetupResult(state) => {
                let state = state.clone();
                log::debug!("Setup state changed: {state:?}");
                let finished = state == SetupState::Finished;
                // Routing: the render method shows the setup view until the
                // state is Finished, then the chat UI.
                self.app
                    .update(cx, |app, cx| app.set_setup_state(state, cx));
                if finished {
                    // Setup just completed — the backend store is ready now,
                    // so (re)load the channel list.
                    self.load_channels(cx);
                }
                cx.notify();
            }
            BackendEvent::ConnectionChanged(state) => {
                log::debug!("Connection state changed: {state:?}");
            }
            BackendEvent::ContactUpdated(_) => {}
            BackendEvent::Error(message) => {
                let message = message.clone();
                log::error!("Backend error: {message}");
                let app = self.app.clone();
                self.error_dialog = cx.new(|cx| {
                    ErrorDialog::for_error(app, "Backend Error", message, None, true, false, cx)
                });
                // `ErrorDialog::open` needs a `&mut Window`, which an entity
                // update doesn't have; defer to the end of the effect cycle
                // and go through the window handle (calling it directly
                // would re-borrow this view as the window's root view).
                let dialog = self.error_dialog.clone();
                let window_handle = self.window_handle;
                cx.defer(move |cx: &mut App| {
                    let _ = window_handle.update(cx, |_, window, cx| {
                        dialog.update(cx, |dialog, cx| dialog.open(window, cx));
                    });
                });
                cx.notify();
            }
        }
    }

    // --- Menu / keyboard action handlers (window level) ---

    fn show_about(&mut self, _: &About, _window: &mut Window, cx: &mut Context<Self>) {
        self.about_visible = true;
        cx.notify();
    }

    fn open_preferences(&mut self, _: &OpenPreferences, window: &mut Window, cx: &mut Context<Self>) {
        self.preferences_dialog
            .update(cx, |dialog, cx| dialog.open(window, cx));
    }

    fn open_linked_devices(
        &mut self,
        _: &OpenLinkedDevices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.linked_devices_dialog
            .update(cx, |dialog, cx| dialog.open(window, cx));
    }

    fn open_documentation(
        &mut self,
        _: &OpenDocumentation,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        open_url("https://github.com/rootedetc/flare");
    }

    fn report_issue(&mut self, _: &ReportIssue, _window: &mut Window, _cx: &mut Context<Self>) {
        open_url("https://github.com/rootedetc/flare/issues");
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        cx.notify();
    }

    fn toggle_dark_mode(
        &mut self,
        _: &ToggleDarkMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app.update(cx, |app, cx| app.toggle_dark_mode(cx));
    }

    fn open_new_channel(&mut self, _: &NewChannel, window: &mut Window, cx: &mut Context<Self>) {
        self.new_channel_dialog
            .update(cx, |dialog, cx| dialog.open(window, cx));
    }

    fn open_channel_info(&mut self, _: &ChannelInfo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self
            .selected_id
            .and_then(|id| self.channels.iter().find(|c| c.id == id).cloned())
        else {
            log::debug!("Channel Info requested but no channel is selected");
            return;
        };
        self.channel_info_dialog.update(cx, |dialog, cx| {
            dialog.set_channel(channel, cx);
            dialog.open(window, cx);
        });
    }

    fn mark_all_read(&mut self, _: &MarkAllRead, _window: &mut Window, cx: &mut Context<Self>) {
        let backend = self.app.read(cx).active_backend();
        cx.spawn(async move |_this, _cx| {
            match backend.list_channels().await {
                Ok(channels) => {
                    for channel in channels {
                        if let Err(error) = backend.mark_read(channel.id).await {
                            log::error!(
                                "Failed to mark channel {} as read: {error}",
                                channel.id
                            );
                        }
                    }
                }
                Err(error) => log::error!("Failed to list channels: {error}"),
            }
        })
        .detach();
    }

    fn minimize_window(&mut self, _: &MinimizeWindow, window: &mut Window, _cx: &mut Context<Self>) {
        window.minimize_window();
    }

    fn zoom_window(&mut self, _: &ZoomWindow, window: &mut Window, _cx: &mut Context<Self>) {
        window.zoom_window();
    }

    fn close_window(&mut self, _: &CloseWindow, window: &mut Window, _cx: &mut Context<Self>) {
        window.remove_window();
    }

    fn focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        // TODO: once the channel list grows a search field, focus it here.
        // For now move focus to the window root so the shortcut is consumed.
        window.focus(&self.focus_handle, cx);
        log::debug!("Focus search requested (channel list search not implemented yet)");
    }

    /// Escape: close any open dialog (and the about overlay).
    fn close_dialogs(&mut self, _: &CloseDialog, window: &mut Window, cx: &mut Context<Self>) {
        self.preferences_dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
        self.new_channel_dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
        self.channel_info_dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
        self.linked_devices_dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
        self.error_dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
        self.about_visible = false;
        cx.notify();
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let setup_complete = self.app.read(cx).is_setup_complete();
        let sidebar_visible = self.sidebar_visible;
        let about_visible = self.about_visible;

        let preferences_visible = self.preferences_dialog.read(cx).is_visible();
        let new_channel_visible = self.new_channel_dialog.read(cx).is_visible();
        let channel_info_visible = self.channel_info_dialog.read(cx).is_visible();
        let linked_devices_visible = self.linked_devices_dialog.read(cx).is_visible();
        let error_visible = self.error_dialog.read(cx).is_visible();

        // The sidebar is the `ChannelList` entity created in `new`: it loads
        // its channels from the backend, reloads on `ChannelUpdated`, and
        // emits `ChannelListEvent::Selected`, which `new` wires to the
        // message view. It is rendered below, gated on `sidebar_visible`.

        // About overlay (inline; there is no dedicated About dialog view).
        let about_overlay = div()
            .id("about-overlay")
            .absolute()
            .size_full()
            .bg(gpui::hsla(0., 0., 0., 0.5))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.about_visible = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("about-panel")
                    .w(px(360.0))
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
                        div()
                            .text_2xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Flare"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(SharedString::from(format!(
                                "Version {}",
                                env!("CARGO_PKG_VERSION")
                            ))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("A Signal messenger for macOS — GPUI port"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("https://github.com/rootedetc/flare"),
                    ),
            );

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(".SystemUIFont")
            // Window-level action handlers for the menu bar and keyboard
            // shortcuts. (Quit is handled globally in `main`.)
            .on_action(cx.listener(Self::show_about))
            .on_action(cx.listener(Self::open_preferences))
            .on_action(cx.listener(Self::open_linked_devices))
            .on_action(cx.listener(Self::open_documentation))
            .on_action(cx.listener(Self::report_issue))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_dark_mode))
            .on_action(cx.listener(Self::open_new_channel))
            .on_action(cx.listener(Self::open_channel_info))
            .on_action(cx.listener(Self::mark_all_read))
            .on_action(cx.listener(Self::minimize_window))
            .on_action(cx.listener(Self::zoom_window))
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::focus_search))
            .on_action(cx.listener(Self::close_dialogs))
            // Main content: setup view until setup completes, then the
            // chat UI (sidebar + message view).
            .children(if setup_complete {
                Some(
                    div()
                        .size_full()
                        .flex()
                        .flex_row()
                        .when(sidebar_visible, |el| {
                            el.child(
                                div()
                                    .w(px(280.0))
                                    .h_full()
                                    .child(self.channel_list.clone()),
                            )
                        })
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
            // Modal dialog overlays on top of the main content. The dialogs
            // render nothing while closed, so they are only added to the
            // element tree while visible.
            .when(preferences_visible, |el| {
                el.child(self.preferences_dialog.clone())
            })
            .when(new_channel_visible, |el| {
                el.child(self.new_channel_dialog.clone())
            })
            .when(channel_info_visible, |el| {
                el.child(self.channel_info_dialog.clone())
            })
            .when(linked_devices_visible, |el| {
                el.child(self.linked_devices_dialog.clone())
            })
            .when(error_visible, |el| el.child(self.error_dialog.clone()))
            .when(about_visible, |el| el.child(about_overlay))
    }
}

/// Open a URL in the default browser (via the macOS `open` command).
fn open_url(url: &str) {
    log::info!("Opening URL: {url}");
    if let Err(error) = std::process::Command::new("open").arg(url).spawn() {
        log::error!("Failed to open URL {url}: {error}");
    }
}

/// App-level action handlers. These run at the end of the bubble phase,
/// after the focused view hierarchy had its chance — view-level handlers
/// (e.g. in `MainWindow` or `TextInput`) always take precedence.
fn register_global_actions(cx: &mut App) {
    // Quit works globally so Cmd+Q also fires when no window is focused.
    cx.on_action(|_: &Quit, cx: &mut App| cx.quit());

    // Edit actions fall back to a global no-op so the Edit menu items
    // validate as available. They call `propagate()` so the keystroke still
    // falls through to `on_key_down` handlers — TextInput implements
    // Cmd+C/X/V/A itself in `on_key_down`. Once TextInput grows view-level
    // `on_action` handlers for these actions, those take precedence over
    // this fallback and the menu items will drive real editing.
    cx.on_action(|_: &Undo, cx: &mut App| {
        log::debug!("Undo action (no handler yet)");
        cx.propagate();
    });
    cx.on_action(|_: &Redo, cx: &mut App| {
        log::debug!("Redo action (no handler yet)");
        cx.propagate();
    });
    cx.on_action(|_: &Cut, cx: &mut App| {
        log::debug!("Cut action (handled by the focused input, if any)");
        cx.propagate();
    });
    cx.on_action(|_: &Copy, cx: &mut App| {
        log::debug!("Copy action (handled by the focused input, if any)");
        cx.propagate();
    });
    cx.on_action(|_: &Paste, cx: &mut App| {
        log::debug!("Paste action (handled by the focused input, if any)");
        cx.propagate();
    });
    cx.on_action(|_: &SelectAll, cx: &mut App| {
        log::debug!("Select All action (handled by the focused input, if any)");
        cx.propagate();
    });
}

/// Keyboard shortcuts. The same bindings provide the key equivalents shown
/// in the menu bar, so this must run before [`set_app_menus`].
fn bind_key_bindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-,", OpenPreferences, None),
        KeyBinding::new("cmd-n", NewChannel, None),
        KeyBinding::new("cmd-i", ChannelInfo, None),
        KeyBinding::new("cmd-f", FocusSearch, None),
        KeyBinding::new("escape", CloseDialog, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        // Edit shortcuts. The global handlers for these actions call
        // `propagate()`, so TextInput's own `on_key_down` editing (which
        // handles Cmd+C/X/V/A) still runs.
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("cmd-shift-z", Redo, None),
        KeyBinding::new("cmd-x", Cut, None),
        KeyBinding::new("cmd-c", Copy, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-a", SelectAll, None),
    ]);
}

/// The macOS menu bar. Menu items dispatch their action through the focused
/// view hierarchy first, then to the global handlers registered in
/// [`register_global_actions`]; an item is only enabled when some handler
/// exists for its action.
fn set_app_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new("Flare").items([
            MenuItem::action("About Flare", About),
            MenuItem::separator(),
            MenuItem::action("Preferences…", OpenPreferences),
            MenuItem::action("Linked Devices…", OpenLinkedDevices),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit Flare", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([
            MenuItem::action("Toggle Sidebar", ToggleSidebar),
            MenuItem::action("Toggle Dark Mode", ToggleDarkMode),
        ]),
        Menu::new("Channel").items([
            MenuItem::action("New Channel…", NewChannel),
            MenuItem::action("Channel Info…", ChannelInfo),
            MenuItem::separator(),
            MenuItem::action("Mark All Read", MarkAllRead),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", MinimizeWindow),
            MenuItem::action("Zoom", ZoomWindow),
            MenuItem::separator(),
            MenuItem::action("Close", CloseWindow),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Documentation", OpenDocumentation),
            MenuItem::action("Report Issue", ReportIssue),
        ]),
    ]);
}

fn main() {
    env_logger::init();

    application().run(|cx: &mut App| {
        let app = FlareApp::new(cx);

        register_global_actions(cx);
        // Key bindings must be registered before the menus so the menu
        // items pick up their key equivalents.
        bind_key_bindings(cx);
        set_app_menus(cx);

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
