use gpui::{div, prelude::*, px, Context, Entity, FocusHandle, Render, SharedString, Window};

use crate::models::{Message, MessageStatus};
use crate::FlareApp;

use super::backdrop_color;

/// Which page of the message info dialog is shown, mirroring the GTK
/// `MessageInfoDialogPage` enum.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageInfoPage {
    Receipts,
    Reactions,
    Edits,
}

impl MessageInfoPage {
    fn title(self) -> &'static str {
        match self {
            MessageInfoPage::Receipts => "Receipts",
            MessageInfoPage::Reactions => "Reactions",
            MessageInfoPage::Edits => "Edits",
        }
    }
}

const PAGES: &[MessageInfoPage] = &[
    MessageInfoPage::Receipts,
    MessageInfoPage::Reactions,
    MessageInfoPage::Edits,
];

/// Message info dialog — mirrors `src/gui/message_info_dialog.rs` from the GTK
/// version. Shows a preview of the message and tabbed pages with delivery
/// receipts, reactions and the edit history.
pub struct MessageInfoDialog {
    app: Entity<FlareApp>,
    message: Message,
    page: MessageInfoPage,
    /// Demo receipts: (contact name, formatted timestamp) per receipt kind.
    receipts_viewed: Vec<(String, String)>,
    receipts_read: Vec<(String, String)>,
    receipts_delivered: Vec<(String, String)>,
    /// Demo reactions: (contact name, emoji).
    reactions: Vec<(String, String)>,
    /// Demo edit history: (body, formatted timestamp).
    edits: Vec<(String, String)>,
    visible: bool,
    focus_handle: FocusHandle,
}

impl MessageInfoDialog {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            message: demo_message(),
            page: MessageInfoPage::Receipts,
            receipts_viewed: vec![
                ("Alice Smith".to_string(), "Today 14:32".to_string()),
                ("Bob Taylor".to_string(), "Today 14:35".to_string()),
            ],
            receipts_read: vec![("Carol Danvers".to_string(), "Today 14:40".to_string())],
            receipts_delivered: vec![
                ("David Kim".to_string(), "Today 14:31".to_string()),
                ("Emma Wilson".to_string(), "Today 14:31".to_string()),
                ("Frank Miller".to_string(), "Today 14:33".to_string()),
            ],
            reactions: vec![
                ("Alice Smith".to_string(), "👍".to_string()),
                ("Bob Taylor".to_string(), "🎉".to_string()),
            ],
            edits: vec![
                (
                    "Let's meet at 7pm instead".to_string(),
                    "Today 14:20".to_string(),
                ),
                (
                    "Let's meet at 7:30pm instead".to_string(),
                    "Today 14:25".to_string(),
                ),
            ],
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

    /// Show the dialog for a different message, on the given page.
    pub fn set_message(
        &mut self,
        message: Message,
        page: MessageInfoPage,
        cx: &mut Context<Self>,
    ) {
        self.message = message;
        self.page = page;
        cx.notify();
    }

    fn set_page(&mut self, page: MessageInfoPage, _window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    fn close_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .id("message-info-close")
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

    /// A contact row with a trailing suffix, like `ContactItemCompact` in GTK.
    fn contact_row(
        &self,
        id: (&'static str, usize),
        name: &str,
        suffix: SharedString,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let initial = SharedString::from(
            name.chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_default(),
        );

        div()
            .id(id)
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_lg()
            .hover(|s| s.bg(theme.sidebar_hover))
            .child(
                div()
                    .size(px(32.0))
                    .rounded_full()
                    .bg(theme.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(gpui::white())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(initial),
            )
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .truncate()
                    .child(SharedString::from(name.to_string())),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(suffix),
            )
    }

    fn section_label(&self, text: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);

        div()
            .text_xs()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground)
            .child(text)
    }
}

