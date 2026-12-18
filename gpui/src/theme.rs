use gpui::{App, AppContext, Entity, Hsla, rgb};

/// Theme colors for the Flare GPUI port.
/// Mirrors the Libadwaita color scheme used in the GTK version.
pub struct FlareTheme {
    pub background: Hsla,
    pub foreground: Hsla,
    pub sidebar_background: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_selected: Hsla,
    pub sidebar_hover: Hsla,
    pub message_outgoing: Hsla,
    pub message_incoming: Hsla,
    pub accent: Hsla,
    pub destructive: Hsla,
    pub muted_foreground: Hsla,
    pub border: Hsla,
    pub input_background: Hsla,
}

impl FlareTheme {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self::dark())
    }

    /// Dark theme (default, matches Libadwaita dark).
    pub fn dark() -> Self {
        Self {
            background: rgb(0x1e1e1e).into(),
            foreground: rgb(0xffffff).into(),
            sidebar_background: rgb(0x2d2d2d).into(),
            sidebar_border: rgb(0x3d3d3d).into(),
            sidebar_selected: rgb(0x0a84ff).into(),
            sidebar_hover: rgb(0x3a3a3a).into(),
            message_outgoing: rgb(0x0a84ff).into(),
            message_incoming: rgb(0x3a3a3a).into(),
            accent: rgb(0x0a84ff).into(),
            destructive: rgb(0xff453a).into(),
            muted_foreground: rgb(0x8e8e93).into(),
            border: rgb(0x3d3d3d).into(),
            input_background: rgb(0x3a3a3a).into(),
        }
    }

    /// Light theme.
    pub fn light() -> Self {
        Self {
            background: rgb(0xffffff).into(),
            foreground: rgb(0x000000).into(),
            sidebar_background: rgb(0xf5f5f7).into(),
            sidebar_border: rgb(0xd1d1d6).into(),
            sidebar_selected: rgb(0x007aff).into(),
            sidebar_hover: rgb(0xe8e8ed).into(),
            message_outgoing: rgb(0x007aff).into(),
            message_incoming: rgb(0xe8e8ed).into(),
            accent: rgb(0x007aff).into(),
            destructive: rgb(0xff3b30).into(),
            muted_foreground: rgb(0x8e8e93).into(),
            border: rgb(0xd1d1d6).into(),
            input_background: rgb(0xf5f5f7).into(),
        }
    }
}
