# GPUI Port Guide — Flare for macOS

This document maps every GTK4/Libadwaita pattern used in the original Flare codebase
to its GPUI equivalent. Use it as a reference when porting each module.

## Architecture Overview

```
Original (GTK4)                  GPUI Port
──────────────                   ─────────
src/main.rs           →          gpui/src/main.rs
src/gui/window.rs     →          gpui/src/main.rs (MainWindow)
src/gui/channel_list.rs →        gpui/src/views/channel_list.rs
src/gui/channel_messages.rs →    gpui/src/views/message_view.rs
src/gui/setup_window.rs →        gpui/src/views/setup_view.rs
src/gui/message_item.rs →        gpui/src/views/message_item.rs (TODO)
src/gui/components/*  →          gpui/src/views/components/ (TODO)
src/backend/manager.rs →         gpui/src/backend/manager.rs (TODO)
src/backend/channel.rs →         gpui/src/models.rs (Channel)
src/backend/message.rs →         gpui/src/models.rs (Message)
src/backend/contact.rs →         gpui/src/models.rs (Contact)
```

## Pattern Mapping

### 1. Object System

| GTK4 / glib | GPUI |
|---|---|
| `glib::wrapper!` + `ObjectSubclass` | `struct` + `Entity<T>` via `cx.new()` |
| `glib::Object` properties | Plain struct fields |
| `glib::signal` / `connect_*` | `cx.listener()`, `cx.on_action()`, callbacks |
| `glib::clone!` macro | `cx.listener()` handles weak refs automatically |
| `Row`, `Column`, `Box` (layout) | `div().flex().flex_row()` / `.flex_col()` |

**Example — GTK4:**
```rust
glib::wrapper! {
    pub struct ChannelList(ObjectSubclass<imp::ChannelList>)
        @extends gtk::Widget;
}

impl ChannelList {
    pub fn new() -> Self {
        Object::builder::<Self>().build()
    }
}
```

**GPUI equivalent:**
```rust
pub struct ChannelList {
    channels: Vec<Channel>,
    selected_id: Option<ChannelId>,
}

impl ChannelList {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { channels: vec![], selected_id: None }
    }
}

// Instantiate with:
let list = cx.new(|cx| ChannelList::new(cx));
```

### 2. State Management

| GTK4 / glib | GPUI |
|---|---|
| `glib::Property` / `Cell<T>` / `RefCell<T>` | Plain fields + `cx.notify()` |
| `gio::Settings` (GSettings) | `gpui::SettingsStore` or file-based config |
| `gtk::StringList` / `gio::ListStore` | `Vec<T>` in entity state |
| `gtk::SignalListItemFactory` | `Render::render()` with `.children()` |

**Key difference:** GPUI uses a "pull" model — when state changes, call `cx.notify()`
and the framework re-renders. GTK uses a "push" model with signals.

### 3. Widgets → Elements

| GTK4 / Libadwaita | GPUI |
|---|---|
| `gtk::Label` | `div().child("text")` |
| `gtk::Button` | `div().cursor_pointer().on_mouse_down(...)` |
| `gtk::Entry` / `gtk::TextView` | `gpui::Input` / `gpui::TextInput` |
| `gtk::ListBox` / `gtk::ListView` | `div().overflow_y_scroll().children(...)` |
| `gtk::Image` / `gtk::Picture` | `gpui::Img` / `div().bg(...)` |
| `gtk::Scrollable` | `.overflow_y_scroll()` / `.overflow_x_scroll()` |
| `adw::HeaderBar` | Custom `div()` with title + buttons |
| `adw::ApplicationWindow` | `cx.open_window(WindowOptions, ...)` |
| `gtk::Dialog` / `adw::Dialog` | `cx.open_window()` or modal `div()` overlay |
| `gtk::MenuButton` / `gio::Menu` | `gpui::Menu` / context menu |
| `gtk::CssProvider` | `gpui::Theme` / inline styles |

### 4. Layout

| GTK4 | GPUI |
|---|---|
| `gtk::Box` (horizontal) | `div().flex().flex_row()` |
| `gtk::Box` (vertical) | `div().flex().flex_col()` |
| `gtk::Grid` | `div().grid()` or nested flex |
| `gtk::Overlay` | `div().relative().child(...).child(abs_div())` |
| `gtk::Paned` | `div().flex()` with fixed-width sidebar |
| `margin_start/end/top/bottom` | `.ml()`, `.mr()`, `.mt()`, `.mb()`, `.mx()`, `.my()`, `.p()` |
| `width_request` / `height_request` | `.w(px(...))` / `.h(px(...))` |
| `hexpand` / `vexpand` | `.flex_1()` |
| `halign` / `valign` | `.items_*()` / `.justify_*()` |

