use gpui::{
    div, prelude::*, px, Context, Entity, EventEmitter, FocusHandle, Render, SharedString, Task,
    Window,
};

use crate::backend::{BackendEvent, Manager, MemoryStore};
use crate::models::{Channel, ChannelId};
use crate::FlareApp;

/// Events emitted by [`ChannelList`] — mirrors the signals of the GTK
/// `ChannelList` ("channel-selected").
///
/// Subscribe with `cx.subscribe(&channel_list, |this, _, event, cx| { ... })`.
#[derive(Clone, Debug)]
pub enum ChannelListEvent {
    /// A channel was selected, either by clicking it or programmatically
    /// via [`ChannelList::select_channel`].
    Selected(ChannelId),
}

/// Sidebar channel list — mirrors `src/gui/channel_list.rs` from the GTK version.
///
/// Channels are loaded asynchronously from the backend [`Manager`] and
/// reloaded automatically whenever the backend broadcasts
/// [`BackendEvent::ChannelUpdated`] (e.g. new last message, unread count
/// reset). Clicking a channel updates the visual selection and emits
/// [`ChannelListEvent::Selected`], so a parent view can wire the selection
/// to e.g. a `MessageView`.
pub struct ChannelList {
    app: Entity<FlareApp>,
    manager: Manager<MemoryStore>,
    channels: Vec<Channel>,
    selected_id: Option<ChannelId>,
    focus_handle: FocusHandle,
    /// Handle of the backend-event bridge task. Held (not detached) so that
    /// dropping it — via [`ChannelList::set_manager`] or when this entity is
    /// released — cancels the bridge.
    backend_task: Option<Task<()>>,
}

impl EventEmitter<ChannelListEvent> for ChannelList {}

impl ChannelList {
    pub fn new(
        app: Entity<FlareApp>,
        manager: Manager<MemoryStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            app,
            manager,
            channels: Vec::new(),
            selected_id: None,
            focus_handle: cx.focus_handle(),
            backend_task: None,
        };
        this.refresh(cx);
        this.start_backend_bridge(cx);
        this
    }

    /// Replace the backend manager, re-subscribe to its event bus and
    /// reload the channel list.
    pub fn set_manager(&mut self, manager: Manager<MemoryStore>, cx: &mut Context<Self>) {
        self.manager = manager;
        // Dropping the old task handle cancels the previous bridge.
        self.backend_task = None;
        self.start_backend_bridge(cx);
        self.refresh(cx);
    }

    /// Reload the channel list from the backend.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let manager = self.manager.clone();
        cx.spawn(async move |this, cx| {
            match manager.list_channels().await {
                Ok(channels) => {
                    log::debug!("Loaded {} channels from the backend", channels.len());
                    let _ = this.update(cx, |this, cx| {
                        this.channels = channels;
                        cx.notify();
                    });
                }
                Err(error) => {
                    log::error!("Failed to load channels: {error}");
                }
            }
        })
        .detach();
    }

    /// The currently loaded channels.
    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    /// The currently selected channel, if any.
    pub fn selected_id(&self) -> Option<ChannelId> {
        self.selected_id
    }

    /// Select a channel: updates the visual selection and emits
    /// [`ChannelListEvent::Selected`].
    pub fn select_channel(&mut self, id: ChannelId, _window: &mut Window, cx: &mut Context<Self>) {
        self.selected_id = Some(id);
        cx.emit(ChannelListEvent::Selected(id));
        cx.notify();
    }

    /// Bridge the backend's `std::sync::mpsc` event bus into the GPUI event
    /// loop (same pattern as `MainWindow`): a blocking thread forwards events
    /// into a futures channel, and a GPUI task applies them to the UI.
    /// Channel updates trigger a reload so the list (last message, unread
    /// badge, ordering) stays in sync with the backend.
    fn start_backend_bridge(&mut self, cx: &mut Context<Self>) {
        let backend_rx = self.manager.subscribe();
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<BackendEvent>();
        std::thread::spawn(move || {
            while let Ok(event) = backend_rx.recv() {
                if tx.unbounded_send(event).is_err() {
                    break;
                }
            }
        });
        self.backend_task = Some(cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(event) = rx.next().await {
                let alive = this
                    .update(cx, |this, cx| {
                        if matches!(event, BackendEvent::ChannelUpdated(_)) {
                            this.refresh(cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));
    }
}

impl Render for ChannelList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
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
                    .children(self.channels.iter().enumerate().map(|(idx, channel)| {
                        let is_selected = self.selected_id == Some(channel.id);
                        let bg = if is_selected {
                            theme.sidebar_selected
                        } else {
                            theme.sidebar_background
                        };
                        let channel_id = channel.id;
                        let name = SharedString::from(channel.name.clone());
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
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_channel(channel_id, window, cx);
                            }))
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
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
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
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .truncate()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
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
                                        .child(SharedString::from(unread.to_string())),
                                )
                            })
                    })),
            )
    }
}
