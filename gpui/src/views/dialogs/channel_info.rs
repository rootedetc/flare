use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use crate::models::Channel;
use crate::FlareApp;

use super::backdrop_color;

/// Channel info dialog — mirrors `src/gui/channel_info_dialog.rs` from the GTK
/// version. Shows the channel avatar and name, plus rows for the phone number,
/// disappearing messages timer and description, and a destructive
/// "Reset Session" action.
pub struct ChannelInfoDialog {
    app: Entity<FlareApp>,
    channel: Channel,
    phone_number: Option<String>,
    description: Option<String>,
    /// Disappearing messages timer in seconds; 0 means off.
    disappearing_timer: u32,
    description_expanded: bool,
    visible: bool,
    focus_handle: FocusHandle,
}

impl ChannelInfoDialog {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            channel: demo_channel(),
            phone_number: Some("+1 555 0100".to_string()),
            description: Some(
                "Signal contact synced from your address book. Messages are end-to-end encrypted."
                    .to_string(),
            ),
            disappearing_timer: 60 * 60 * 24 * 7,
            description_expanded: false,
            visible: false,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Show the dialog for a different channel.
    pub fn set_channel(&mut self, channel: Channel, cx: &mut Context<Self>) {
        self.channel = channel;
        self.description_expanded = false;
        cx.notify();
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

    fn toggle_description(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.description_expanded = !self.description_expanded;
        cx.notify();
    }

    fn reset_session(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // TODO: send the session reset via the backend, like the GTK version.
        log::info!("Resetting session of channel {}", self.channel.name);
        self.visible = false;
        cx.notify();
    }

    /// A labeled info row, like `adw::ActionRow`.
    fn info_row(
        &self,
        id: &'static str,
        label: &'static str,
        value: SharedString,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .child(div().text_sm().child(label))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(value),
            )
    }

    fn close_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .id("channel-info-close")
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

impl Render for ChannelInfoDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let visible = self.visible;

        let name = SharedString::from(self.channel.name.clone());
        let initial = SharedString::from(
            self.channel
                .name
                .chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_default(),
        );
        let subtitle = SharedString::from(if self.channel.is_group {
            "Group channel".to_string()
        } else {
            self.phone_number
                .clone()
                .unwrap_or_else(|| "Signal contact".to_string())
        });
        let phone = self.phone_number.clone().map(SharedString::from);
        let disappearing =
            SharedString::from(format_disappearing_messages_timer(self.disappearing_timer));
        let description = self.description.clone();
        let description_expanded = self.description_expanded;

        div()
            .id("channel-info-dialog")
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
                            .id("channel-info-panel")
                            .w(px(400.0))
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
                                            .child("Channel Info"),
                                    )
                                    .child(self.close_button(cx)),
                            )
                            .child(
                                // Avatar and name
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_2()
                                    .px_4()
                                    .py_4()
                                    .child(
                                        div()
                                            .size(px(80.0))
                                            .rounded_full()
                                            .bg(theme.accent)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_2xl()
                                            .text_color(gpui::white())
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child(initial),
                                    )
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child(subtitle),
                                    ),
                            )
                            .child(
                                // Info rows
                                div()
                                    .mx_4()
                                    .mb_4()
                                    .flex()
                                    .flex_col()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(theme.border)
                                    .overflow_hidden()
                                    .children(phone.map(|phone| {
                                        self.info_row(
                                            "channel-info-phone",
                                            "Phone",
                                            phone,
                                            cx,
                                        )
                                    }))
                                    .child(self.info_row(
                                        "channel-info-disappearing",
                                        "Disappearing Messages",
                                        disappearing,
                                        cx,
                                    ))
                                    .children(description.map(|description| {
                                        let single_line = SharedString::from(
                                            description
                                                .lines()
                                                .next()
                                                .unwrap_or_default()
                                                .to_string(),
                                        );
                                        let full = SharedString::from(description);
                                        let row_text = if description_expanded {
                                            full.clone()
                                        } else {
                                            single_line
                                        };
                                        let expanded_text = full.clone();

                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                // Expander row, like `adw::ExpanderRow`.
                                                div()
                                                    .id("channel-info-description")
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_3()
                                                    .px_4()
                                                    .py_3()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(theme.sidebar_hover))
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.toggle_description(window, cx);
                                                        },
                                                    ))
                                                    .child(
                                                        div().text_sm().child("Description"),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                div()
                                                                    .text_sm()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .truncate()
                                                                    .max_w(px(200.0))
                                                                    .child(row_text),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_sm()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .child(if description_expanded {
                                                                        "⌄"
                                                                    } else {
                                                                        "›"
                                                                    }),
                                                            ),
                                                    ),
                                            )
                                            .when(description_expanded, |el| {
                                                el.child(
                                                    div()
                                                        .px_4()
                                                        .pb_3()
                                                        .text_sm()
                                                        .text_color(theme.muted_foreground)
                                                        .child(expanded_text),
                                                )
                                            })
                                    })),
                            )
                            .child(
                                // Destructive action
                                div()
                                    .id("channel-info-reset")
                                    .mx_4()
                                    .mb_4()
                                    .py_2()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(theme.destructive)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.destructive)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.destructive).text_color(gpui::white()))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reset_session(window, cx);
                                    }))
                                    .child("Reset Session"),
                            ),
                    )
            })
    }
}

/// Format a disappearing messages timer (in seconds) like the GTK version.
/// A value of 0 means the timer is off.
fn format_disappearing_messages_timer(time: u32) -> String {
    if time == 0 {
        return "Never".to_string();
    }

    let mut parts = Vec::new();
    let mut rest = time;

    let weeks = rest / (60 * 60 * 24 * 7);
    if weeks > 0 {
        parts.push(format!("{} {}", weeks, if weeks == 1 { "week" } else { "weeks" }));
        rest %= 60 * 60 * 24 * 7;
    }
    let days = rest / (60 * 60 * 24);
    if days > 0 {
        parts.push(format!("{} {}", days, if days == 1 { "day" } else { "days" }));
        rest %= 60 * 60 * 24;
    }
    let hours = rest / (60 * 60);
    if hours > 0 {
        parts.push(format!("{} {}", hours, if hours == 1 { "hour" } else { "hours" }));
        rest %= 60 * 60;
    }
    let minutes = rest / 60;
    if minutes > 0 {
        parts.push(format!(
            "{} {}",
            minutes,
            if minutes == 1 { "minute" } else { "minutes" }
        ));
        rest %= 60;
    }
    if rest > 0 {
        parts.push(format!(
            "{} {}",
            rest,
            if rest == 1 { "second" } else { "seconds" }
        ));
    }

    parts.join(" ")
}

/// Demo data — replace with real backend data.
fn demo_channel() -> Channel {
    use uuid::Uuid;

    Channel {
        id: Uuid::new_v4(),
        name: "Alice Smith".to_string(),
        avatar_url: None,
        is_group: false,
        participants: vec![],
        last_message: None,
        last_activity: None,
        unread_count: 0,
        is_muted: false,
        is_archived: false,
    }
}