impl Render for MessageInfoDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let visible = self.visible;
        let page = self.page;

        let body = SharedString::from(self.message.body.clone());
        let time = SharedString::from(self.message.timestamp.format("%H:%M").to_string());
        let status = SharedString::from(match self.message.status {
            MessageStatus::Sending => "Sending…",
            MessageStatus::Sent => "Sent",
            MessageStatus::Delivered => "Delivered",
            MessageStatus::Read => "Read",
            MessageStatus::Failed => "Failed",
        });
        let is_outgoing = self.message.is_outgoing;

        // Clone the demo lists so the render closures can own them.
        let receipts_viewed = self.receipts_viewed.clone();
        let receipts_read = self.receipts_read.clone();
        let receipts_delivered = self.receipts_delivered.clone();
        let reactions = self.reactions.clone();
        let edits = self.edits.clone();

        div()
            .id("message-info-dialog")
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
                            .id("message-info-panel")
                            .w(px(440.0))
                            .h(px(520.0))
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
                                            .child("Message Info"),
                                    )
                                    .child(self.close_button(cx)),
                            )
                            .child(
                                // Message preview
                                div()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .flex_col()
                                    .when(is_outgoing, |el| el.items_end())
                                    .when(!is_outgoing, |el| el.items_start())
                                    .child(
                                        div()
                                            .max_w(px(360.0))
                                            .px_3()
                                            .py_2()
                                            .rounded_lg()
                                            .bg(if is_outgoing {
                                                theme.message_outgoing
                                            } else {
                                                theme.message_incoming
                                            })
                                            .when(is_outgoing, |el| el.text_color(gpui::white()))
                                            .child(body),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .mt_1()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(time)
                                            .child(status),
                                    ),
                            )
                            .child(
                                // Tab bar, like the GTK `adw::ViewStack` switcher.
                                div()
                                    .flex()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .children(PAGES.iter().enumerate().map(|(idx, p)| {
                                        let selected = *p == page;
                                        let page_id = *p;
                                        div()
                                            .id(("message-info-tab", idx))
                                            .flex_1()
                                            .py_2()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .cursor_pointer()
                                            .when(selected, |el| {
                                                el.text_color(theme.accent)
                                                    .border_b_2()
                                                    .border_color(theme.accent)
                                            })
                                            .when(!selected, |el| {
                                                el.text_color(theme.muted_foreground)
                                                    .hover(|s| s.bg(theme.sidebar_hover))
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.set_page(page_id, window, cx);
                                            }))
                                            .child(p.title())
                                    })),
                            )
                            .child(
                                // Page content
                                div()
                                    .id("message-info-scroll")
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .p_4()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .children(match page {
                                        MessageInfoPage::Receipts => {
                                            render_receipts_page(
                                                self,
                                                &receipts_viewed,
                                                &receipts_read,
                                                &receipts_delivered,
                                                cx,
                                            )
                                        }
                                        MessageInfoPage::Reactions => render_reactions_page(
                                            self, &reactions, cx,
                                        ),
                                        MessageInfoPage::Edits => {
                                            render_edits_page(self, &edits, cx)
                                        }
                                    }),
                            ),
                    )
            })
    }
}

/// Build the rows of the receipts page. Returns a vec of elements so it can be
/// passed to `.children()`.
fn render_receipts_page(
    dialog: &MessageInfoDialog,
    viewed: &[(String, String)],
    read: &[(String, String)],
    delivered: &[(String, String)],
    cx: &Context<MessageInfoDialog>,
) -> Vec<gpui::AnyElement> {
    let mut rows = Vec::new();

    for (label, receipts, prefix) in [
        ("Viewed", viewed, "receipt-viewed"),
        ("Read", read, "receipt-read"),
        ("Delivered", delivered, "receipt-delivered"),
    ] {
        if receipts.is_empty() {
            continue;
        }
        rows.push(dialog.section_label(label, cx).into_any_element());
        for (idx, (name, time)) in receipts.iter().enumerate() {
            rows.push(
                dialog
                    .contact_row(
                        (prefix, idx),
                        name,
                        SharedString::from(time.clone()),
                        cx,
                    )
                    .into_any_element(),
            );
        }
    }

    if rows.is_empty() {
        let theme = dialog.app.read(cx).theme.read(cx);
        rows.push(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .py_8()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("No receipts yet")
                .into_any_element(),
        );
    }

    rows
}

fn render_reactions_page(
    dialog: &MessageInfoDialog,
    reactions: &[(String, String)],
    cx: &Context<MessageInfoDialog>,
) -> Vec<gpui::AnyElement> {
    let mut rows = Vec::new();

    if reactions.is_empty() {
        let theme = dialog.app.read(cx).theme.read(cx);
        rows.push(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .py_8()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("No reactions")
                .into_any_element(),
        );
        return rows;
    }

    for (idx, (name, emoji)) in reactions.iter().enumerate() {
        rows.push(
            dialog
                .contact_row(
                    ("receipt-reaction", idx),
                    name,
                    SharedString::from(emoji.clone()),
                    cx,
                )
                .into_any_element(),
        );
    }

    rows
}

fn render_edits_page(
    dialog: &MessageInfoDialog,
    edits: &[(String, String)],
    cx: &Context<MessageInfoDialog>,
) -> Vec<gpui::AnyElement> {
    let theme = dialog.app.read(cx).theme.read(cx);
    let mut rows = Vec::new();

    if edits.is_empty() {
        rows.push(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .py_8()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("Not edited")
                .into_any_element(),
        );
        return rows;
    }

    for (idx, (body, time)) in edits.iter().enumerate() {
        rows.push(
            div()
                .id(("message-info-edit", idx))
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded_lg()
                .bg(theme.input_background)
                .child(
                    div()
                        .text_sm()
                        .child(SharedString::from(body.clone())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(SharedString::from(time.clone())),
                )
                .into_any_element(),
        );
    }

    rows
}

/// Demo data — replace with real backend data.
fn demo_message() -> Message {
    use chrono::Utc;
    use uuid::Uuid;

    Message {
        id: Uuid::new_v4(),
        channel_id: Uuid::new_v4(),
        sender_id: Uuid::new_v4(),
        body: "Are we still on for tonight?".to_string(),
        timestamp: Utc::now(),
        is_outgoing: true,
        status: MessageStatus::Delivered,
        attachments: vec![],
        reply_to: None,
    }
}
