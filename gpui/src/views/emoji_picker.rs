use std::rc::Rc;

use gpui::{
    div, prelude::*, px, App, Context, Entity, FocusHandle, KeyDownEvent, Render, SharedString,
    Window,
};

use crate::FlareApp;

/// A single emoji entry: the emoji character plus a searchable name.
pub type EmojiEntry = (&'static str, &'static str);

/// An emoji category shown as a tab in the picker.
pub struct EmojiCategory {
    pub name: &'static str,
    pub icon: &'static str,
    pub emojis: &'static [EmojiEntry],
}

/// Callback invoked when the user picks an emoji — mirrors the GTK
/// `reacted` signal on `FlEmojiPicker`.
pub type EmojiSelectedFn = dyn Fn(SharedString, &mut Window, &mut App) + 'static;

/// Grid-based emoji picker popover — mirrors `src/gui/components/emoji_picker.rs`
/// from the GTK version.
pub struct EmojiPicker {
    app: Entity<FlareApp>,
    focus_handle: FocusHandle,
    selected_category: usize,
    search_query: String,
    on_emoji_selected: Option<Rc<EmojiSelectedFn>>,
}

impl EmojiPicker {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        Self {
            app,
            focus_handle: cx.focus_handle(),
            selected_category: 0,
            search_query: String::new(),
            on_emoji_selected: None,
        }
    }

    /// Register a callback to run when an emoji is clicked.
    pub fn set_on_emoji_selected(
        &mut self,
        callback: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) {
        self.on_emoji_selected = Some(Rc::new(callback));
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn select_category(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected_category = index;
        self.search_query.clear();
        cx.notify();
    }

    fn select_emoji(&mut self, emoji: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        log::trace!("Emoji picked: {}", emoji);
        if let Some(handler) = self.on_emoji_selected.clone() {
            handler(emoji, window, cx);
        }
        cx.notify();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_query.clear();
        cx.notify();
    }

    /// Lightweight keyboard-driven search field: the picker root tracks the
    /// focus handle, so key events arrive here while the search box is
    /// "focused" (clicked).
    fn handle_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "backspace" => {
                self.search_query.pop();
                cx.notify();
            }
            "escape" => {
                self.search_query.clear();
                cx.notify();
            }
            _ => {
                // Let shortcuts (cmd/ctrl+key) through untouched.
                if keystroke.modifiers.control || keystroke.modifiers.platform {
                    return;
                }
                if let Some(ch) = &keystroke.key_char {
                    if !ch.chars().any(|c| c.is_control()) {
                        self.search_query.push_str(ch);
                        cx.notify();
                    }
                }
            }
        }
    }

    /// Emojis to display: the selected category, or search results across
    /// all categories when a query is present.
    fn visible_emojis(&self) -> Vec<EmojiEntry> {
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() {
            EMOJI_CATEGORIES[self.selected_category].emojis.to_vec()
        } else {
            EMOJI_CATEGORIES
                .iter()
                .flat_map(|category| category.emojis.iter())
                .filter(|(_, name)| name.to_lowercase().contains(&query))
                .copied()
                .collect()
        }
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.app.read(cx).theme.read(cx);
        let emojis = self.visible_emojis();
        let searching = !self.search_query.trim().is_empty();
        let query = SharedString::from(self.search_query.clone());

        div()
            .id("emoji-picker")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                this.handle_key_down(event, cx);
            }))
            .w(px(320.0))
            .h(px(400.0))
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .border_1()
            .border_color(theme.border)
            .rounded_lg()
            .overflow_hidden()
            // Search input
            .child(
                div()
                    .id("emoji-search")
                    .flex()
                    .items_center()
                    .gap_2()
                    .mx_2()
                    .my_2()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(theme.input_background)
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child("🔍"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .truncate()
                            .when(searching, |el| el.text_color(theme.foreground))
                            .when(!searching, |el| el.text_color(theme.muted_foreground))
                            .child(if searching {
                                query
                            } else {
                                SharedString::from("Search emoji...")
                            }),
                    )
                    .when(searching, |el| {
                        el.child(
                            div()
                                .id("emoji-search-clear")
                                .text_color(theme.muted_foreground)
                                .cursor_pointer()
                                .hover(|s| s.text_color(theme.foreground))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_search(cx);
                                }))
                                .child("✕"),
                        )
                    }),
            )
            // Category tab bar
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .children(EMOJI_CATEGORIES.iter().enumerate().map(|(idx, category)| {
                        let is_selected = idx == self.selected_category && !searching;
                        let icon = SharedString::from(category.icon);
                        div()
                            .id(("emoji-tab", idx))
                            .size(px(36.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_lg()
                            .text_xl()
                            .cursor_pointer()
                            .when(is_selected, |el| {
                                el.bg(theme.sidebar_selected)
                            })
                            .when(!is_selected, |el| {
                                el.hover(|s| s.bg(theme.sidebar_hover))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_category(idx, cx);
                            }))
                            .child(icon)
                    })),
            )
            // Emoji grid
            .child(
                div()
                    .id("emoji-grid-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .children(emojis.iter().enumerate().map(|(idx, (emoji, _))| {
                                let emoji_text = SharedString::from(*emoji);
                                let emoji_for_click = emoji_text.clone();
                                div()
                                    .id(("emoji-cell", idx))
                                    .size(px(36.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_lg()
                                    .text_xl()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.sidebar_hover))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.select_emoji(emoji_for_click.clone(), window, cx);
                                    }))
                                    .child(emoji_text)
                            })),
                    )
                    .when(emojis.is_empty(), |el| {
                        el.child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child("No emoji found"),
                        )
                    }),
            )
    }
}

