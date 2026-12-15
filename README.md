# printaí

A screenshot tool for Windows that lives in the system tray.

Press **PrintScreen**: the screen freezes under a dimmed overlay. Pick a mode in the bar at the top (or press **1**, **2**, **3**); the last mode used is remembered.

| Mode | How to select |
|---|---|
| **Area** | Drag a rectangle. Drag again to replace it. |
| **Screen** | Click a monitor to capture all of it. |
| **All screens** | Click to capture every monitor in one image, laid out as they are arranged; gaps between monitors are transparent. |

After selecting, an editing bar appears next to the selection:

| Button | Shortcut | What it does |
|---|---|---|
| Move | **V** | Drag a drawing to move it, or drag elsewhere to move the selection (drawings come along). Click a line or arrow to get its handles: drag an end to reposition it (**Shift** snaps to 45°), drag the middle one to curve it. Double-click a rectangle, ellipse, line or arrow to write text in its middle (lines and arrows break around it), or double-click text to edit it. |
| Rectangle, Ellipse, Line, Arrow, Pen | **R**, **E**, **L**, **A**, **P** | Draw over the selection; hold **Shift** for squares, circles and straight (45°) lines and arrows |
| Text | **T** | Click and type (Enter for a new line, Esc or click elsewhere to finish); size follows the width. Click existing text to edit it. |
| Color, Width | | Pick the color and stroke width for new drawings |
| Undo, Redo | **Ctrl+Z**, **Ctrl+Y** / **Ctrl+Shift+Z** | Step through the drawings |
| Cancel | **Esc**, right click | Close without copying |
| Save | **Ctrl+S** | Save a PNG to `Pictures\Screenshots` or the folder set in Settings (**Ctrl+Shift+S** asks where) |
| Copy | **Enter**, **Ctrl+C** | Copy to the clipboard |

A selection can span monitors. **PrintScreen again** while the overlay is open refreshes the frozen image and keeps your selection.

- **Left click on the tray icon** does the same as PrintScreen.
- **Right click on the tray icon** opens the menu: *Take screenshot*, *Settings…*, *Quit*.
- **Win+PrtSc and Alt+PrtSc** keep their normal Windows behavior.

### Settings

*Settings…* in the tray menu opens the settings window. Changes apply right away.

| Section | What you can change |
|---|---|
| General | Start with Windows; fix the PrintScreen conflict with Snipping Tool |
| Capture | The mode a capture opens in (or the last one used); the hints at the bottom of the screen |
| Drawing | The color and width drawings start with, and whether the last ones used are remembered |
| Saving | The folder Save writes to; whether Save also copies to the clipboard |

*Start with Windows* adds a `printai` entry pointing at the running `printai.exe` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (and removes it when turned off), so keep the executable in a permanent folder.

## Build

Developed in WSL2 and cross-compiled to Windows with the GNU toolchain (`mingw-w64` must be installed). The Rust toolchain and target come from `rust-toolchain.toml`.

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The executable is `target/x86_64-pc-windows-gnu/release/printai.exe`.

Tests:

```sh
cargo test -p printai_editor                       # portable editor, runs on Linux
cargo test --workspace --target x86_64-pc-windows-gnu  # everything, runs on Windows via WSL interop
```

## Icon

The app icon is drawn in SVG under `assets/icon/`: `printai.svg` (32 px and up), `printai-small.svg` (20–24 px) and `printai-16.svg` (16 px, fitted to the pixel grid). After changing them, regenerate the multi-size `printai.ico` that gets embedded into the executable:

```sh
cargo run -p printai-icon                 # writes assets/icon/printai.ico
cargo run -p printai-icon -- preview.png  # also writes a preview sheet
```

## Files

| What | Where |
|---|---|
| Settings | `%APPDATA%\printai\config.txt` (brought over from `%APPDATA%\screenxoter` the first time, from when the app was called screenxoter) |
| Log | `%APPDATA%\printai\printai.log` |
| Saved screenshots | `Pictures\Screenshots\printai-YYYY-MM-DD_HH-MM-SS.png`, or the folder chosen in Settings |

## Troubleshooting

**Snipping Tool opens together with printaí.** Windows 11 opens Snipping Tool on PrintScreen by default, and a keyboard hook can't stop it. When printaí detects this it offers to turn that option off for you (you can also use *Fix PrintScreen conflict…* in the tray menu, or *Fix it* in Settings > General). To do it by hand, turn off *Use the Print screen key to open screen capture* in Settings > Accessibility > Keyboard.

**Nothing happens on PrintScreen.** Check the log file above. Only one printaí runs at a time; a second one exits immediately.

## Credits

Text drawings use [Inter](https://rsms.me/inter/) SemiBold by The Inter Project Authors, under the SIL Open Font License 1.1 (`crates/editor/assets/Inter-LICENSE.txt`).
