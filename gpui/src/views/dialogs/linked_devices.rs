use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};
use uuid::Uuid;

use crate::models::DeviceInfo;
use crate::FlareApp;

use super::backdrop_color;

/// Linked devices dialog — mirrors `src/gui/linked_devices_window.rs` from the
/// GTK version. Lists the devices linked to the account (when this device is
/// primary), allows unlinking them (with a confirmation step) and linking new
/// devices via a URL.
pub struct LinkedDevicesDialog {
    app: Entity<FlareApp>,
    devices: Vec<DeviceInfo>,
    /// Device awaiting unlink confirmation, like the GTK `adw::AlertDialog`.
    pending_unlink: Option<Uuid>,
    show_add_panel: bool,
    /// Content of the (mock) device URL entry.
    link_url: String,
    visible: bool,
    focus_handle: FocusHandle,
}

impl LinkedDevicesDialog {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            devices: demo_devices(),
            pending_unlink: None,
            show_add_panel: false,
            link_url: String::new(),
            visible: false,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn open(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.pending_unlink = None;
        self.show_add_panel = false;
        cx.notify();
    }

    pub fn close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        cx.notify();
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    fn request_unlink(&mut self, id: Uuid, _window: &mut Window, cx: &mut Context<Self>) {
        self.pending_unlink = Some(id);
        cx.notify();
    }

    fn cancel_unlink(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.pending_unlink = None;
        cx.notify();
    }

    fn confirm_unlink(&mut self, id: Uuid, _window: &mut Window, cx: &mut Context<Self>) {
        // TODO: call `manager.unlink_secondary(...)` with the backend.
        log::info!("Unlinking device {}", id);
        self.devices.retain(|d| d.id != id);
        self.pending_unlink = None;
        cx.notify();
    }

    fn toggle_add_panel(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.show_add_panel = !self.show_add_panel;
        self.link_url.clear();
        cx.notify();
    }

    fn add_device(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // TODO: parse the URL and call `manager.link_secondary(url)`.
        log::info!("Linking new device with URL {}", self.link_url);
        self.devices.push(DeviceInfo {
            id: Uuid::new_v4(),
            name: "New Device".to_string(),
            last_seen: Some(chrono::Utc::now()),
            is_primary: false,
        });
        self.show_add_panel = false;
        self.link_url.clear();
        cx.notify();
    }

    fn close_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .id("linked-devices-close")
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

impl Render for LinkedDevicesDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let visible = self.visible;
        let pending_unlink = self.pending_unlink;
        let show_add_panel = self.show_add_panel;
        let link_url = self.link_url.clone();

