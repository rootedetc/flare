use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, Window};

use crate::FlareApp;

use super::backdrop_color;

/// Which preference a switch row controls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrefKey {
    DownloadImages,
    DownloadVideos,
    DownloadFiles,
    DownloadVoiceMessages,
    Notifications,
    NotifyReactions,
    RunInBackground,
    MessagesSelectable,
    SendOnEnter,
}

/// Preference sections with their rows, mirroring the GTK preferences window.
const SECTIONS: &[(&str, &[(&str, PrefKey)])] = &[
    (
        "Media Auto-Download",
        &[
            ("Images", PrefKey::DownloadImages),
            ("Videos", PrefKey::DownloadVideos),
            ("Files", PrefKey::DownloadFiles),
            ("Voice Messages", PrefKey::DownloadVoiceMessages),
        ],
    ),
    (
        "Notifications",
        &[
            ("Notify for New Messages", PrefKey::Notifications),
            ("Notify for Reactions", PrefKey::NotifyReactions),
            ("Run in Background", PrefKey::RunInBackground),
        ],
    ),
    (
        "Chats",
        &[
            ("Selectable Messages", PrefKey::MessagesSelectable),
            ("Send on Enter", PrefKey::SendOnEnter),
        ],
    ),
];

/// Preferences dialog — mirrors `src/gui/preferences_window.rs` from the GTK
/// version. Shows grouped switch rows; the settings are kept in memory for now
/// and will be persisted with the backend integration.
pub struct PreferencesDialog {
    app: Entity<FlareApp>,
    download_images: bool,
    download_videos: bool,
    download_files: bool,
    download_voice_messages: bool,
    notifications: bool,
    notify_reactions: bool,
    run_in_background: bool,
    messages_selectable: bool,
    send_on_enter: bool,
    visible: bool,
    focus_handle: FocusHandle,
}

impl PreferencesDialog {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            download_images: true,
            download_videos: false,
            download_files: false,
            download_voice_messages: true,
            notifications: true,
            notify_reactions: false,
            run_in_background: false,
            messages_selectable: false,
            send_on_enter: true,
            visible: false,
            focus_handle: cx.focus_handle(),
        }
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

    fn get(&self, key: PrefKey) -> bool {
        match key {
            PrefKey::DownloadImages => self.download_images,
            PrefKey::DownloadVideos => self.download_videos,
            PrefKey::DownloadFiles => self.download_files,
            PrefKey::DownloadVoiceMessages => self.download_voice_messages,
            PrefKey::Notifications => self.notifications,
            PrefKey::NotifyReactions => self.notify_reactions,
            PrefKey::RunInBackground => self.run_in_background,
            PrefKey::MessagesSelectable => self.messages_selectable,
            PrefKey::SendOnEnter => self.send_on_enter,
        }
    }

    fn toggle(&mut self, key: PrefKey, _window: &mut Window, cx: &mut Context<Self>) {
        match key {
            PrefKey::DownloadImages => self.download_images = !self.download_images,
            PrefKey::DownloadVideos => self.download_videos = !self.download_videos,
            PrefKey::DownloadFiles => self.download_files = !self.download_files,
            PrefKey::DownloadVoiceMessages => {
                self.download_voice_messages = !self.download_voice_messages
            }
            PrefKey::Notifications => self.notifications = !self.notifications,
            PrefKey::NotifyReactions => self.notify_reactions = !self.notify_reactions,
            PrefKey::RunInBackground => self.run_in_background = !self.run_in_background,
            PrefKey::MessagesSelectable => self.messages_selectable = !self.messages_selectable,
            PrefKey::SendOnEnter => self.send_on_enter = !self.send_on_enter,
        }
        cx.notify();
    }

    /// A labeled row with a switch on the trailing edge, like `adw::SwitchRow`.
    fn switch_row(
        &self,
        key: PrefKey,
        label: &'static str,
        is_last: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let value = self.get(key);

        div()
            .id(("pref-row", key as usize))
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .cursor_pointer()
            .hover(|s| s.bg(theme.sidebar_hover))
            .when(!is_last, |el| {
                el.border_b_1().border_color(theme.border)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.toggle(key, window, cx);
            }))
            .child(div().text_sm().child(label))
            .child(
                // Switch pill with a knob that slides to the active side.
                div()
                    .w(px(48.0))
                    .h(px(28.0))
                    .px(px(4.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .when(value, |el| el.justify_end().bg(theme.accent))
                    .when(!value, |el| {
                        el.justify_start().bg(theme.input_background)
                    })
                    .child(
                        div()
                            .size(px(20.0))
                            .rounded_full()
                            .bg(gpui::white())
                            .shadow_sm(),
                    ),
            )
    }

    fn close_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .id("preferences-close")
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

impl Render for PreferencesDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let visible = self.visible;

        div()
            .id("preferences-dialog")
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
                            .id("preferences-panel")
                            .w(px(480.0))
                            .h(px(560.0))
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
                                            .child("Preferences"),
                                    )
                                    .child(self.close_button(cx)),
                            )
                            .child(
                                // Scrollable list of preference sections.
                                div()
                                    .id("preferences-scroll")
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .p_4()
                                    .flex()
                                    .flex_col()
                                    .gap_4()
                                    .children(SECTIONS.iter().map(|(title, rows)| {
                                        let row_count = rows.len();
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme.muted_foreground)
                                                    .child(*title),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .rounded_lg()
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .overflow_hidden()
                                                    .children(rows.iter().enumerate().map(
                                                        |(idx, (label, key))| {
                                                            self.switch_row(
                                                                *key,
                                                                label,
                                                                idx == row_count - 1,
                                                                cx,
                                                            )
                                                        },
                                                    )),
                                            )
                                    })),
                            ),
                    )
            })
    }
}
