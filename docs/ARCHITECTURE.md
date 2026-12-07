# Mojito architecture

The synthesized design for Mojito, produced by an architect arena (three candidates, one cross-judge; provenance in the Synthesis section at the end). This document is the contract for implementation. Data shapes come first; every module below implements against them.

## Goal

Mojito turns Caps Lock into the hub of machine control so the user reaches any target with fewer finger movements. Tap Caps Lock sends Esc. Holding it engages a meta layer: meta+h/j/k/l are arrow keys, meta+i is backspace, meta+enter toggles between the two most recent input languages, and meta+e or Cmd+Tab opens the app switcher (the `switcher_trigger` setting picks either or both; with Cmd+Tab on, macOS's own Cmd+Tab and Cmd+Shift+Tab are turned off while Mojito runs). Bindings are physical key positions and hold under any layout or input language. The switcher lists user-pinned apps with user-assigned trigger keys; pressing e or tab toggles to open apps with auto-assigned easy-reach labels (Colemak-DH ergonomics). Switching changes the window, not just the app. A settings window manages pinned apps and keys. macOS 15+ first, Rust, an AppKit switcher and a Slint settings window, resource budget: about zero idle CPU, an instant overlay, and a footprint near 10 MB idle that stays under 15 MB while the switcher shows.

## Shape in one paragraph

Two threads. The tap thread owns three CGEventTaps (one filter per public tap point: HID head, session, annotated session), a health timer, and the entire decision engine, which runs inline in the tap callback as a pure state machine. The main thread runs a plain `NSApplication` (switcher panel, status item), NSWorkspace observers, and all AX/TIS/AppKit work drained from a job queue; the tap thread wakes it with `DispatchQueue::main().exec_async`. The settings window is Slint in a separate short-lived process. The engine never blocks and never touches AppKit; the UI never parses a keystroke. Shared state flows one way through lock-free snapshots (`ArcSwap<Config>`, `ArcSwap<AppIndex>`), and the only engine-to-UI vocabulary is two message enums.

```
tap thread                              main thread
┌─────────────────────────────┐   UiMsg  ┌──────────────────────────────┐
│ HID tap (filter, head)      │ ───────► │ NSApplication (pump on wake) │
│ session tap (filter)        │          │  ├ switcher panel (AppKit)   │
│ annotated-session tap (fil- │          │  ├ settings (child process)  │
│   ter, last public point)   │          │  ├ NSStatusItem              │
│        │                    │   Job    │  ├ NSWorkspace observers ─┐  │
│   Engine::on_event (pure)   │ ───────► │  ├ TIS / AX / activate    │  │
│        │  Synth posts inline│          │  └ (dedupe: same event    │  │
│        ▼                    │          │     seen by every tap)    │  │
│  ArcSwap<Config> (read)     │ ◄─── publishes ArcSwap<AppIndex> ───┘
└─────────────────────────────┘
```

## Crates

| crate | owns | depends on |
|---|---|---|
| `mojito-core` | Pure domain: key newtypes, engine state machine, binding tables, label assignment, config model and JSON parsing, overlay placement math, glyph table, and the lifecycle rules (startup, Accessibility grant wait, Caps remap sync, native Cmd+Tab) behind the `lifecycle::Host` and `lifecycle::Remap` traits. No macOS, no UI framework, no I/O. Everything here runs in `cargo test` on any OS. | serde, arc-swap |
| `mojito-macos` | All macOS contact: taps, synthesis, hidutil remap, app index, switching, TIS, permissions, status item, layout glyphs, the switcher panel, app icons. `cfg(target_os = "macos")`. | core, objc2, objc2-foundation, objc2-app-kit, objc2-quartz-core |
| `mojito-windows` | All Windows contact: low-level keyboard hook, `SendInput`, app index, switching, input-language toggle, the native switcher popup, notification-area icon, hidden hub window. `cfg(windows)`. | core, windows-sys |
| `mojito-settings` | The settings window: `.slint` markup in `ui/`, a pure `Draft` model of the edited settings, and a `Host` trait that is the only platform boundary. `platform.rs` holds every `cfg` and implements `Host` over the platform crate; tests drive the window headless with a fake host. | core, platform crate, slint |
| `mojito` (bin) | Wiring only: the main-thread pump from `UiMsg`/`Job` to the switcher and jobs, the `lifecycle::Host` implementation over the platform crate, the `mojito settings` verb that runs `mojito-settings` in a child process, packaging entry. No objc2 imports; NSApplication, main-queue dispatch, app icons and the installed-app scan live in the platform crate. | core, settings, platform crate |

Dependency direction: `mojito → {mojito-macos, mojito-core}`; `mojito-macos → mojito-core`; `mojito-core → nothing`. `UiMsg` and `Job` are the only engine/UI crossings. `ModifierFlags` carries core-owned bits; `mojito-macos::keyboard::modifiers` translates CGEventFlags into them at the tap and back at synthesis, dropping every non-modifier bit. No CoreGraphics or AX type, and no hidutil or control-keycode constant, appears outside `mojito-macos`.

`PhysicalKey` uses Apple virtual keycodes as Mojito's canonical key numbering on every platform. It is an encoding, not a dependency: macOS delivers it natively, and a future backend translates its own scancodes into it at its tap. Saved configs stay valid across platforms. `META` is the canonical key that engages the meta layer; on macOS the hidutil remap makes Caps Lock arrive as F18, which is that key.

## Constants (verified, load-bearing)

From the macOS SDK `HIToolbox/Events.h` and the USB HID usage tables. The golden test in `mojito-macos::keyboard::caps` pins the cross-space pair; the arena's three candidates each had F18 wrong.

```rust
// mojito-core::key
/// Apple virtual keycode = physical position, layout-independent.
pub struct PhysicalKey(u16);
pub const META:     PhysicalKey = PhysicalKey(0x4F); // kVK_F18 = 79 (SDK Events.h)

// mojito-macos::keyboard::caps
/// HID usage in the keyboard page (hidutil world). A different numbering
/// space from PhysicalKey; the newtypes make a mix-up not compile.
pub struct HidUsage(u64);
pub const CAPS_USAGE: HidUsage   = HidUsage(0x700000039);
pub const F18_USAGE:  HidUsage   = HidUsage(0x70000006D); // 30064771181, TN2450 encoding

// mojito-macos::keyboard::synth
pub(crate) const CONTROL:        PhysicalKey = PhysicalKey(0x44); // unassigned control keycode
pub(crate) const CONTROL_RELOAD: PhysicalKey = PhysicalKey(0x46);

// Positions the engine and labels key off (virtual keycodes):
// h=0x04 j=0x26 k=0x28 l=0x25 i=0x22 m=0x2E esc=0x35 return=0x24
// backspace kVK_Delete=0x33; arrows Left=0x7B Right=0x7C Down=0x7D Up=0x7E
```

## Core types

```rust
pub struct RawKey { pub key: PhysicalKey, pub down: bool, pub repeat: bool,
                    pub flags: ModifierFlags, pub t: Mono } // t = monotonic at callback entry

/// The engine's whole output. Pass/Swallow decide the event's fate; the rest execute.
pub enum Action {
    Pass,                       // hand the event to macOS untouched
    Swallow,                    // return NULL from the tap
    Synth(SynthKey),            // post a marked event at kCGHIDEventTap, inline
    Ui(UiMsg),                  // engine -> overlay, via channel + waker
    Job(Job),                   // engine -> main thread, via channel + waker
}
/// Down and up are explicit. `flags` carries the triggering event's real modifier
/// flags, so meta+shift+h synthesizes shift+Left (selection preserved).
pub struct SynthKey { pub key: PhysicalKey, pub down: bool, pub flags: ModifierFlags }

pub struct Engine {
    phase: Phase,
    config: ArcSwap<Config>,     // swapped by settings save; version-checked
    tables: Tables,              // rebuilt lazily when config.version changes
    index:  ArcSwap<AppIndex>,   // published by main thread
    route:  [Route; 256],        // per-hold decision memory: down decides, up obeys
    memory: LabelMemory,         // sticky labels, merged to disk (see labels)
    ui: Sender<UiMsg>, jobs: Sender<Job>,
}

/// One META press lifecycle. Meta engages eagerly on META down (no threshold lag);
/// Esc is decided at release; no run-loop timers exist anywhere in the engine.
enum Phase {
    Idle,
    Armed { down_at: Mono, used: bool },
    /// Meta layer active, overlay hidden: bound chords route, unbound keys
    /// stay silent. `committed` makes the rest of the hold inert after a
    /// switch so leftover autorepeats never type into the app we landed on.
    Held { committed: bool },
    /// The switcher is visible and survives meta release; while it shows,
    /// every bare key is ours. META may be up or down.
    Overlay { overlay: OverlayPhase, committed: bool },
}
enum OverlayPhase { Hidden, Pinned, Live(Arc<[LiveRow]>) }
```
An engine field `meta_down` tracks whether META is physically down, because commit and cancel land differently: with meta still held they return to the chord layer (inert when committed), without it they return to transparent Idle.
enum Route { Undecided, Pass, Swallow }

/// Invariants of Engine::on_event (pure; no I/O; never blocks; O(1) per event):
/// - META is always swallowed. Real caps behavior can never leak (the hidutil
///   remap guarantees macOS never sees a Caps Lock event at all).
/// - Any key event during the hold (including passed modifier chords) sets
///   `used = true`, which kills the Esc-on-release. A bare modifier press
///   (flagsChanged) is invisible to the key tap and does not count.
/// - Keys with CMD/CTRL/OPT flags pass through untouched (cmd+tab survives a
///   meta hold); their down-route is remembered so the up passes too.
/// - SHIFT-only chords are honored: meta+shift+h synthesizes shift+Left.
/// - Autorepeat of a routed key re-synthesizes (held h = held Left).
/// - An event identical to the previous one (same key, direction, timestamp)
///   repeats the previous decision with no side effects: the three filter
///   taps each see one hardware event, and only the first delivery may act.
/// - Any reset (tap invalidated, sleep, health-timer fire) returns to Idle,
///   clears `route`, and hides the overlay.
pub fn on_event(&mut self, ev: RawKey) -> Vec<Action>;
```

### Binding tables

The whole domain is two 128-slot tables built by one pure function; no runtime branching decides what a key means.

```rust
pub struct Tables { hidden: [Option<Chord>; 128], pinned: [Option<Chord>; 128] }
pub enum Chord {
    Synth(PhysicalKey),  // arrows/backspace; flags ride along
    ToggleInput,         // fresh presses only, autorepeat ignored
    OpenPinned,          // meta+e, when switcher_trigger allows it
    ToggleMode,          // e or tab, both directions
    TriggerPin(u16),     // index into Config::pinned
    Cancel,              // esc inside the overlay
}
// hidden[m]: h/j/k/l -> Synth(arrows), i -> Synth(backspace), enter -> ToggleInput,
//            e -> OpenPinned, everything else None (pass iff flags has
//            CMD/CTRL/OPT, else swallow).
// pinned[m]: user trigger keys -> TriggerPin, e and tab -> ToggleMode, esc -> Cancel.
// Live labels are not a chord: the engine matches the key against the frozen
// live rows before consulting the pinned table.
//            Labels are never in pinned[m]; live labels come from the frozen live rows.
```

### Live model and labels

```rust
/// The rows are frozen when Live is entered and never mutated during the
/// hold, so labels cannot reshuffle under the user's fingers.
pub struct LiveRow { pub pid: i32, pub bundle: Option<String>, pub name: String,
                     pub windows: u8, pub label: Option<PhysicalKey> }
```

Label priority encodes the Colemak-DH ergonomics (grounded against colemakmods.github.io/mod-dh): the ten easiest keys are the eight outer home-row positions plus the two bottom-row index-curl positions where the mod places D and H; the center columns (qwerty G/H positions) are the positions the mod exists to demote, so they rank below the strong top-row keys. Order within a tier is a product knob; tests pin tier membership and determinism, not intra-tier order.

```rust
/// QWERTY-position virtual keycodes, best reach first. First ten = the
/// Colemak-DH "ten easiest keys" (home row outer eight + bottom index curl).
pub const LABEL_PRIORITY: [PhysicalKey; 26] = [
    /* home L index->pinky */ F, D, S, A,
    /* home R index->pinky */ J, K, L, SEMICOLON,
    /* bottom index curl   */ V, M,
    /* top strong          */ T, Y, U, R, I,
    /* home center (demoted)*/ G, H,
    /* bottom neighbors    */ B, N,
    /* bottom left         */ C, X, Z,
    /* top pinky/ring      */ Q, W, O, P,
];
```

Assignment is deterministic and injective: walk `LABEL_PRIORITY`, which holds no `RESERVED` key, skipping every user-pinned trigger key; hand keys to rows in NSWorkspace recency order; then apply sticky memory (an app keeps its last label when that key is free this activation). Rows beyond the pool render unlabeled and are unreachable by key (rare; more than ~24 open apps).

```rust
/// Keys no label or pin may ever take. Enforced in config validation AND in
/// label assignment; single source of truth.
pub const RESERVED: [PhysicalKey; 4] = [META, ESC, RETURN, E];
pub struct LabelMemory(BTreeMap<String /*bundle_id*/, PhysicalKey>);
pub fn assign_labels(rows: &[AppSlot], memory: &LabelMemory, pinned: &[PhysicalKey])
    -> Vec<LiveRow>;
```

Deliberate simplifications: no h/j/k/l cursor navigation inside the overlay (label keys are the whole selection model, per goal; nav is a fast-follow), and the frontmost app is excluded from the Live list (switching to yourself is a no-op).

### Config and persistence

```rust
pub struct Config { pub pinned: Vec<PinnedApp>, pub tap_max_ms: u16 /* 250 */,
                    pub capture_enabled: bool, pub version: u64 }
pub struct PinnedApp { pub name: String, pub bundle_id: String, pub key: PhysicalKey }
```

- File: `~/Library/Application Support/Mojito/settings.json`, serde JSON, pretty, written through a durable writer (fsync file and directory, one mutex).
- Recovery rules copied from hex (`app_settings/persistence.rs:38-179`): unknown keys ignored; an invalid field defaults in memory with a per-key warning; an unreadable file loads defaults and leaves the original untouched; before overwriting an invalid file, preserve `settings.json.unreadable-<sha256>`; duplicate trigger keys resolve first-wins with a warning; reserved keys rejected with a warning.
- Ownership: the settings window is the only writer. Save = validate at the boundary, durable write, `ArcSwap::store`. The engine reads `Config` per event and rebuilds tables when `version` changes, so edits apply on the next gesture with no restart and no file watcher (the app is the only writer).
- Uniqueness by construction is preferred where it is free: keep `Vec<PinnedApp>` for display order, and reject duplicate keys at parse and at capture.

### Bridge messages

```rust
/// Full small snapshots, not diffs; the overlay replaces state wholesale.
pub enum UiMsg {
    ShowPinned { rows: Arc<[PinnedRow]> },
    ShowLive   { rows: Arc<[LiveRow]> },
    Hide, HideFade,        // instant hide on commit, short fade on cancel
}
pub struct PinnedRow { pub key: PhysicalKey, pub name: String, pub glyph: char }

pub enum Job {
    Switch(AppRef),               // activate + AX raise, on main
    ToggleInputSource,            // TISSelectInputSource, on main (TIS is main-thread-only)
    RefreshWindowCounts,          // CGWindowList counts into AppIndex, on main
    MergeLabels(LabelMemoryPatch) // sticky labels -> disk, debounced
}
pub enum AppRef { Pid(i32), Bundle(String) }
```

## Engine decision table

The whole UX in one matrix. `route[key]` makes every down decision bind its up; autorepeats follow their down.

| key (physical) | Hidden (meta held) | Pinned | Live |
|---|---|---|---|
| h/j/k/l | synth arrow (flags kept) | label or swallow | label or swallow |
| i | synth backspace | label or swallow | label or swallow |
| return | ToggleInput (fresh only) | label or swallow | label or swallow |
| e | OpenPinned (if `switcher_trigger` allows) | ToggleMode | ToggleMode |
| tab | swallow | ToggleMode | ToggleMode |
| user trigger key | (unbound: swallow) | TriggerPin -> commit | n/a |
| assigned label key | n/a | n/a | Label -> commit |
| esc | swallow | Cancel (HideFade) | Cancel (HideFade) |
| cmd+tab (shift allowed, no ctrl/opt), if `switcher_trigger` allows | OpenPinned, Cmd owned by the overlay | ToggleMode | ToggleMode |
| any key, flags CMD/CTRL/OPT | Pass (and marks used) | Pass, except CMD in an overlay Cmd+Tab drives | Pass, except CMD in an overlay Cmd+Tab drives |
| any other bare key | swallow | swallow | swallow |
| F18 up | tap within tap_max_ms and !used -> synth Esc; else nothing -> Idle | bare release of a re-press -> HideFade -> Idle; used release -> overlay stays open | overlay stays open |

Commit = `Ui(Hide)` + `Job(Switch)` + `committed = true` while meta is held, or an immediate return to transparent Idle when the overlay was already sticky. Esc cancels with `HideFade`. The overlay is sticky: releasing meta leaves it open, and while it shows the engine owns every bare key; Esc, a selection, the control keycode, or a bare second caps press (F18 re-pressed and released without using a key) closes it with `HideFade` — using any key during that second hold keeps the overlay open instead. Cmd+Tab is decided before the phase table and works from Idle too: it opens the pinned list as a sticky overlay, and pressed again flips modes; the engine cannot see Cmd's release (flagsChanged is never tapped), so a quick Cmd+Tab does not jump to the previous app the way macOS's does. `mojito-macos::shell::native_switcher` turns the native symbolic hotkeys 1 and 2 off through `CGSSetSymbolicHotKeyEnabled` only after the taps are live, restores them on terminate, SIGINT and SIGTERM, and re-syncs on every launch and config reload. Click-to-cancel reaches the engine because the UI posts an unmarked synthetic keyDown on the reserved unassigned `CONTROL` keycode, which the tap swallows and turns into a cancel.

## macOS backend

- **Taps** (`mojito-macos::keyboard::taps`): three filter taps on one CFRunLoop thread sharing one callback, one per public tap point. The HID tap sits at `kCGHIDEventTap` with head insertion: the head of the HID chain, because another app's HID-level key filter (iTerm2's hotkey window) otherwise consumes keys before any session tap sees them. The session tap sits at `kCGSessionEventTap`, head-inserted ahead of the system's own session filters (Siri, SiriNCService hold session-level key filters). The annotated-session tap sits at `kCGAnnotatedSessionEventTap`, the last public point before apps. Mask everywhere = keyDown | keyUp. An injected key (Touch-Bar-style Esc, driver-synthesized keys) can enter at any of the three points; together they cover every path a key can take to an app, and one hardware event crosses all three when passed — the engine deduplicates by event identity (key, direction, timestamp) and repeats the first decision without side effects. flagsChanged is never filtered (an active filtering tap there breaks Finder's Option menus even on pass-through). Callbacks never block: pure `on_event` inline, `Synth` posted inline, `Ui`/`Job` over unbounded channels with `try_send` plus a waker poke. A 5 s health timer re-enables taps macOS silently disabled and recreates invalidated ones (any tap's gap is a coverage interruption, so the engine resets), then injects `Reset` so the engine returns to Idle and the overlay hides. App Nap opted out on the tap thread only (`UserInitiatedAllowingIdleSystemSleep`). Readiness over a `sync_channel` with a 2 s timeout; the session and annotated taps failing to create degrades to fewer taps with a log line.
- **Synthesis** (`mojito-macos::keyboard::synth`): `CGEventCreateKeyboardEvent` + `CGEventSetFlags` + `CGEventSetIntegerValueField(kCGKeyboardEventIntegerFieldEventSourceUserData = 42, MARKER)` + `CGEventPost(kCGHIDEventTap)`. Marker `0x004D_4F4A_3154` ("MOJ1T"); the tap ignores marked events so we never intercept our own output. No chord-breaker posting: F18 is not a modifier, so no system modifier state is ever held and no app can fire a modifier hotkey on meta. The primitive stays available for a future keycode-57 fallback mode.
- **Caps remap** (`mojito-macos::keyboard::caps`): `hidutil property --get UserKeyMapping`, merge our `{src: 0x70000039, dst: 0x7000006D}` entry preserving foreign entries, `--set` (no root needed). Persist with `~/Library/LaunchAgents/com.mojito.caps.plist` (RunAtLoad, runs the same set), loaded via `launchctl bootstrap gui/$(id -u)`. Self-heal: a periodic `is_active()` check reinstalls and badges the status item if the mapping vanished (Sequoia Login-Items consent can disable the agent). Uninstall removes only our entry, matched on `Src == CAPS_USAGE` (a user may remap something else TO F18), boots out the agent, deletes the plist. Capture-off toggle restores stock Caps Lock.
- **App index** (`mojito-macos::apps::index`): main thread maintains a recency ring of running regular apps from NSWorkspace activation/launch/terminate observations and publishes `ArcSwap<AppIndex>`; `Job::RefreshWindowCounts` adds CGWindowList layer-0 window counts per pid when Pinned mode opens, so they are fresh by the time the user presses e again. The count spans every Space (`kCGWindowListOptionAll` + `kCGWindowListExcludeDesktopElements`, minimized windows included): an on-screen-only count saw one app when the frontmost Space was fullscreen, which emptied the live list. Live list = regular apps with at least one window on any Space, frontmost excluded, recency order. No `kCGWindowName` reads anywhere (it demands Screen Recording permission).
- **Switching** (`mojito-macos::apps::switch`): every AX call under `AXUIElementSetMessagingTimeout(0.25)` so a hung app cannot stall the gesture. Ladder: resolve pid by bundle id (`NSRunningApplication` lookup, else `NSWorkspace.openApplication` then re-resolve) -> `unhide()` if hidden -> `activate()` -> pick window via AX (`kAXFocusedWindowAttribute` -> `kAXMainWindowAttribute` -> windows[0] -> none) -> `kAXRaiseAction`. AXRaise runs even when `activate()` is refused; both run unconditionally. Degradation: Accessibility denied or no raisable window -> activation-only, and the settings pane says so plainly; switching to a Space with open windows completes the move. Minimized targets: clear `kAXMinimized` before raise.
- **Input sources** (`mojito-macos::keyboard::tis`): enabled sources via `TISCreateInputSourceList(null, false)` filtered to keyboard-category and select-capable; the toggle returns to the source that was current before the most recent change (the hardware Caps Lock behavior the remap removes), with the next source in menu order standing in until history exists, via `TISSelectInputSource`, on the main thread only (overlapping TIS calls from worker threads crashed hex, release 2.1.12). The two-most-recent history is process-lifetime and observed at presses; macOS keeps no public record of it.
- **Permissions** (`mojito-macos::shell::permission`): `CGPreflightPostEventAccess()` (launch-frozen) + `AXIsProcessTrusted()` (live) both checked; prompt via `AXIsProcessTrustedWithOptions(kAXTrustedCheckOptionPrompt: YES)`; 250 ms poll starts the engine the moment the grant lands and stops once granted; still untrusted ~15 s after prompting flags the status item, and the settings pane offers a `tccutil` reset and re-prompt. The poll is a main-queue timer driven by `mojito_core::lifecycle::Lifecycle::grant_poll`, which owns these rules and their tests (`crates/mojito-core/tests/lifecycle_tests.rs`). Input Monitoring is never requested. Accessibility also grants listen-event access.
- **Status item** (`mojito-macos::shell::status_item`): `NSStatusItem` via objc2 (hex `macos_rune/status_item.rs:46-120` pattern), menu: Settings, Start at Login (SMAppService on a worker thread), Restore Caps Lock, About, Quit. Actions run on the main thread through a callback passed to `install`.
- **Layout glyphs** (`mojito-macos::keyboard::layout`): one main-thread snapshot at startup of `UCKeyTranslate` over keycodes 0..128 from `TISCopyCurrentKeyboardLayoutInputSource`, refreshed on the distributed input-source-changed notification; converts `PhysicalKey` to display glyph for badges. TIS access stays behind one mutex and never re-enters from worker threads on a miss.

## Windows backend

The same engine, config, and settings UI run on Windows behind `crates/mojito-windows`. The platform split is a target-specific dependency in the bin; `cargo build` builds only the current OS (the workspace's `default-members`).

- **Hook** (`keyboard::hook`): one `WH_KEYBOARD_LL` hook on a dedicated thread with its thread message queue as the command channel. The callback owns the engine inline and returns `1` to swallow. Scan codes, not virtual keys, translate printable positions into Apple keycodes, so saved configs and physical-position shortcuts survive a layout change. Caps Lock is swallowed and fed to the engine as `META`; capture-off passes it through, so quitting restores the key without a registry remap. Modifier state is tracked in the callback (Alt/Win -> engine CMD, AltGr -> OPT, Ctrl -> CTRL), which makes Alt+Tab a normal `opens the switcher` chord and lets system chords pass a Caps hold.
- **Synthesis** (`keyboard::synth`): `SendInput` by scan code with a private `dwExtraInfo` marker; the hook ignores marked and injected events. Real Shift/Ctrl/Alt keys remain down while the injected arrow arrives, so chords compose without synthesizing modifiers.
- **Index and switching** (`apps::index`, `apps::switch`): `EnumWindows` in z-order grouped by owning process, window counts and names from the process image path (no title-based identity), foreground from `GetForegroundWindow`. A single `EVENT_SYSTEM_FOREGROUND` hook republishes on app activation, and the engine asks for a full count refresh when the pinned overlay opens. Switching resolves pinned executable paths, restores minimized windows, and falls back to `AttachThreadInput` + `SetForegroundWindow`.
- **Key hints** (`keyboard::layout`): `MapVirtualKeyExW` with the foreground window's HKL renders each physical position's actual character; the settings picker lists installed layouts by locale and KLID. A built-in Colemak-DH table covers firmware/remapper layouts that Windows still reports as US QWERTY.
- **Icons** (`apps::icons`): `PrivateExtractIconsW` asks the executable for a 64 px source (the shell's `SHGFI_LARGEICON` is only 32 px) and GDI paints it in halftone, so the switcher stays sharp on high-DPI displays.
- **Overlay** (`shell::overlay`): a plain Win32 popup (`WS_POPUP`, tool-window, topmost, no-activate, layered) drawn with GDI and double-buffered; rounded with a window region and DWM corner preference. Rows are released on hide, so nothing renders while idle. A low-level mouse hook exists only while shown and turns an outside click into the engine's cancel path. Clicks post the row key to the hook thread, the same path as a keystroke.
- **Shell** (`shell::app`, `shell::tray`, `shell::login`, `shell::signal`): hidden hub window + message loop, `Shell_NotifyIcon` menu (Settings, Start at Login, Restore Caps Lock, Quit), `HKCU\...\Run` for login, and `FindWindow`/`WM_APP` messages for the settings process's save signal and capture toggle. Permissions are always ready; the lifecycle host exists for parity, with a `Remap` that toggles the hook's capture atomic.
- **Settings**: the same `mojito-settings` window in a child process; its `SystemHost` maps glyphs, permission, capture, reload, and activation to this crate. The catalog is running apps plus `App Paths` executables; the executable path is stored in `bundle_id`.
- **Windows vs WinUI 3**: the switcher is a native Win32 window rather than a WinUI 3 island. WinUI 3 would pull in the Windows App SDK, an XAML dispatcher and its runtime cost for one 380 px card, which contradicts the idle-memory budget. The overlay still gets native composition (window-server compositing, DWM rounding, native icon fonts) with a few hundred KB of GDI state.

## UI

- App assembly: `NSApplication` with the Accessory policy, status item and taps installed before `run()`. No GPU renderer and no Metal in the main process: on Apple GPUs the first render-command encoder in a process allocates about 92 MB of graphics footprint, which put an earlier GPU-drawn overlay at about 190 MB while shown and 30 MB after. The AppKit panel is composited by the window server and peaks near 12 MB.
- **Switcher overlay** (`mojito-macos::shell::switcher`): one borderless non-activating `NSPanel` at status-window level, joining all Spaces, created once and ordered out on hide. Each show rebuilds the card from rows (badge glyph | icon or monogram | name | live window count) inside an `NSGlassEffectView` (`NSVisualEffectView` HUD material before macOS 26), places it centered on the display under the pointer (pure math in `mojito_core::geom`), and orders it front without activating. It never takes keys: the tap owns every keystroke. Each row is a `RowView` that accepts the first click on the non-activating panel, highlights on hover, and on click posts the row's own key (pin trigger or live label), so the engine commits a click through the same path as the keystroke; a live row past the label pool has no key and is not clickable. A global mouse-down monitor, installed only while shown, posts the reserved control keycode so a click outside the card cancels. `HideFade` animates alpha and releases the card only if no newer show happened.
- App icons (`mojito-macos::apps::icons`): rendered once per bundle id into 48 px CGImages and cached, so no full NSImage representation stays alive.
- Allocator: `Info.plist` sets `LSEnvironment.MallocSpaceEfficient=1`, which cuts about 3 MB of malloc slack at launch and after shows (measured with `scripts/footprint.py`).
- **Settings window** (`mojito-settings`): Slint with its software renderer, in a `mojito settings` child process so its memory returns to the system on close. CPU rendering is the point: the earlier GPU-drawn window held about 130 MB of graphics memory and settled near 160 MB; this one settles near 50 MB. Resizable regular window, 780×560 at minimum, with a unified titlebar on macOS, opened from the status item. Every change saves at once; the footer reports the result. Panes: Apps (add from the installed-app catalog, a command palette with arrow keys and Return; assign a trigger key; remove), Behavior (switcher trigger, tap threshold, key hint layout), System (live permission state, open System Settings, stale-grant reset, remap install/restore). Trigger capture reads physical keys from winit's window events before Slint sees them: the tap engine passes bare keys through when meta is not held, so the focused settings window receives them; the row shows the glyph from the layout snapshot. Cmd/Ctrl+W and Q close the window.
- Theme: `ui/theme.slint` holds every color, radius and type size as zinc tokens that follow the system light/dark scheme, in the spirit of shadcn/ui; components in `ui/components.slint` never use color literals. Inter is bundled; icons are Lucide SVGs tinted at draw time.

## Process shape

- Threads: main (AppKit loop, observers, status item, switcher panel, all TIS/AX/activation via jobs) and tap (three taps, health timer, engine inline). Nothing else. Idle CPU about zero: run loops park, the main thread wakes only when the tap thread dispatches a pump, the permission poll stops after the grant.
- Quit discipline (hex `macos_rune.rs:498-528`): observe `NSApplicationWillTerminateNotification` before the loop runs; on quit, flip the shutdown flag, stop the taps, restore the hidutil mapping if capture is off, join the tap thread bounded, then `_exit(0)`.
- Packaging: `scripts/build-app.sh` mirrors hex's `build-app.sh`: `cargo build --release`, assemble `Mojito.app/Contents/{MacOS,Resources}`, Info.plist with `CFBundleIdentifier`, `CFBundleExecutable`, `LSUIElement=true`, `LSMinimumSystemVersion 15.0`, `NSAccessibilityUsageDescription`; ad-hoc `codesign --force --sign -`. Bundle before first run so the TCC grant attaches to the bundle id. `scripts/check` runs fmt, clippy `-D warnings`, and tests. Files stay under 800 non-test lines.

## Test and verification plan

Pure, `cargo test`, any OS (all in `mojito-core`):
- Engine golden sequences: tap -> exactly one Esc (down+up); hold+h -> Left down; held h autorepeat -> repeated Left downs, one up at release; meta+shift+h -> shift+Left; meta+enter -> ToggleInput once; meta+e -> ShowPinned; e again -> ShowLive; e again -> Pinned; label -> commit + committed-inert leftovers; release -> Hide; esc -> HideFade; cmd+tab during hold -> Pass and marks used; unbound bare key -> swallow; F18 up stale (> tap_max_ms) -> no Esc; F18 up after a passed chord -> no Esc; route memory: every up obeys its down's decision, including after release; injected Reset from any state -> Idle + Hide; duplicate event (same key, direction, timestamp) repeats the decision with no side effects.
- Tables: hidden table equals the const spec; pinned table trigger keys win; duplicate trigger keys never yield two TriggerPins; reserved keys never yield chords.
- Labels: determinism, injectivity, RESERVED skipped (e never assigned), pinned keys skipped, sticky memory honored when free and skipped when taken, priority tier membership pinned, overflow -> unlabeled.
- Keycode spaces: golden test in `mojito-macos::keyboard::caps` asserts `META = 0x4F`, `F18_USAGE = 0x7000006D`, and that the two constants differ (the trap that killed all three arena candidates).
- Config: every recovery rule; duplicate keys first-wins; reserved keys rejected; round-trip.
- Placement math: display containing a point across scaled and negative-origin displays; centered rect clamped to visible frame.

Needs a human on macOS: LED stays dark and Caps never reaches any app (TextEdit before/after); Esc tap feels instant in Terminal; arrows and backspace under QWERTY, Dvorak, and a CJK IME (physical-position proof); Finder Option menus unaffected; meta+enter toggles between the two most recent input sources; meta+e overlay appears with no first-frame stall, modes toggle, labels stable within a hold; switching moves the window across Spaces and displays, unminimizes, and degrades to activation-only when AX is denied; a hung app cannot stall the gesture; permission grant flips the engine live within 250 ms; sleep/wake and secure-input windows recover via the health timer; hidutil mapping survives reboot via the LaunchAgent and self-heals after consent revocation; uninstall leaves zero mapping entries and no plist; Activity Monitor shows about zero idle CPU and stable footprint (procwatch); bare-binary launch warns to bundle first; packaged .app keeps its TCC grant across rebuilds.

## Known risks

- The exact hidutil JSON encoding of a non-modifier destination needs on-device verification (hex never does this; C1 flagged it honestly).
- `NSRunningApplication.activate()` binding availability in objc2 on macOS 15 (plain `activate` exists 14+; fall back to `activateWithOptions`).
- Live-list staleness mid-hold (an app launched a second ago may be missing); acceptable, switching still activates windowless apps.
- Sequoia Login-Items consent can silently disable the LaunchAgent; self-heal plus a status badge is the mitigation, and first-run UX includes one consent click.
- The footprint budget depends on keeping Metal out of the main process; any GPU-rendered view added there brings back the ~92 MB encoder allocation. Check with `scripts/footprint.py`.

## Synthesis note

Base: candidate 3 ("the engine owns everything, rune only draws") — it won the criteria where architecture differs (key-engine correctness, boundaries, minimalism) on both my read and the cross-judge's independent scoring. The judge's verdict: the engine is the highest-risk subsystem and C3 is the only candidate race-free by construction, with route memory as the crispest release-matching pattern.

Grafts folded in by hand:
- From candidate 1: sticky label memory (the goal's "consistent" across activations); pinned-empty boots straight to Live; minimized-window handling (clear `kAXMinimized`); the Finder Option-menu and LED human tests; click-to-cancel backdrop via `OverlayInput::Regions` + `.hit()`.
- From candidate 2: never read `kCGWindowName` (Screen Recording trap); the most complete synthesis spec (explicit down/up plus kept modifier flags); `upstream_eaten` evidence semantics (HID listen-only tap); RESERVED enforced in both validation and assignment (fixes C3's dead-label and m-lockout bugs); honest degradation wording.
- Corrections forced by fact-checking: F18 virtual keycode is `0x4F` (all three candidates were wrong; verified against the SDK's `Events.h`); C2's hidutil destination was F6; label priority re-derived from the actual Colemak-DH rationale (center columns demoted below strong top-row keys); the chord-during-hold corner case now marks `used` so a passed chord kills the pending Esc.
- Deviation from all candidates: overlay cursor navigation (h/j/k/l moving a selection) is dropped from v1; label keys are the entire selection model, which removes the dead-label bug class and shrinks the table. Nav is the first fast-follow.
- Convergence noted: all three independently chose hidutil Caps->F18 + LaunchAgent, decide-Esc-at-release with no timers, a display-only prewarmed overlay, settings.json with hex recovery rules and ArcSwap hot reload, and activate-plus-AX-raise switching. Consensus on those points ships as-is.
- Arena record: three candidates, no dropouts; cross-judge ran on the parent model because this runtime forbids guessing model IDs, so the intended family-diversity check did not run; its factual spot-checks still caught the F18 error class and the label-collision bugs.
- Contested facts verified during synthesis: kVK_F18 = 0x4F and all listed keycodes (SDK `Events.h`); hidden overlays do not draw and pace themselves (rune `overlay` tests and `options.rs`); Colemak-DH rankings (colemakmods.github.io/mod-dh: D and H move to bottom-row index-curl positions, G reverts to its QWERTY placement, H and M exchange, center-column usage halves).