        div()
            .id("linked-devices-dialog")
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
                            .id("linked-devices-panel")
                            .w(px(440.0))
                            .h(px(500.0))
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
                                            .child("Linked Devices"),
                                    )
                                    .child(self.close_button(cx)),
                            )
                            .child(
                                // Device list
                                div()
                                    .id("linked-devices-scroll")
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .p_4()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .children(self.devices.iter().enumerate().map(|(idx, device)| {
                                        let device_id = device.id;
                                        let is_primary = device.is_primary;
                                        let confirming = pending_unlink == Some(device_id);
                                        let name = SharedString::from(device.name.clone());
                                        let subtitle = SharedString::from(if is_primary {
                                            "Primary device".to_string()
                                        } else {
                                            device
                                                .last_seen
                                                .map(|seen| {
                                                    format!(
                                                        "Last seen {}",
                                                        seen.format("%b %d, %Y %H:%M")
                                                    )
                                                })
                                                .unwrap_or_else(|| "Last seen unknown".to_string())
                                        });

                                        div()
                                            .id(("linked-device-row", idx))
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .px_3()
                                            .py_2()
                                            .rounded_lg()
                                            .border_1()
                                            .border_color(theme.border)
                                            .child(
                                                div()
                                                    .size(px(36.0))
                                                    .rounded_full()
                                                    .bg(if is_primary {
                                                        theme.accent
                                                    } else {
                                                        theme.input_background
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child("🖥"),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .flex()
                                                    .flex_col()
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .truncate()
                                                            .child(name),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .truncate()
                                                            .child(subtitle),
                                                    ),
                                            )
                                            .when(confirming, |el| {
                                                el.child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .id(("linked-device-confirm", idx))
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_lg()
                                                                .bg(theme.destructive)
                                                                .text_xs()
                                                                .text_color(gpui::white())
                                                                .cursor_pointer()
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.confirm_unlink(
                                                                            device_id, window, cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child("Unlink"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("linked-device-cancel", idx))
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_lg()
                                                                .border_1()
                                                                .border_color(theme.border)
                                                                .text_xs()
                                                                .cursor_pointer()
                                                                .hover(|s| {
                                                                    s.bg(theme.sidebar_hover)
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, window, cx| {
                                                                        this.cancel_unlink(
                                                                            window, cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child("Cancel"),
                                                        ),
                                                )
                                            })
                                            .when(!confirming && !is_primary, |el| {
                                                el.child(
                                                    div()
                                                        .id(("linked-device-unlink", idx))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded_lg()
                                                        .text_xs()
                                                        .text_color(theme.destructive)
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(theme.sidebar_hover))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.request_unlink(
                                                                    device_id, window, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child("Unlink"),
                                                )
                                            })
                                    }))
                                    .when(self.devices.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex_1()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .py_8()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child("No linked devices"),
                                        )
                                    }),
                            )
                            .when(show_add_panel, |el| {
                                // Inline "add device" panel, like the GTK alert dialog
                                // with the URL entry row.
                                el.child(
                                    div()
                                        .border_t_1()
                                        .border_color(theme.border)
                                        .p_4()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme.muted_foreground)
                                                .child("DEVICE URL"),
                                        )
                                        .child(
                                            div()
                                                .h(px(36.0))
                                                .px_3()
                                                .rounded_lg()
                                                .bg(theme.input_background)
                                                .flex()
                                                .items_center()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child(if link_url.is_empty() {
                                                    SharedString::from("sgnl://link?uuid=…")
                                                } else {
                                                    SharedString::from(link_url)
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .justify_end()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .id("linked-devices-add-cancel")
                                                        .px_4()
                                                        .py_2()
                                                        .rounded_lg()
                                                        .border_1()
                                                        .border_color(theme.border)
                                                        .text_sm()
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(theme.sidebar_hover))
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.toggle_add_panel(window, cx);
                                                            },
                                                        ))
                                                        .child("Cancel"),
                                                )
                                                .child(
                                                    div()
                                                        .id("linked-devices-add-confirm")
                                                        .px_4()
                                                        .py_2()
                                                        .rounded_lg()
                                                        .bg(theme.accent)
                                                        .text_sm()
                                                        .text_color(gpui::white())
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.add_device(window, cx);
                                                            },
                                                        ))
                                                        .child("Add Device"),
                                                ),
                                        ),
                                )
                            })
                            .child(
                                // Footer button
                                div()
                                    .border_t_1()
                                    .border_color(theme.border)
                                    .p_3()
                                    .child(
                                        div()
                                            .id("linked-devices-add")
                                            .py_2()
                                            .rounded_lg()
                                            .bg(theme.accent)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_sm()
                                            .text_color(gpui::white())
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.toggle_add_panel(window, cx);
                                            }))
                                            .child("Link New Device"),
                                    ),
                            ),
                    )
            })
    }
}

/// Demo data — replace with real backend data.
fn demo_devices() -> Vec<DeviceInfo> {
    use chrono::Utc;

    vec![
        DeviceInfo {
            id: Uuid::new_v4(),
            name: "This Mac".to_string(),
            last_seen: Some(Utc::now()),
            is_primary: true,
        },
        DeviceInfo {
            id: Uuid::new_v4(),
            name: "iPhone 15 Pro".to_string(),
            last_seen: Some(Utc::now() - chrono::Duration::minutes(5)),
            is_primary: false,
        },
        DeviceInfo {
            id: Uuid::new_v4(),
            name: "iPad Air".to_string(),
            last_seen: Some(Utc::now() - chrono::Duration::days(2)),
            is_primary: false,
        },
        DeviceInfo {
            id: Uuid::new_v4(),
            name: "Old Android".to_string(),
            last_seen: None,
            is_primary: false,
        },
    ]
}
