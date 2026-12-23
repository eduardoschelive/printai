<p align="center">
  <img src="assets/icon/printai.svg" width="112" alt="printaí icon">
</p>

<h1 align="center">printaí</h1>

<p align="center">
  A small screenshot tool for Windows.<br>
  Press PrintScreen, grab a piece of the screen, scribble on it, paste it somewhere.
</p>

<p align="center">
  <a href="#what-it-does">What it does</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#settings">Settings</a> ·
  <a href="#install">Install</a> ·
  <a href="#building">Building</a>
</p>

<p align="center">
  <img src="assets/readme/capture.png" alt="printaí's capture overlay: an area selected over an app, with three numbered steps, a red box, and the editing bar under the selection">
</p>

I wanted something that opens the instant I hit PrintScreen, lets me draw an arrow or a box without opening another app, and then gets out of the way. So I wrote my own. It sits in the tray, takes over the PrintScreen key, and that's about it.

The name is a Brazilian thing: "printa aí" is roughly "screenshot that".

## What it does

Press **PrintScreen** and the screen freezes under a dim overlay. From there:

- **Pick what to capture.** A bar at the top switches between *Area* (drag a rectangle), *Screen* (click a monitor) and *All screens* (everything, laid out like your monitors are). Keys **1**, **2** and **3** do the same, and a magnifier by the cursor helps you land on the exact pixel.
- **Draw on it.** Rectangles, ellipses, lines, arrows, a pen, text, and numbered steps: each click places the next number and lets you type what it's about, which is handy for "do this, then this" pictures. Hold **Shift** for squares, circles and straight lines. Lines and arrows bend when you drag their middle handle.
- **Fix it up.** Double-click any text to edit it, or any other shape to write in the middle of it, whatever tool you have. Things you can edit get an outline and a hint when you point at them. Click a drawing with the move tool and **Delete** takes it away; **Ctrl+Z** brings it back.
- **Copy or save.** **Enter** copies to the clipboard by default (or saves, or both: your call), **Ctrl+C** always copies. **Ctrl+S** saves a PNG or JPG, **Ctrl+Shift+S** asks where.
- **Or record it.** **Record** (**Ctrl+R**) records the area instead. Only its red frame and the bar stay on screen: everything else is live and takes your clicks, the area too with the move tool, and anything you draw shows up in the recording as you draw it, cursor included. Record again (or PrintScreen) pauses and resumes; Save or Copy, paused or not, ends it as a GIF when it's short and an MP4 when it's long; the **GIF | MP4** switch at the start of the bar shows which it will be, and a click picks the other one for this recording. Copy puts the file on the clipboard, ready to paste into a chat.

  <img src="assets/readme/recording.png" width="560" alt="The editing bar while recording: the GIF | MP4 switch first, and the Record button, now a pause button on a soft red">

### Colors

<img src="assets/readme/color-picker.png" width="420" align="right" alt="The color popover open on the editing bar, with the color picker, a hex field and the recent colors">

The color popover has your palette, and the button at its end holds one color of your own: it opens a picker right there, with a hex field and the last colors you made. The width popover works the same way, with a slider.

The palette itself is yours too: *Settings > Colors* changes, adds and removes colors (up to 24, with a heads-up past 12, when the popover starts to get wide).

Everything you pick sticks around for next time.

<br clear="right">

### A few other things that turned out to matter

- Selections can cross monitors, and you can move them around after drawing.
- Pressing PrintScreen again while the overlay is open grabs a fresh image and keeps your selection.
- It remembers your last color, width and capture mode.
- Once a copy or save is really done, a small note at the bottom of the screen says so (or says it failed). Click a saved one to see the file in its folder.
- From the tray, a capture can wait a few seconds first, to catch menus that close when you press a key.
- Win+PrtSc and Alt+PrtSc are left alone, so the Windows ones still work.
- It's light: at rest it holds under 10 MB of memory and uses no CPU, and it draws everything on the CPU, so there is no graphics driver in it and it works without a GPU too (virtual machines, Remote Desktop).

## Shortcuts

These are the defaults. Each one can be changed in Settings, next to what it does: the tools' keys in *Toolbar*, the mode keys in *Capture*, Delete in *Drawing*, and save and copy in *Saving*. Enter and Esc stay put.

| Key | What it does |
|---|---|
| **1**, **2**, **3** | Area, Screen, All screens |
| **V** | Move tool: drag drawings, or drag the selection itself |
| **R**, **E**, **L**, **A**, **P**, **T**, **S** | Rectangle, ellipse, line, arrow, pen, text, step |
| **Shift** while drawing | Squares, circles, 45° lines |
| **Ctrl+Z** / **Ctrl+Y** | Undo / redo |
| **Delete** | Delete the drawing picked with the move tool |
| **Enter** | Copy and close (or what you set it to) |
| **Ctrl+C** | Copy and close |
| **Ctrl+S** / **Ctrl+Shift+S** | Save / save as |
| **Ctrl+R** | Record the area; again to pause and resume |
| **Esc**, right click | Cancel |

