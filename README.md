# screenxoter

A screenshot tool for Windows that lives in the system tray.

Press **PrintScreen**: the screen freezes under a dimmed overlay. Drag to select an area, release, and the selection goes to the clipboard. Esc or right click cancels.

- **Left click on the tray icon** does the same as PrintScreen.
- **Right click on the tray icon** opens the menu: *Tirar print*, *Também salvar em arquivo* (also save a PNG), *Sair*.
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

**Snipping Tool opens together with screenxoter.** Turn off *Use the Print screen key to open screen capture* in Windows Settings > Accessibility > Keyboard.

**Nothing happens on PrintScreen.** Check the log file above. Only one screenxoter runs at a time; a second one exits immediately.
