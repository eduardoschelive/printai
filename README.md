# screenxoter

A screenshot tool for Windows that lives in the system tray.

Press **PrintScreen**: the screen freezes under a dimmed overlay. Pick a mode in the bar at the top (or press **1**, **2**, **3**); the last mode used is remembered.

| Mode | How to select |
|---|---|
| **Area** | Drag a rectangle. Drag again to replace it. |
| **Screen** | Click a monitor to capture all of it. |
| **All screens** | Click to capture every monitor in one image, laid out as they are arranged; gaps between monitors are transparent. |

After selecting, a toolbar appears:

- **✓ or Enter** copies the selection to the clipboard.
- **✕, Esc, or right click** cancels.
- **PrintScreen again** while the overlay is open refreshes the frozen image and keeps your selection.

- **Left click on the tray icon** does the same as PrintScreen.
- **Right click on the tray icon** opens the menu: *Take screenshot*, *Also save to file* (also save a PNG), *Quit*.
- **Win+PrtSc and Alt+PrtSc** keep their normal Windows behavior.

## Build

Developed in WSL2 and cross-compiled to Windows with the GNU toolchain (`mingw-w64` must be installed). The Rust toolchain and target come from `rust-toolchain.toml`.

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The executable is `target/x86_64-pc-windows-gnu/release/screenxoter.exe`.

Tests:

```sh
cargo test -p screenxoter_editor                       # portable editor, runs on Linux
cargo test --workspace --target x86_64-pc-windows-gnu  # everything, runs on Windows via WSL interop
```

## Files

| What | Where |
|---|---|
| Settings | `%APPDATA%\screenxoter\config.txt` |
| Log | `%APPDATA%\screenxoter\screenxoter.log` |
| Saved screenshots | `Pictures\Screenshots\screenxoter-YYYY-MM-DD_HH-MM-SS.png` |

## Troubleshooting

**Snipping Tool opens together with screenxoter.** Windows 11 opens Snipping Tool on PrintScreen by default, and a keyboard hook can't stop it. When screenxoter detects this it offers to turn that option off for you (you can also use *Fix PrintScreen conflict…* in the tray menu). To do it by hand, turn off *Use the Print screen key to open screen capture* in Settings > Accessibility > Keyboard.

**Nothing happens on PrintScreen.** Check the log file above. Only one screenxoter runs at a time; a second one exits immediately.