## Settings

<img src="assets/readme/tray-menu.png" width="174" align="right" alt="printaí's tray menu: Take screenshot, Settings, Quit">

Right click the tray icon and pick *Settings…*. Changes apply right away, there's no save button.

- **General**: start with Windows, and the PrintScreen conflict with Snipping Tool (see below).
- **Capture**: the mode it opens in, what Enter does, a delay for captures from the tray, the hints, the magnifier and the mode keys.
- **Drawing**: the default color and width, whether the last ones you used become the new default, and the Delete key.
- **Toolbar**: which buttons the editing bar shows, in what order (drag them), their keys (click one and press the new keys), and the tool a capture starts with.
- **Colors**: the palette.
- **Saving**: the folder, PNG or JPG, the file name (`{date}` and `{time}` fill in), whether saving also copies, and the save and copy keys.
- **Recording**: GIF, MP4 or Auto (GIF up to 5, 10, 15 or 30 seconds, MP4 beyond), and the Record key.

<p align="center">
  <img src="assets/readme/settings-toolbar.png" width="49%" alt="Settings, Toolbar: the editing bar's buttons in a list, each with a switch, a shortcut and a 'starts with' choice">
  <img src="assets/readme/settings-colors.png" width="49%" alt="Settings, Colors: the palette as a grid of tiles with an add tile">
</p>

If you turn on *Start with Windows*, printaí adds its own entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` pointing at wherever the `.exe` is right now. So put it somewhere permanent first.

## Install

Download `printai-setup-<version>.exe` from the [latest release](https://github.com/eduardoschelive/printai/releases/latest) and run it (or build it yourself, see below). Windows may warn that it doesn't know the publisher, since the installer isn't signed: *More info > Run anyway*. It installs for your user only, no admin rights, into `%LOCALAPPDATA%\Programs\printai`, and:

- adds printaí to the Start menu and the desktop; both open *Settings*, even when printaí is already running in the tray;
- turns on *Start with Windows* (switch it off in *Settings > General*);
- opens printaí on *Settings* when it finishes;
- lists it under *Windows Settings > Apps*, where you uninstall it. Uninstalling leaves your settings and screenshots alone.

Running the setup again over an installed printaí closes it and puts the new one in place.

Don't point *Start with Windows* at an exe inside WSL (`\\wsl.localhost\...`): Windows treats it as a network file and asks for permission at every sign-in.

### The Snipping Tool thing

On Windows 11, PrintScreen opens Snipping Tool by default, and an app can't block that from a keyboard hook. The first time printaí notices, it asks whether it should turn that option off for you. You can also do it later from the tray menu, from *Settings > General*, or by hand in *Windows Settings > Accessibility > Keyboard > Use the Print screen key to open screen capture*.

## Building

I work in WSL2 and cross-compile to Windows with the GNU toolchain, so you need `mingw-w64` installed. The Rust version and target are pinned in `rust-toolchain.toml`, so `rustup` picks them up on its own.

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The exe ends up in `target/x86_64-pc-windows-gnu/release/printai.exe`. The installer is built with [NSIS](https://nsis.sourceforge.io/) (`sudo apt install nsis`):

```sh
installer/build.sh    # target/installer/printai-setup-<version>.exe
```

Tests:

```sh
cargo test -p printai_editor                           # the editor, runs anywhere
cargo test --workspace --target x86_64-pc-windows-gnu  # everything, needs Windows (WSL interop works)
```

### How the code is laid out

- `crates/editor` is everything you see: the overlay, selection, drawings, the settings screen, the tray menu and the image export. It's built on egui and winit and doesn't touch any Windows API, so it builds and tests on Linux.
- `src/` is the app itself, and `src/platform/` holds the Windows-specific parts: the keyboard hook, tray, screen capture, clipboard and registry.
- `tools/icon` regenerates `assets/icon/printai.ico` from the SVGs next to it (`cargo run -p printai-icon`).
- `tools/shots` draws the pictures in this README (`cargo run -p printai-shots --release`). They aren't screenshots: it runs the real UI code headless over a made-up desktop and paints egui's output on the CPU, so they stay in step with the app.

## Where things are

| What | Where |
|---|---|
| printaí itself | `%LOCALAPPDATA%\Programs\printai` |
| Settings | `%APPDATA%\printai\config.txt` |
| Log | `%APPDATA%\printai\printai.log` (*Settings > About* opens the folder) |
| Screenshots | `Pictures\Screenshots`, unless you picked another folder |

If PrintScreen does nothing, the log is the first place to look. Only one copy runs at a time: a second one quits, after asking the first to open *Settings* when it was started from a shortcut.

## License

Made by [Eduardo Guiraldelli Schelive](https://github.com/eduardoschelive). MIT, see [LICENSE](LICENSE).

Text drawings use [Inter](https://rsms.me/inter/) SemiBold by The Inter Project Authors, under the SIL Open Font License 1.1 (`crates/editor/assets/Inter-LICENSE.txt`).
