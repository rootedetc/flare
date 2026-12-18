# Flare — GPUI/macOS Port

This directory contains the ongoing port of [Flare](https://gitlab.com/schmiddi-on-mobile/flare)
from GTK4/Libadwaita to [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui),
targeting macOS.

## Status: Early Foundation

The basic application shell is in place:

- [x] Project scaffold (`Cargo.toml`, module structure)
- [x] Theme system (dark/light, matching Libadwaita colors)
- [x] Data models (Channel, Contact, Message, Attachment, DeviceInfo)
- [x] Main window with sidebar + content split
- [x] Channel list sidebar
- [x] Message view with bubbles and input area
- [x] Setup/linking view with QR code placeholder
- [ ] Backend integration (`flare-backend` crates)
- [ ] Message item rendering (attachments, replies, reactions)
- [ ] Dialogs (new channel, preferences, channel info)
- [ ] macOS Keychain integration
- [ ] macOS notification center
- [ ] Emoji picker
- [ ] Rich text input

See [PORTING.md](./PORTING.md) for the full GTK4 → GPUI pattern mapping and
recommended porting order.

## Building

```sh
cd gpui/
cargo build --release
./target/release/flare-gpui
```

### Prerequisites (macOS)

- Rust 1.82+ (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- Xcode Command Line Tools (`xcode-select --install`)

## Architecture

```
gpui/
├── Cargo.toml          # GPUI + flare-backend dependencies
├── PORTING.md          # GTK4 → GPUI mapping guide
├── assets/             # Images, icons, fonts
└── src/
    ├── main.rs         # App entry point, MainWindow
    ├── theme.rs        # Color palette (dark/light)
    ├── models.rs       # Channel, Message, Contact, etc.
    └── views/
        ├── mod.rs
        ├── channel_list.rs   # Sidebar
        ├── message_view.rs   # Message thread + input
        └── setup_view.rs     # QR linking flow
```

## License

AGPL-3.0-only (same as the original Flare project).