### 5. Resources & Assets

| GTK4 | GPUI |
|---|---|
| `GResource` (`.gresource.xml`) | `gpui::AssetSource` + `include_bytes!()` |
| `gtk::IconTheme` | SF Symbols (macOS) or bundled SVG/PNG |
| `gettext` (`.po` files) | `rust-i18n` crate or `fluent-rs` |
| CSS (`gtk.css`) | Inline Tailwind-style methods (`.bg()`, `.p()`, etc.) |

### 6. Platform Services

| GTK4 / Linux | GPUI / macOS |
|---|---|
| `libsecret` / `oo7` (keyring) | `keyring` crate with `apple-native` feature |
| `gio::Settings` (dconf) | `~/.config/flare/config.toml` or `NSUserDefaults` |
| `gio::Notification` | `macos-notification-sys` or `notify-rust` |
| `GtkApplication` D-Bus actions | `gpui::Action` + menu bar |
| XDG autostart (`.desktop`) | `LaunchServices` / Login Items |
| `ashpd` (xdg-desktop-portal) | Native macOS APIs |

### 7. Async & Threading

| GTK4 | GPUI |
|---|---|
| `glib::MainContext::spawn_local` | `cx.spawn()` / `cx.spawn_in()` |
| `tokio::spawn` + `glib::idle_add` | `cx.spawn()` with `cx.update()` |
| `glib::source::timeout_add` | `cx.spawn()` with `tokio::time::sleep` |
| Signal on main thread | GPUI entities are main-thread only; use `cx.update()` |

### 8. The Backend Layer

The `src/backend/` directory wraps `flare-backend` crates (`fmanager`, `fstore`, `ftypes`).
These are **platform-agnostic Rust crates** — they should compile on macOS as-is.

What needs to change:
- Remove `gtk::gdk::Texture` / `gdk_pixbuf::Pixbuf` → use `image::DynamicImage`
- Remove `gio::Settings` → use file-based config
- Remove `oo7::Keyring` → use `keyring` crate
- Remove `gio::Notification` → use macOS notification API
- Remove `glib::Object` wrapper → plain Rust struct + `tokio::sync::broadcast` for events

## Porting Order (Recommended)

1. **Models** (`src/models.rs`) — Done. Pure Rust types, no UI deps.
2. **Theme** (`src/theme.rs`) — Done. Color palette matching Libadwaita.
3. **Main window shell** (`src/main.rs`) — Done. Window + sidebar + content split.
4. **Channel list** (`src/views/channel_list.rs`) — Done. Sidebar with channels.
5. **Message view** (`src/views/message_view.rs`) — Done. Message bubbles + input.
6. **Setup view** (`src/views/setup_view.rs`) — Done. QR linking flow UI.
7. **Backend integration** — TODO. Wire `fmanager`/`fstore` into GPUI entities.
8. **Message items** — TODO. Port `src/gui/message_item.rs` (681 lines).
9. **Attachments** — TODO. Port image/video/audio/file attachment components.
10. **Dialogs** — TODO. Port new channel, preferences, channel info, etc.
11. **Emoji picker** — TODO. Port `src/gui/components/emoji_picker.rs`.
12. **Text entry** — TODO. Rich text input with formatting.
13. **Notifications** — TODO. macOS notification center integration.
14. **Keychain** — TODO. Store encryption keys in macOS Keychain.
15. **Polish** — TODO. Animations, context menus, keyboard shortcuts, accessibility.

## Building

```sh
cd gpui/
cargo build --release
./target/release/flare-gpui
```

## Key Differences to Watch For

1. **No subclassing.** GPUI uses composition over inheritance. Every "widget" is a
   struct that implements `Render`.
2. **Immediate-mode rendering.** `render()` is called on every state change.
   Don't store element references — store data and re-render.
3. **Entity lifecycle.** Entities are reference-counted. Use `cx.new()` to create,
   and clone the `Entity<T>` handle to share.
4. **Focus is explicit.** Use `FocusHandle` and `track_focus()` for keyboard nav.
5. **Actions over signals.** Use `cx.on_action()` for commands, not signal callbacks.