/// Demo emoji data — a curated list of common emojis per category.
/// Replace with the full emoji set (e.g. from the backend) when integrating.
pub const EMOJI_CATEGORIES: &[EmojiCategory] = &[
    EmojiCategory {
        name: "Smileys",
        icon: "😀",
        emojis: &[
            ("😀", "grinning face"),
            ("😃", "smiling face"),
            ("😄", "smile"),
            ("😁", "grin"),
            ("😆", "laughing"),
            ("😅", "sweat smile"),
            ("😂", "joy tears"),
            ("🙂", "slightly smiling"),
            ("🙃", "upside down"),
            ("😉", "wink"),
            ("😊", "blush"),
            ("😍", "heart eyes"),
            ("😘", "kissing heart"),
            ("😎", "sunglasses cool"),
            ("🤔", "thinking"),
            ("🤗", "hug"),
            ("😐", "neutral face"),
            ("😴", "sleeping"),
            ("😢", "cry sad"),
            ("😭", "sob loudly crying"),
            ("😡", "rage angry"),
            ("🥳", "partying face celebration"),
            ("😇", "innocent halo angel"),
            ("🤠", "cowboy hat"),
            ("👻", "ghost halloween"),
            ("💀", "skull dead"),
            ("🤖", "robot bot"),
            ("🎃", "jack o lantern halloween"),
        ],
    },
    EmojiCategory {
        name: "Gestures",
        icon: "👍",
        emojis: &[
            ("👍", "thumbs up yes approve"),
            ("👎", "thumbs down no disapprove"),
            ("👌", "ok fine perfect"),
            ("✌️", "victory peace"),
            ("🤞", "fingers crossed luck"),
            ("🤟", "love you"),
            ("🤘", "rock on metal"),
            ("👏", "clap applause"),
            ("🙌", "raised hands hooray"),
            ("🙏", "folded hands please pray thanks"),
            ("💪", "muscle strong flex"),
            ("👋", "wave hello goodbye"),
            ("🤝", "handshake deal agreement"),
            ("✍️", "writing hand"),
            ("👀", "eyes look watching"),
            ("🧠", "brain smart mind"),
            ("🫶", "heart hands love"),
            ("👉", "point right"),
            ("👈", "point left"),
            ("☝️", "index finger up"),
            ("👇", "point down"),
            ("✋", "raised hand stop high five"),
            ("🖐️", "hand open fingers"),
            ("🫡", "salute respect"),
        ],
    },
    EmojiCategory {
        name: "Hearts",
        icon: "❤",
        emojis: &[
            ("❤", "red heart love"),
            ("🧡", "orange heart"),
            ("💛", "yellow heart"),
            ("💚", "green heart"),
            ("💙", "blue heart"),
            ("💜", "purple heart"),
            ("🖤", "black heart"),
            ("🤍", "white heart"),
            ("🤎", "brown heart"),
            ("💔", "broken heart sad breakup"),
            ("❣️", "heart exclamation"),
            ("💕", "two hearts love"),
            ("💞", "revolving hearts"),
            ("💓", "heartbeat pulse"),
            ("💗", "heartpulse growing love"),
            ("💖", "sparkling heart"),
            ("💘", "heart arrow cupid"),
            ("💝", "heart gift present"),
            ("💟", "heart decoration"),
            ("♥️", "heart suit cards"),
            ("💯", "hundred perfect score"),
            ("💢", "anger symbol"),
            ("💫", "dizzy star"),
            ("💦", "sweat drops water"),
            ("💨", "dash fast wind"),
        ],
    },
    EmojiCategory {
        name: "Animals",
        icon: "🐱",
        emojis: &[
            ("🐶", "dog puppy pet"),
            ("🐱", "cat kitten pet"),
            ("🐭", "mouse"),
            ("🐹", "hamster pet"),
            ("🐰", "rabbit bunny"),
            ("🦊", "fox"),
            ("🐻", "bear teddy"),
            ("🐼", "panda"),
            ("🐨", "koala"),
            ("🐯", "tiger"),
            ("🦁", "lion"),
            ("🐮", "cow"),
            ("🐷", "pig"),
            ("🐸", "frog"),
            ("🐵", "monkey"),
            ("🐔", "chicken"),
            ("🐧", "penguin"),
            ("🐦", "bird"),
            ("🦆", "duck"),
            ("🦉", "owl wise"),
            ("🐴", "horse"),
            ("🦄", "unicorn magic"),
            ("🐝", "bee honey"),
            ("🦋", "butterfly"),
            ("🐢", "turtle slow"),
            ("🐍", "snake"),
            ("🐙", "octopus"),
            ("🦀", "crab"),
            ("🐬", "dolphin"),
            ("🐳", "whale ocean"),
            ("🦈", "shark"),
            ("🐘", "elephant"),
        ],
    },
    EmojiCategory {
        name: "Food",
        icon: "🍔",
        emojis: &[
            ("🍎", "apple red fruit"),
            ("🍊", "orange fruit"),
            ("🍋", "lemon sour"),
            ("🍌", "banana fruit"),
            ("🍉", "watermelon fruit"),
            ("🍇", "grapes fruit"),
            ("🍓", "strawberry fruit"),
            ("🫐", "blueberries fruit"),
            ("🍑", "peach fruit"),
            ("🥭", "mango fruit"),
            ("🍍", "pineapple fruit"),
            ("🥥", "coconut"),
            ("🥝", "kiwi fruit"),
            ("🍅", "tomato vegetable"),
            ("🥑", "avocado"),
            ("🥦", "broccoli vegetable"),
            ("🌽", "corn vegetable"),
            ("🥕", "carrot vegetable"),
            ("🍞", "bread toast"),
            ("🧀", "cheese"),
            ("🍔", "hamburger burger"),
            ("🍟", "fries french"),
            ("🍕", "pizza slice"),
            ("🌭", "hot dog"),
            ("🌮", "taco mexican"),
            ("🌯", "burrito wrap"),
            ("🍣", "sushi japanese"),
            ("🍜", "ramen noodles soup"),
            ("🍦", "ice cream dessert"),
            ("🍩", "donut doughnut dessert"),
            ("🍪", "cookie dessert"),
            ("🎂", "birthday cake celebration"),
            ("🍫", "chocolate bar sweet"),
            ("🍿", "popcorn movie"),
            ("☕", "coffee hot drink"),
            ("🍺", "beer mug drink"),
            ("🍷", "wine glass drink"),
            ("🥤", "cup soda drink"),
        ],
    },
    EmojiCategory {
        name: "Activities",
        icon: "⚽",
        emojis: &[
            ("⚽", "soccer football sport ball"),
            ("🏀", "basketball sport ball"),
            ("🏈", "football american sport"),
            ("⚾", "baseball sport ball"),
            ("🎾", "tennis sport ball"),
            ("🏐", "volleyball sport"),
            ("🎱", "billiards pool 8 ball"),
            ("🏓", "ping pong table tennis"),
            ("🏸", "badminton"),
            ("🥅", "goal net sport"),
            ("⛳", "golf flag sport"),
            ("🎣", "fishing pole"),
            ("🎿", "ski skiing snow"),
            ("🏂", "snowboard snow"),
            ("🏋️", "weightlifting gym strong"),
            ("🏆", "trophy win champion"),
            ("🥇", "first place gold medal win"),
            ("🎯", "dart bullseye target"),
            ("🎮", "video game controller gaming"),
            ("🎲", "game die dice random"),
            ("🎸", "guitar music instrument"),
            ("🎺", "trumpet music instrument"),
            ("🎹", "piano music instrument"),
            ("🥁", "drum music instrument"),
            ("🎨", "art palette paint creative"),
            ("🎬", "clapper movie film action"),
            ("🎤", "microphone sing karaoke"),
            ("🎧", "headphones music listen"),
            ("✈️", "airplane plane travel flight"),
            ("🚗", "car automobile drive"),
            ("🚀", "rocket launch space ship"),
        ],
    },
];
