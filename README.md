# Mojito

Mojito is a macOS and Windows shortcut app built around one idea: the Caps Lock key becomes the core of machine control, so you accomplish tasks with less finger movement.

> **Status:** early-stage, actively developed. macOS 15.0+ and Windows 10/11.

## How it works

A **tap** of Caps Lock sends `Escape`. **Holding** it turns Caps Lock into a Meta key that combines with other keys:

| Shortcut | Action |
| --- | --- |
| Meta + `H` / `J` / `K` / `L` | Arrow keys |
| Meta + `I` | Backspace |
| Meta + `Enter` | Cycle between your two most recent input sources |
| Meta + `E` | Open the app-switching overlay |

Shortcuts are matched by **physical key position**, so they stay consistent no matter what keyboard layout or input language is active.

On Windows the same rules apply. Alt+Tab and Win+Tab open the Mojito switcher instead of the system one (Alt is the Cmd-equivalent chord modifier); Ctrl+Alt+Tab still reaches the Windows task view.

## App switching

Meta + `E` opens an overlay for switching apps:

- Configure which apps appear in the overlay via Mojito's settings.
- Each app is selected with an assigned label key.
- Pressing `E` again while holding Meta + `E` switches to a live list of currently open apps, each auto-assigned a label key. The layout prioritizes easy-to-reach keys, inspired by the Colemak-DH layout.

Switching brings the correct window into focus, even across workspaces.

## Building from source

Requirements:

- Rust (the workspace uses edition 2024, so Rust 1.85+)
- macOS 15.0+ (Accessibility permission for the built app: it watches Caps Lock, synthesizes keys, and brings windows forward) or Windows 10/11 (no permission prompt; the low-level keyboard hook needs no grant)

```sh
cargo build --release          # build the binary for the current OS
scripts/build-app.sh           # macOS: assemble target/app/Mojito.app (ad-hoc signed)
```

On Windows the release binary is `target\release\mojito.exe`; run it directly or add it to `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` through the tray menu's **Start at Login** item. Settings live in `%APPDATA%\Mojito\settings.json`.

`scripts/build-app.sh` bundles the release binary into `Mojito.app` before first launch so the Accessibility grant attaches to the bundle identity (`com.mojito.app`) and survives rebuilds. If a codesigning identity named `Mojito Dev` exists in your keychain, it is used instead of ad-hoc signing — a stable identity keeps the grant valid across rebuilds.

For lint and tests:

```sh
scripts/check                  # macOS/Linux shell: fmt + clippy (mojito) + tests (mojito-core)
scripts/check.ps1              # Windows: the same for mojito-windows
```

## Windows notes

- The main process is plain Win32: a hidden message window, a notification-area icon, and one borderless GDI switcher window that exists hidden. No UI framework is initialized while idle, so the footprint stays small; the settings window is rune in a child process and returns its GPU memory on close.
- Caps Lock is consumed by a `WH_KEYBOARD_LL` hook, so there is no registry remap, no reboot, and quitting the app restores normal Caps Lock behavior. The hook also owns Alt+Tab while the switcher trigger allows it.
- Key hints follow the active Windows layout, or the built-in **Colemak-DH** table when the layout is implemented by firmware or a remapper. Installed layouts are selectable in Settings → Behavior → Key hints.
- App icons are extracted at 64 px and painted with halftone downscaling, so they stay sharp on high-DPI displays.
- `crates/mojito/build.rs` embeds `app/mojito.ico` and Windows version metadata into the executable. Regenerate the icon from the source art with `scripts/make-ico.ps1`.
- Live-list order is `EnumWindows` z-order grouped by process; switching resolves the process by executable path, restores minimized windows, and uses the `AttachThreadInput` foreground workaround when needed.
- The settings catalog is the union of running apps and executables registered under `App Paths`; the executable path is the app's identity.

## Project layout

- `crates/mojito` — the app binary: settings UI, platform dispatch, login item
- `crates/mojito-core` — the key engine: config, tables, tap/meta state machine (pure, tested)
- `crates/mojito-macos` — macOS integration: event taps, HID filtering, key synthesis, input sources, status item
- `crates/mojito-windows` — Windows integration: low-level keyboard hook, `SendInput`, app index/switching, native switcher, tray icon
- `vendor/rune` — vendored copy of [Rune](https://github.com/anomalyco/rune), the settings UI framework (see `vendor/rune/README-mojito.md` for what was changed)

## License

Mojito is MIT-licensed — see [LICENSE](LICENSE).

The vendored Rune framework in `vendor/rune` is MIT-licensed by its author (see `vendor/rune/LICENSE`). Bundled fonts (Inter, IBM Plex Mono) ship with their own licenses in `vendor/rune/themes/opencode/assets/fonts/`.
