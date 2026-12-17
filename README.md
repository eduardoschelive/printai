<p align="center">
  <img src="assets/icon/printai.svg" width="96" alt="printaí icon">
</p>

<h1 align="center">printaí</h1>

<p align="center">A small screenshot tool for Windows. Press PrintScreen, grab a piece of the screen, scribble on it, paste it somewhere.</p>

---

I wanted something that opens the instant I hit PrintScreen, lets me draw an arrow or a box without opening another app, and then gets out of the way. So I wrote my own. It sits in the tray, takes over the PrintScreen key, and that's about it.

The name is a Brazilian thing: "printa aí" is roughly "screenshot that".

## What it does

Press **PrintScreen** and the screen freezes under a dim overlay. From there:

- **Pick what to capture.** A bar at the top switches between *Area* (drag a rectangle), *Screen* (click a monitor) and *All screens* (everything, laid out like your monitors are). Keys **1**, **2** and **3** do the same.
- **Draw on it.** Rectangles, ellipses, lines, arrows, a pen, text and numbered steps (each click places the next number and lets you type what it's about). Hold **Shift** for squares, circles and straight lines. Lines and arrows bend when you drag their middle handle. Double-clicking text edits it, and double-clicking any other shape lets you write in the middle of it, whatever tool you have. Click a drawing with the move tool and **Delete** takes it away.
- **Arrange the bar.** *Settings > Toolbar* shows, hides and reorders its buttons, and picks the tool a capture starts with.
- **Make the colors yours.** The colors on offer are yours to arrange in *Settings > Colors*: change, add or remove them (up to 24). Besides them and the 3 widths, the button at the end of each popover holds one color and one width of your own: it opens a color picker (with a hex field and your recent colors) or a width slider right there. They stick around for next time.
- **Copy or save.** **Enter** copies to the clipboard by default (or saves, or both: your call in Settings), **Ctrl+C** always copies. **Ctrl+S** saves a PNG or JPG, **Ctrl+Shift+S** asks where.

A few other things that turned out to matter:

- Selections can cross monitors, and you can move them around after drawing.
- Pressing PrintScreen again while the overlay is open grabs a fresh image and keeps your selection.
- It remembers your last color, width and capture mode.
- A magnifier by the cursor helps you land on the exact pixel while picking an area.
- From the tray, a capture can wait a few seconds first, to catch menus that close when you press a key.
- Win+PrtSc and Alt+PrtSc are left alone, so the Windows ones still work.

### Shortcuts

These are the defaults; *Settings > Shortcuts* changes any of them (Enter and Esc stay put).

| Key | What it does |
|---|---|
| **V** | Move tool: drag drawings, or drag the selection itself |
| **R**, **E**, **L**, **A**, **P**, **T**, **S** | Rectangle, ellipse, line, arrow, pen, text, step |
| **Shift** while drawing | Squares, circles, 45° lines |
| **1**, **2**, **3** | Area, Screen, All screens |
| **Ctrl+Z** / **Ctrl+Y** | Undo / redo |
| **Delete** | Delete the drawing picked with the move tool |
| **Enter** | Copy and close (or what you set it to) |
| **Ctrl+C** | Copy and close |
| **Ctrl+S** / **Ctrl+Shift+S** | Save / save as |
| **Esc**, right click | Cancel |

### Settings

Right click the tray icon and pick *Settings…*. There you can make it start with Windows, choose which mode it opens in and what Enter does, set the default color and width, arrange the toolbar and the palette, pick the folder, format and file name for saved screenshots, and a couple of smaller things. Changes apply right away, there's no save button.

If you turn on *Start with Windows*, printaí adds its own entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` pointing at wherever the `.exe` is right now. So put it somewhere permanent first.

## Install

There are no releases yet, so for now you build it yourself (see below) and run `printai.exe`. There's no installer and it doesn't need one: drop the exe in a folder, run it, and it shows up in the tray.

### The Snipping Tool thing

On Windows 11, PrintScreen opens Snipping Tool by default, and an app can't block that from a keyboard hook. The first time printaí notices, it asks whether it should turn that option off for you. You can also do it later from the tray menu, from *Settings > General*, or by hand in *Windows Settings > Accessibility > Keyboard > Use the Print screen key to open screen capture*.

## Building

I work in WSL2 and cross-compile to Windows with the GNU toolchain, so you need `mingw-w64` installed. The Rust version and target are pinned in `rust-toolchain.toml`, so `rustup` picks them up on its own.

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The exe ends up in `target/x86_64-pc-windows-gnu/release/printai.exe`.

Tests:

```sh
cargo test -p printai_editor                           # the editor, runs anywhere
cargo test --workspace --target x86_64-pc-windows-gnu  # everything, needs Windows (WSL interop works)
```

### How the code is laid out

- `crates/editor` is everything you see: the overlay, selection, drawings, the settings screen and the PNG export. It's built on egui and winit and doesn't touch any Windows API, so it builds and tests on Linux.
- `src/` is the app itself, and `src/platform/` holds the Windows-specific parts: the keyboard hook, tray, screen capture, clipboard and registry.
- `tools/icon` regenerates `assets/icon/printai.ico` from the SVGs next to it (`cargo run -p printai-icon`).

## Where things are

| What | Where |
|---|---|
| Settings | `%APPDATA%\printai\config.txt` |
| Log | `%APPDATA%\printai\printai.log` |
| Screenshots | `Pictures\Screenshots`, unless you picked another folder |

If PrintScreen does nothing, the log is the first place to look. Only one copy runs at a time, so a second one just quits.

## License

Made by [Eduardo Guiraldelli Schelive](https://github.com/eduardoschelive). MIT, see [LICENSE](LICENSE).

Text drawings use [Inter](https://rsms.me/inter/) SemiBold by The Inter Project Authors, under the SIL Open Font License 1.1 (`crates/editor/assets/Inter-LICENSE.txt`).
