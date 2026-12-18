use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use crate::models::{Channel, ChannelId};
use crate::FlareApp;

use super::backdrop_color;

/// "New Channel" dialog — mirrors `src/gui/new_channel_dialog.rs` from the GTK
/// version. Presents a searchable, alphabetically sectioned list of channels to
/// start a conversation with. Selecting a row stores the chosen channel (like
/// the GTK "channel" signal) and closes the dialog.
pub struct NewChannelDialog {
    app: Entity<FlareApp>,
    channels: Vec<Channel>,
    search_query: String,
    selected_channel: Option<ChannelId>,
    visible: bool,
    focus_handle: FocusHandle,
}

impl NewChannelDialog {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            channels: demo_channels(),
            search_query: String::new(),
            selected_channel: None,
            visible: false,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Show the dialog, resetting the search like the GTK version does.
    pub fn open(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.search_query.clear();
        cx.notify();
    }

    pub fn close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        cx.notify();
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Take the channel the user picked, if any. Mirrors the GTK "channel" signal.
    pub fn take_selected_channel(&mut self) -> Option<ChannelId> {
        self.selected_channel.take()
    }

    fn select_channel(&mut self, id: ChannelId, _window: &mut Window, cx: &mut Context<Self>) {
        self.selected_channel = Some(id);
        self.visible = false;
        cx.notify();
    }

    /// Channels matching the search query, sorted by name and grouped by first
    /// letter. Returns (section header, channel) pairs; the header is `Some`
    /// for the first channel of each letter group.
    fn filtered_rows(&self) -> Vec<(Option<String>, &Channel)> {
        let query = self.search_query.to_lowercase();
        let mut channels: Vec<&Channel> = self
            .channels
            .iter()
            .filter(|c| query.is_empty() || c.name.to_lowercase().contains(&query))
            .collect();
        channels.sort_by_key(|c| c.name.to_lowercase());

        let mut rows = Vec::with_capacity(channels.len());
        let mut current_letter = String::new();
        for channel in channels {
            let letter: String = channel
                .name
                .chars()
                .next()
                .unwrap_or('#')
                .to_uppercase()
                .collect();
            let header = if letter != current_letter {
                current_letter = letter.clone();
                Some(letter)
            } else {
                None
            };
            rows.push((header, channel));
        }
        rows
    }

    fn close_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .id("new-channel-close")
            .size(px(28.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.muted_foreground)
            .cursor_pointer()
            .hover(|s| s.bg(theme.sidebar_hover).text_color(theme.foreground))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close(window, cx);
            }))
            .child("✕")
    }
}

impl Render for NewChannelDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let visible = self.visible;
        let rows = self.filtered_rows();
        let search_text = if self.search_query.is_empty() {
            SharedString::from("Search contacts…")
        } else {
            SharedString::from(self.search_query.clone())
        };
        let search_is_placeholder = self.search_query.is_empty();

        div()
            .id("new-channel-dialog")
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
                        // Content panel — clicks inside must not reach the backdrop.
                        div()
                            .id("new-channel-panel")
                            .w(px(400.0))
                            .h(px(540.0))
                            .flex()
                            .flex_col()
                            .bg(theme.background)
                            .text_color(theme.foreground)
                            .border_1()
                            .border_color(theme.border)
                            .rounded_lg()
                            .shadow_lg()
                            .overflow_hidden()
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.stop_propagation();
                            }))
                            .child(
                                // Header
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child("New Channel"),
                                    )
                                    .child(self.close_button(cx)),
                            )
                            .child(
                                // Search field (mock input — real text entry lands
                                // with the backend integration).
                                div()
                                    .mx_4()
                                    .my_3()
                                    .h(px(36.0))
                                    .px_3()
                                    .rounded_lg()
                                    .bg(theme.input_background)
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child("🔍"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .when(search_is_placeholder, |el| {
                                                el.text_color(theme.muted_foreground)
                                            })
                                            .child(search_text),
                                    ),
                            )
                            .child(
                                // Channel list, sectioned by first letter.
                                div()
                                    .id("new-channel-scroll")
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .children(rows.iter().enumerate().map(|(idx, (header, channel))| {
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
                                        let subtitle = SharedString::from(if channel.is_group {
                                            "Group channel".to_string()
                                        } else {
                                            "Direct message".to_string()
                                        });

                                        div()
                                            .flex()
                                            .flex_col()
                                            .children(header.as_ref().map(|letter| {
                                                div()
                                                    .px_4()
                                                    .pt_2()
                                                    .pb_1()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme.muted_foreground)
                                                    .child(SharedString::from(letter.clone()))
                                            }))
                                            .child(
                                                div()
                                                    .id(("new-channel-row", idx))
                                                    .flex()
                                                    .items_center()
                                                    .gap_3()
                                                    .px_4()
                                                    .py_2()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(theme.sidebar_hover))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.select_channel(channel_id, window, cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .size(px(36.0))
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
                                                                    .child(subtitle),
                                                            ),
                                                    ),
                                            )
                                    }))
                                    .when(rows.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex_1()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .p_4()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child("No contacts found"),
                                        )
                                    }),
                            ),
                    )
            })
    }
}

/// Demo data — replace with real backend data.
fn demo_channels() -> Vec<Channel> {
    use uuid::Uuid;

    let names = [
        ("Alice Smith", false),
        ("Bob Taylor", false),
        ("Carol Danvers", false),
        ("David Kim", false),
        ("Emma Wilson", false),
        ("Frank Miller", false),
        ("Grace Hopper", false),
        ("Team Standup", true),
        ("Weekend Hikers", true),
    ];

    names
        .iter()
        .map(|(name, is_group)| Channel {
            id: Uuid::new_v4(),
            name: name.to_string(),
            avatar_url: None,
            is_group: *is_group,
            participants: vec![],
            last_message: None,
            last_activity: None,
            unread_count: 0,
            is_muted: false,
            is_archived: false,
        })
        .collect()
}
