# Steam Gamescope Tool

A native Linux desktop app (Rust + [egui](https://github.com/emilk/egui)/[eframe](https://github.com/emilk/egui/tree/master/crates/eframe)) that edits a Steam game's Launch Options for you, so you don't have to hand-write `gamescope -W 1920 -H 1080 -f -- %command%` strings and look up flags every time.

You pick a game from a list pulled from your Steam library, flip a switch to wrap its launch command in `gamescope`, and fill in a form (checkboxes, dropdowns, number fields) instead of memorizing CLI flags. The app writes the result back into Steam's `localconfig.vdf`.

Upstream reference: https://github.com/ValveSoftware/gamescope

UI style reference: https://github.com/bottlesdevs/bottles (see §6)

License: [GPL-3.0](LICENSE), matching Bottles' license.

> **Status: planning.** This document is the design plan. Nothing has been implemented yet.

---

## 1. Goals / Non-goals

**Goals (v1)**
- Detect Steam installs — both native package (deb/rpm/tarball under `~/.local/share/Steam`) and Flatpak (`com.valvesoftware.Steam`) — and let the user pick if both exist.
- List installed Steam games (from library `appmanifest_*.acf` files).
- Per game: toggle "run with gamescope" on/off, and edit gamescope's flags through a generated form.
- Preserve anything else already in Launch Options that isn't part of the gamescope invocation (env vars, `mangohud`, `%command%` trailing args, etc.) instead of clobbering the whole field.
- Write changes back to `localconfig.vdf` safely (backup + atomic write), and warn if Steam is currently running (Steam overwrites this file from memory on exit, so edits made while Steam is open can be lost).

**Non-goals (v1, candidates for later)**
- Editing non-Steam shortcuts (`shortcuts.vdf`, binary VDF format) — Roadmap item.
- Multi-account merging beyond "pick which Steam user profile to edit."
- Installing/updating gamescope itself, or validating that the installed gamescope binary actually supports every flag shown (see §7, version-awareness is a stretch goal).
- A bundled copy of gamescope's `--help` text; the option catalog is our own data file (§5) that we maintain.

---

## 2. Project layout

```
steam-gamescope-tool/
├── Cargo.toml
├── README.md
├── assets/
│   └── gamescope_options.ron       # declarative catalog of every gamescope CLI flag (source of truth for the form, see §5)
├── src/
│   ├── main.rs                     # entry point, eframe::run_native setup, window/icon config
│   ├── app.rs                      # top-level GamescopeToolApp: eframe::App impl, owns app state, wires panels together
│   │
│   ├── steam/
│   │   ├── mod.rs
│   │   ├── locate.rs                # find candidate Steam installs (native + flatpak), SteamInstall { root: PathBuf, kind: InstallKind }
│   │   ├── users.rs                 # parse config/loginusers.vdf -> Steam user IDs, most-recent/active user
│   │   ├── library.rs               # parse steamapps/libraryfolders.vdf -> list of library mount points
│   │   ├── appmanifest.rs           # parse each library's appmanifest_<appid>.acf -> GameEntry { appid, name, installdir }
│   │   ├── localconfig.rs           # load/get/set LaunchOptions for an appid in userdata/<id>/config/localconfig.vdf
│   │   ├── process.rs               # is Steam currently running? (checked before saving)
│   │   └── vdf.rs                   # thin wrapper over the VDF crate: read, edit-in-place, write-with-backup
│   │
│   ├── launchopts/
│   │   ├── mod.rs
│   │   ├── parser.rs                # LaunchOptions string -> ParsedLaunchOptions { prefix, gamescope: Option<GamescopeInvocation>, suffix }
│   │   └── builder.rs               # ParsedLaunchOptions -> LaunchOptions string (round-trips untouched parts verbatim)
│   │
│   ├── gamescope/
│   │   ├── mod.rs
│   │   ├── catalog.rs               # loads/embeds assets/gamescope_options.ron into OptionSpec structs at startup
│   │   ├── options.rs               # OptionSpec, OptionKind (Bool/Int/Float/Choice/Text/Path), GamescopeInvocation (flag -> value map)
│   │   └── categories.rs            # category enum used to group the form (Window, Scaling, Performance, HDR, Input, Steam Integration, VR, Advanced)
│   │
│   ├── ui/
│   │   ├── mod.rs
│   │   ├── install_picker.rs        # first-run / settings: choose which detected Steam install + user profile to use
│   │   ├── game_list_panel.rs       # left panel: search box + scrollable game list, gamescope-enabled badge per row
│   │   ├── detail_panel.rs          # right panel: master enable toggle, category tabs, generated form, live command preview, Save/Revert
│   │   ├── widgets.rs               # reusable widgets: bool_toggle, int_field, float_slider, choice_dropdown, segmented_choice, text_field, path_field, and the group() card/section helper (§6.1)
│   │   ├── theme.rs                 # spacing/rounding/accent-color setup — Bottles-inspired: neutral surfaces, one accent color reserved for primary actions and active toggles (§6.1)
│   │   └── toast.rs                 # small auto-dismissing toast queue for save confirmations/errors (§6.2)
│   │
│   └── util.rs                      # path expansion, shell-token join/split (via `shlex`), misc helpers
│
└── tests/
    ├── support/
    │   └── fixture.rs                # FixtureSteamInstall builder: programmatically lays out a throwaway Steam-shaped directory tree for tests (§8)
    ├── fixtures/
    │   └── golden/                   # hand-authored tricky VDF files used as golden-master round-trip inputs (§8)
    ├── vdf_roundtrip.rs              # load a sample localconfig.vdf, edit one key, save, confirm rest is byte-for-byte preserved
    ├── launchopts_parse.rs           # table of real-world LaunchOptions strings -> expected parse result, and back
    └── discovery_integration.rs      # end-to-end: point locate.rs at a fixture root, verify users/games/launch-options come out right
```

**Design choice worth calling out:** the gamescope flag catalog (`assets/gamescope_options.ron`) is data, not Rust code. Gamescope adds/renames flags across releases; keeping the catalog in a RON file means updating it doesn't touch `src/gamescope/options.rs` or the UI code at all — just the data file. `catalog.rs` parses it into `OptionSpec` structs once at startup.

---

## 3. Where Steam stores its config

Steam's per-app Launch Options live in `localconfig.vdf`, in Valve's text "KeyValues" (VDF) format, nested under the account that's logged in. The game list comes from `appmanifest_*.acf` files (also VDF) in each Steam library folder. Locations differ between a native package install and the Flatpak.

### Native install (deb/rpm/tarball, official installer)

| What | Path |
|---|---|
| Steam root | `~/.local/share/Steam` (often symlinked from `~/.steam/steam`; some distro packages use `~/.steam/debian-installation` or `~/.steam/root` as the real target) |
| Logged-in users | `<root>/config/loginusers.vdf` |
| Default library / games | `<root>/steamapps/appmanifest_<appid>.acf` |
| Extra library folders | `<root>/steamapps/libraryfolders.vdf` — lists additional mount points, each with its own `steamapps/appmanifest_*.acf` |
| Per-user local config (**Launch Options live here**) | `<root>/userdata/<SteamID3>/config/localconfig.vdf` |

### Flatpak install (`com.valvesoftware.Steam`)

Flatpak apps get a private, persisted home directory at `~/.var/app/<app-id>/`. Steam's manifest persists that whole directory (`--persist=.`) and points Steam's own `$HOME`-relative paths inside it, so the **same internal layout as native appears, just rooted differently**:

| What | Path |
|---|---|
| Sandbox home | `~/.var/app/com.valvesoftware.Steam/` |
| Steam root | `~/.var/app/com.valvesoftware.Steam/.local/share/Steam` (symlinked from `~/.var/app/com.valvesoftware.Steam/.steam/steam`, mirroring native) |
| Everything else | same relative sub-paths as native, rooted under the Flatpak Steam root above |

### Discovery strategy (`steam/locate.rs`)

0. Check for an explicit root override first, before any probing: the `STEAM_GAMESCOPE_TOOL_ROOT` env var, or a `--steam-root <path>` CLI flag. If set, treat that single path as the only candidate, tag it `InstallKind::Override`, and skip steps 1–2 entirely. This is the same seam used for both the manual-override folder picker (step 3) and for pointing the whole app at a test fixture instead of a real Steam install (§8) — one code path, two uses.
1. Otherwise, probe both candidate roots (native and Flatpak) for existence of `config/loginusers.vdf`.
2. If exactly one exists, use it. If both exist (dual install), ask the user in the UI which to use (persist the choice).
3. Also allow a manual override — a folder picker in Settings — for non-standard setups (Snap builds, custom `STEAM_DIR`, symlink weirdness). This sets the same override as step 0.
4. Within the chosen root, read `config/loginusers.vdf` to find the Steam user(s); default to whichever has `"MostRecent" "1"`, but let the user switch profiles if there's more than one.
5. Read `steamapps/libraryfolders.vdf` to enumerate all library folders (games are often installed on a second drive, not just under the Steam root), then scan each for `appmanifest_*.acf` to build the game list (appid + display name).

Whenever `InstallKind` is `Override`, the UI shows a persistent "TEST MODE — `<path>`" banner so it's never ambiguous that the app isn't looking at a real Steam install, and the "Steam is running" save-guard (below) is skipped since it isn't meaningful against fixture data.

### Safety around editing

- Steam holds `localconfig.vdf` in memory and rewrites it on exit — **edits made while Steam is running can be silently lost**. `steam/process.rs` checks for a running Steam process and the UI surfaces a warning banner ("Steam is running — close it before saving, or your changes may be overwritten") before any write.
- Before writing, copy the existing file to `localconfig.vdf.bak-<timestamp>`.
- Write via temp-file-then-rename (atomic on the same filesystem) rather than truncating in place, so a crash mid-write can't corrupt the file.
- The VDF writer must preserve every key/value it doesn't understand — we only ever touch the one `LaunchOptions` string for the selected appid, nothing else in the file.

---

## 4. Launch Options string handling

A Steam Launch Options field is just a shell-like string, and Steam substitutes `%command%` with the actual game executable + its own default args wherever that literal token appears. Users routinely put things on either side of it:

```
gamescope -W 2560 -H 1440 -w 1920 -h 1080 -f --hdr-enabled -- %command%
SteamDeck=0 %command%
WINEDLLOVERRIDES="dxgi=n,d3d11=n" %command% -novid
MANGOHUD=1 gamescope -f -- %command% -novid -windowed
```

None of that surrounding material is gamescope's business, and the app must never lose it. The parser is anchored on the **`%command%` token itself**, not on the presence of `gamescope`:

1. Tokenize with `shlex` (quote-aware) purely to *find where things are* — locate the token that is exactly `%command%`.
2. Everything before it is `prefix`, everything after it is `suffix`.
3. **`prefix` and `suffix` are stored and re-emitted as the original raw substrings of the input string, not rebuilt from re-joined tokens.** This is deliberate: re-joining shlex tokens can normalize quoting/whitespace in ways that look equivalent but change the literal on-disk string. Since Steam users often hand-tune things like `WINEDLLOVERRIDES="dxgi=n,d3d11=n"` or `SteamDeck=0`, those substrings are treated as opaque and preserved byte-for-byte.
4. Only within `prefix` do we look for a trailing gamescope invocation: scan prefix's tokens for a `gamescope` token followed by a `--` token right before `%command%`. If found, everything strictly between `gamescope` and `--` is parsed into a `GamescopeInvocation` per the catalog in §5 (unrecognized flags go in a `raw_extra: Vec<String>` bucket and are re-emitted verbatim rather than dropped), and everything in `prefix` *before* the `gamescope` token (env var assignments, other wrappers like `mangohud` or `strace`) is kept as its own raw `pre_env` substring, untouched.
5. If no `gamescope ... --` pattern is found in `prefix`, the whole `prefix` is just `pre_env` and there's no existing `GamescopeInvocation` — the "Gamescope" toggle in the UI shows off, exactly as expected for e.g. `SteamDeck=0 %command%`.

Toggling gamescope **on** inserts `gamescope <flags> --` between `pre_env` and `%command%`, without touching `pre_env` or `suffix`:
`<pre_env> gamescope <flags> -- %command% <suffix>` — e.g. `SteamDeck=0 %command% -novid` becomes `SteamDeck=0 gamescope -f -- %command% -novid`.

Toggling **off** removes exactly the `gamescope <flags> --` chunk, restoring `<pre_env> %command% <suffix>` — e.g. `MANGOHUD=1 gamescope -f -- %command% -novid` becomes `MANGOHUD=1 %command% -novid`.

The detail panel shows a **live, read-only preview** of the exact string that will be written, so the user isn't just trusting the form blindly.

### Round-trip cases `tests/launchopts_parse.rs` must cover

| Input | `pre_env` | gamescope? | `suffix` |
|---|---|---|---|
| `%command%` | *(empty)* | no | *(empty)* |
| `SteamDeck=0 %command%` | `SteamDeck=0` | no | *(empty)* |
| `WINEDLLOVERRIDES="dxgi=n,d3d11=n" %command% -novid` | `WINEDLLOVERRIDES="dxgi=n,d3d11=n"` | no | `-novid` |
| `gamescope -f -- %command%` | *(empty)* | yes: `-f` | *(empty)* |
| `MANGOHUD=1 gamescope -f -- %command% -novid -windowed` | `MANGOHUD=1` | yes: `-f` | `-novid -windowed` |
| `PROTON_LOG=1 SteamDeck=1 gamescope -W 1920 -H 1080 -- %command%` | `PROTON_LOG=1 SteamDeck=1` | yes: `-W 1920 -H 1080` | *(empty)* |
| enabling gamescope on `WINEDLLOVERRIDES="x=n" %command% -novid` | → `WINEDLLOVERRIDES="x=n" gamescope <flags> -- %command% -novid` | | |
| disabling gamescope on `MANGOHUD=1 gamescope -f -- %command% -novid` | → `MANGOHUD=1 %command% -novid` | | |

Every case above should be a literal string-in/string-out assertion (not just a structural comparison), since the whole point is that untouched parts must be byte-identical to the input.

---

## 5. Gamescope option catalog → UI form

Every entry in `assets/gamescope_options.ron` looks conceptually like:

```ron
OptionSpec(
    flag: "output-width",
    short: Some('W'),
    category: Window,
    kind: Int(min: Some(1), max: None, default: None, unit: Some("px")),
    label: "Output width",
    help: "Width of the screen gamescope renders to.",
)
```

`OptionKind` variants map directly to a widget:

| `OptionKind` | Widget |
|---|---|
| `Bool` | checkbox / toggle switch |
| `Int { min, max, unit }` | numeric stepper (drag-value spinner), slider if `min`/`max` both set |
| `Float { min, max, unit }` | slider with numeric entry |
| `Choice { variants }` | dropdown (`egui::ComboBox`) |
| `Text` | single-line text field |
| `Path` | text field + native file picker button |

A free-form **"Extra arguments"** text field is always present at the bottom of the form as an escape hatch for flags not yet in the catalog — its contents are appended raw to the gamescope invocation.

The table below is the full flag set pulled directly from gamescope's current `main.cpp` option table (checked against upstream master as of this plan), organized into the categories the UI will use. **Flag availability varies by gamescope version** — see §7 for the plan to make this version-aware rather than static.

### Window & Display
| Flag | Type | Notes |
|---|---|---|
| `-W`/`--output-width` | Int | |
| `-H`/`--output-height` | Int | |
| `-w`/`--nested-width` | Int | game's internal render width |
| `-h`/`--nested-height` | Int | game's internal render height |
| `-m`/`--max-scale` | Float | |
| `-b`/`--borderless` | Bool | |
| `-f`/`--fullscreen` | Bool | |
| `-g`/`--grab` | Bool | grab keyboard |
| `--force-grab-cursor` | Bool | force relative mouse mode |
| `--display-index` | Int | |
| `-O`/`--prefer-output` | Text | connector name list |
| `--force-windows-fullscreen` | Bool | |
| `--force-orientation` | Choice(left, right, normal, upsidedown) | |
| `--generate-drm-mode` | Choice(cvt, fixed) | |
| `--virtual-connector-strategy` | Text | *(values not confirmed — verify before shipping, §8)* |

### Scaling & Filtering
| Flag | Type | Notes |
|---|---|---|
| `-S`/`--scaler` | Choice(auto, integer, fit, fill, stretch) | |
| `-F`/`--filter` | Choice(linear, nearest, fsr, nis, pixel) | |
| `--sharpness` | Int (0–20) | slider |
| `--fsr-sharpness` | Int (0–20) | slider |

### Performance
| Flag | Type | Notes |
|---|---|---|
| `-r`/`--nested-refresh` | Int (Hz) | |
| `-o`/`--nested-unfocused-refresh` | Int (Hz) | |
| `--framerate-limit` | Int (fps) | |
| `--adaptive-sync` | Bool | VRR |
| `--immediate-flips` | Bool | allows tearing |
| `--rt` | Bool | realtime scheduling |
| `--backend` | Choice(auto, drm, sdl, openvr, headless, wayland) | |
| `--allow-deferred-backend` | Bool | Advanced |
| `--keep-alive` | Bool | keep gamescope alive after game exits |

### HDR & Color
| Flag | Type | Notes |
|---|---|---|
| `--hdr-enabled` | Bool | |
| `--hdr-sdr-content-nits` | Int | default 400 |
| `--hdr-itm-enabled` | Bool | inverse tone-mapping of SDR content |
| `--hdr-itm-sdr-nits` | Int | default 100, max 1000 |
| `--hdr-itm-target-nits` | Int | default 1000, max 10000 |
| `--disable-color-management` | Bool | |
| `--sdr-gamut-wideness` | Float (0–1) | slider |
| `--mura-map` | Path | Advanced, Deck-specific panel compensation file |

### Input & Cursor
| Flag | Type | Notes |
|---|---|---|
| `-s`/`--mouse-sensitivity` | Float | |
| `--cursor` | Path | custom cursor image |
| `--cursor-hotspot` | Text | `x,y` |
| `--cursor-scale-height` | Int | |
| `-C`/`--hide-cursor-delay` | Int (ms) | |
| `--default-touch-mode` | Choice(0–4) | *(numeric-to-behavior mapping not confirmed — verify, §8)* |
| `--xwayland-force-touch-pointer-emulation` | Bool | |

### Steam Integration & Overlay
| Flag | Type | Notes |
|---|---|---|
| `-e`/`--steam` | Bool | default **on** when gamescope is enabled |
| `--mangoapp` | Bool | built-in perf overlay |
| `--expose-wayland` | Bool | expose a Wayland socket to the game (xdg-shell clients) |

### VR (SteamVR overlay) — shown behind a "Show VR options" expander, niche
| Flag | Type |
|---|---|
| `--vr-overlay-key` | Text |
| `--vr-app-overlay-key` | Text |
| `--vr-overlay-explicit-name` | Text |
| `--vr-overlay-default-name` | Text |
| `--vr-overlay-icon` | Path |
| `--vr-overlay-show-immediately` | Bool |
| `--vr-overlay-enable-control-bar` | Bool |
| `--vr-overlay-enable-control-bar-keyboard` | Bool |
| `--vr-overlay-enable-control-bar-close` | Bool |
| `--vr-overlay-enable-click-stabilization` | Bool |
| `--vr-overlay-modal` | Bool |
| `--vr-overlay-physical-width` | Float |
| `--vr-overlay-physical-curvature` | Float |
| `--vr-overlay-physical-pre-curve-pitch` | Float |
| `--vr-scroll-speed` | Float (default 8.0) |
| `--vr-session-manager` | Bool |

### Advanced / Debug — collapsed by default
| Flag | Type | Notes |
|---|---|---|
| `--prefer-vk-device` | Text | `vendor:device` hex ID |
| `--disable-layers` | Bool | disable hardware planes (libliftoff) |
| `--debug-layers` | Bool | |
| `--debug-focus` | Bool | |
| `--synchronous-x11` | Bool | |
| `-v`/`--debug-hud` | Bool | on-screen debug HUD |
| `--debug-events` | Bool | |
| `-c`/`--force-composition` | Bool | |
| `--composite-debug` | Bool | |
| `-x`/`--disable-xres` | Bool | |
| `--fade-out-duration` | Int (ms) | |
| `--hdr-debug-force-support` | Bool | |
| `--hdr-debug-force-output` | Bool | |
| `--hdr-debug-heatmap` | Bool | |
| `--reshade-effect` | Text | |
| `--reshade-technique-idx` | Int | |
| `--xwayland-count` | Int | |
| `-T`/`--stats-path` | Path | |

**Intentionally not exposed in the UI:** `-R`/`--ready-fd` (runtime IPC file descriptor Steam itself passes when it launches gamescope directly — not something a user sets by hand) and `--help`/`--version`.

---

## 6. UI design

### 6.1 Style reference: Bottles

[Bottles](https://github.com/bottlesdevs/bottles) is the visual/interaction reference for this app. It's Python + GTK4 + libadwaita (not Rust/egui — we can't reuse any widget code, only the design language), and it happens to ship its own `dialog-gamescope.blp` for the same problem this app solves (letting a user configure gamescope through a form instead of a raw command string), which makes it a very direct reference rather than just a vague "nice GNOME app." Concrete patterns pulled from its actual source (`bottles/frontend/ui/*.blp`) that we're deliberately copying the *spirit* of in egui:

- **One focused control per row, label on the left, control on the right.** Its Gamescope dialog is literally: a row labeled "Width" with a spin button, a row labeled "Height" with a spin button, a row labeled "Enable" with a switch — never a control-dense line, never an unlabeled bare widget.
- **Rows are grouped into titled sections, each with an optional one-line description.** Its Gamescope dialog groups rows into "Game Resolution," "Window Resolution," "FSR," and "Miscellaneous" — the exact same grouping instinct as our §5 categories (Window, Scaling, Performance, ...). A group can carry a short italic subtitle under its title explaining what the group does as a whole (e.g. "Uses the resolution of the video game as a reference in pixels.").
- **Binary/small choice sets use linked segmented toggle buttons, not a dropdown, when there are only 2–3 options.** Its "Window Type" row is two joined buttons, "Borderless" / "Fullscreen," rather than a `ComboRow`. Reserve dropdowns for choice sets of 4+ (like our `--filter`/`--scaler`/`--backend`).
- **A raw/custom escape-hatch field lives at the end of the misc section, not hidden in "Advanced."** Its dialog's very last row is a plain text entry, "Custom Gamescope Options," for anything the form doesn't model. Same intent as our §5 "Extra arguments" field — worth keeping it visible in the main form rather than burying it, matching what Bottles does.
- **Dialog header bars are minimal and consistent: a plain "Cancel" on the left, a single accent-colored "Save" (their `suggested-action` style) on the right.** No icon soup in dialog headers. Escape closes without saving.
- **List rows are single-line, scannable, and end with a disclosure chevron (`go-next`) when they navigate somewhere**, with any small status indicators (their tag "pills") on the left of the row and at most one quick-action icon button before the chevron. Rows are the whole click target (`activatable`), not just a nested button.
- **Restrained color.** Almost everything is neutral (system light/dark surface + text colors); color is spent only on the one primary action per screen (`suggested-action` Save/Confirm buttons) and on state (on/off switches). Nothing is theatrically colored just for decoration — reinforced by Bottles' own "please do not theme this app" stance, which is really a statement that the visual design is deliberate and consistent, not that reskinning itself is bad.
- **Generous, consistent spacing and rounded corners** (GNOME HIG-standard ~12px group margins, ~6–9px row/button corner radius) rather than dense, bordered, Windows-95-style form grids.

None of this requires a GTK-like widget library in egui — it's achievable with plain `egui::Frame` (rounded, subtly-filled boxes for "groups"), `egui::Grid`/two-column layout for label-left/control-right rows, `egui::Separator` between rows within a group, and disciplined use of `egui::Visuals::accent_color`-equivalent (egui doesn't have a named accent, so we pick one accent color and apply it only to the Save button and active-toggle fill, everywhere else stays neutral).

### 6.2 Layout

```
┌─────────────────────────────┬──────────────────────────────────────────────────┐
│  [ Search games...        ] │  Half-Life: Alyx                    [●] Gamescope │
│ ────────────────────────── │ ────────────────────────────────────────────────  │
│  Half-Life: Alyx        ▸   │ ┌ Window & Display ───────────────────────────┐  │
│  Hades II                ▸   │ │  Output width          [ 1920        ] px   │  │
│  Baldur's Gate 3         ▸   │ │  Output height         [ 1080        ] px   │  │
│  Cyberpunk 2077      🎮  ▸   │ │  Window type            ( Borderless | Full )│  │
│    ...                       │ └───────────────────────────────────────────┘  │
│                               │ ┌ Scaling & Filtering ─────────────────────────┐│
│                               │ │  Scaler                    ( auto       ▾ ) ││
│                               │ │  Filter                    ( fsr        ▾ ) ││
│                               │ │  FSR sharpness              ●────────── 8   ││
│                               │ └───────────────────────────────────────────┘  │
│                               │ ▸ Performance   ▸ HDR & Color   ▸ Input …      │
│                               │ ▸ Show VR options   ▸ Show advanced options    │
│                               │                                                  │
│                               │  Custom gamescope options  [                  ] │
│                               │ ────────────────────────────────────────────── │
│                               │  gamescope -f --adaptive-sync -- %command%      │
│                               │                              [ Revert ] [ Save ]│
└─────────────────────────────┴──────────────────────────────────────────────────┘
```

- **Left panel** (`game_list_panel.rs`): search/filter box + scrollable list of installed games as single-line rows (Bottles-style: name, a small controller-glyph badge on rows that already have gamescope enabled instead of a plain dot, and a `▸` chevron since selecting a row navigates the right panel to that game's detail).
- **Right panel** (`detail_panel.rs`): master enable toggle in the header row, styled the same as the in-form switches (Bottles' switches are visually consistent everywhere, not a special "master" widget). When off, the form below is disabled/greyed but retains its values. Categories render as Bottles-style **grouped cards** (title + optional description + framed row list) via a shared `group()` helper in `widgets.rs`, not bare `CollapsingHeader`s — the always-relevant categories (Window & Display, Scaling & Filtering) are expanded by default; less commonly touched ones (Performance, HDR & Color, Input & Cursor, Steam Integration) collapse to a one-line header the user expands on demand; VR and Advanced/Debug stay tucked behind explicit "Show …" expanders since they're the most niche (§5).
- Within a group, 2–3-way choices (Window type: Borderless/Fullscreen; upscaler choices with few options) use linked toggle buttons; 4+-way choices (`scaler`, `filter`, `backend`) use a dropdown — same threshold Bottles applies.
- The "Custom gamescope options" free-text row (§5's escape hatch) sits at the bottom of the visible form, not hidden inside Advanced, matching Bottles' placement of the same field.
- Live command-line preview above the Save/Revert buttons (§4) — always reflects exactly what will be written.
- A one-time **install picker** (`install_picker.rs`) runs on first launch if more than one Steam install is detected, and is reachable again from a Settings menu.
- Save is disabled (greyed) until something changed; Revert discards in-memory edits and reloads from disk. Successful saves surface as a brief toast notification (bottom of window, auto-dismissing) rather than a blocking dialog — the same low-friction confirmation pattern Bottles uses for background operations.

---

## 7. Dependencies (planned)

| Crate | Purpose |
|---|---|
| `eframe` / `egui` | UI framework |
| `keyvalues-parser` (+ `keyvalues-serde` if convenient) | VDF (KeyValues) read/write |
| `shlex` | shell-safe tokenizing/joining of the Launch Options string |
| `serde` / `ron` | loading `gamescope_options.ron` |
| `anyhow` / `thiserror` | error handling |
| `directories` (or `dirs`) | resolving `$HOME`, XDG paths |
| `sysinfo` (or a small `/proc` scan) | detecting a running Steam process |
| `tempfile` *(dev-dependency)* | isolated throwaway directories for fixture-based tests (§8) |
| `proptest` *(dev-dependency, optional)* | property-based round-trip fuzzing of the Launch Options parser (§8.3) |

`steamlocate` was considered for install/library discovery, but its Flatpak support needs verification — worth re-checking against its current version before deciding whether to depend on it or keep our own `steam/locate.rs`.

---

## 8. Testing plan

Nothing in `steam/` or `launchopts/` should ever touch a real `$HOME` or a real Steam install during automated tests. Everything is exercised against synthetic, throwaway directory trees, using the same `STEAM_GAMESCOPE_TOOL_ROOT` override described in §3 that the real app uses for its manual-override picker — so tests run the exact same code paths a user's install would.

### 8.1 Fixture generation (`tests/support/fixture.rs`)

A small builder that programmatically lays out a Steam-shaped directory tree under a `tempfile::TempDir` (auto-deleted on drop, never touches the real filesystem outside the temp dir):

```rust
let fixture = FixtureSteamInstall::native()               // or ::flatpak(), builds the right root shape
    .with_user(76561198000000001)
    .with_game(76561198000000001, 620, "Portal 2",
        Some("gamescope -f -- %command%"))
    .with_game(76561198000000001, 730, "CS2",
        Some("SteamDeck=0 %command%"))
    .with_game(76561198000000001, 570, "Dota 2 (no launch opts)", None)
    .with_library_folder("extra_lib")                     // second steamapps mount, its own appmanifests
    .build();

std::env::set_var("STEAM_GAMESCOPE_TOOL_ROOT", fixture.root_path());
```

Internally it writes real `loginusers.vdf`, `libraryfolders.vdf`, `appmanifest_<id>.acf`, and `localconfig.vdf` files using the same VDF writer the app uses (`steam::vdf`) — so fixtures are guaranteed to be structurally valid, and any drift in the writer would show up as a self-inconsistency, not silently pass. Being a builder (not a fixed set of files) means a new edge case is a one-line addition to a test, not a new checked-in file.

Builder methods to cover the cases that motivate this section:
- `.with_user(id)` — supports **multiple users** in one fixture, to test that editing one user's app never touches another user's `userdata/<id>/` subtree.
- `.with_game(user, appid, name, launch_options)` — `launch_options: Option<&str>` covers "no `LaunchOptions` key at all" (`None`) vs. "key present but empty" (`Some("")`) vs. any hand-written string, so every row of the round-trip table in §4 can be constructed directly.
- `.with_library_folder(path)` — adds a second/third library mount via `libraryfolders.vdf`, to test that games outside the default `steamapps/` are still discovered.
- `.with_orphan_app_in_config(user, appid, launch_options)` — writes a `localconfig.vdf` entry for an appid that has **no matching `appmanifest`** (uninstalled/config-only), to confirm it's excluded from the visible game list but its `LaunchOptions` value is preserved untouched on save (we only ever rewrite the one targeted appid node, never the whole apps subtree).

### 8.2 Golden fixtures (`tests/fixtures/golden/`)

A handful of hand-authored `localconfig.vdf` files for cases that are easier to write by hand than to generate, used as literal round-trip inputs (load → parse → make one unrelated edit → save → diff):

- Irregular whitespace/tabs between VDF tokens (Steam-written files aren't always uniformly formatted; the writer must tolerate reading it without needing to "fix" it).
- A game name / installdir with unicode and VDF-escaped characters (`\"`, embedded backslashes).
- A `LaunchOptions` value where a gamescope flag's *value* itself starts with `-` (e.g. `--reshade-effect -custom`), to confirm the parser doesn't mistake it for another flag.
- Multiple env-var assignments before `gamescope` (`PROTON_LOG=1 SteamDeck=1 gamescope ...`), and a quoted one with an `=` inside the value (`WINEDLLOVERRIDES="dxgi=n,d3d11=n"`) — the exact cases from §4.
- A `gamescope` invocation with no trailing `--` before `%command%` (malformed by a human edit) — the parser should fail closed (treat the whole thing as an unrecognized/opaque prefix rather than guessing) so a save can never mangle something it didn't understand.

Each golden file's expected post-edit output is a second checked-in file (`*.expected.vdf`), and the test does a byte-for-byte `assert_eq!` — this is what catches accidental reformatting from the VDF writer or the raw-substring handling in §4 regressing.

### 8.3 Test layers

1. **Pure unit tests** (`launchopts::parser`/`builder`, `gamescope::catalog`) — no filesystem at all, just strings/structs in, strings/structs out. This is where the §4 round-trip table lives as literal test cases.
2. **VDF round-trip tests** (`vdf_roundtrip.rs`) — load a fixture `localconfig.vdf`, mutate one key via `steam::localconfig`, save, and assert every *other* key is byte-identical to the original (proves we never touch unrelated data).
3. **End-to-end discovery integration tests** (`discovery_integration.rs`) — build a fixture with `FixtureSteamInstall`, point `STEAM_GAMESCOPE_TOOL_ROOT` at it, and drive the real `steam::locate` → `steam::users` → `steam::library` → `steam::appmanifest` → `steam::localconfig` chain exactly as `app.rs` would at startup, asserting the resulting game list and per-game gamescope state match what the builder was given. Covers native-shaped and flatpak-shaped roots, multi-user, and multi-library-folder fixtures.
4. **Property-based round-trip check** (optional, `proptest` as a dev-dependency) — generate arbitrary combinations of env-var-looking prefixes, an optional gamescope invocation with random known flags, and arbitrary suffix args; assert that disable→enable→disable is idempotent on `pre_env`/`suffix`, and that parsing a string built by our own `builder.rs` reproduces the same structured value. This is specifically to keep catching the "did we lose someone's flags" failure mode as the parser evolves, beyond the fixed example table.
5. **Manual/exploratory QA against test mode** — since `ui/` renders real egui widgets, it isn't practically unit-testable end-to-end. The mitigation is that `ui/` stays thin (widgets read/write `GamescopeInvocation` and call into `gamescope::options`/`launchopts`, no business logic of its own), and the actual app binary is run against a fixture root for manual verification:
   ```
   STEAM_GAMESCOPE_TOOL_ROOT=/path/to/fixture cargo run
   ```
   or `cargo run -- --steam-root /path/to/fixture`. Because this points at throwaway fixture files instead of a real Steam config, it's safe to click through every toggle/category/save/revert without risking the developer's actual Steam setup — this is the standard way to manually verify a change before calling it done, per how UI changes should be validated in general.

### 8.4 Failure-mode tests

- **Read-only/failed write**: point a fixture's `config/` directory permissions read-only (or simulate via a trait-mocked filesystem for the write step) and confirm a failed save leaves the original `localconfig.vdf` and its `.bak-*` untouched — no partial/truncated file.
- **Malformed VDF on load**: a truncated/corrupt fixture file should produce a clear load error surfaced in the UI, never a panic, and the app must refuse to save over a file it couldn't fully parse.
- **Concurrent Steam process**: `steam::process`'s running-Steam check is behind a small trait so tests can inject "Steam is running" / "Steam is not running" without needing a real Steam process, to verify the save-warning banner logic in isolation.

## 9. Open questions / things to verify before/while implementing

- Exact accepted values for `--virtual-connector-strategy` and the numeric meanings of `--default-touch-mode 0-4` weren't fully documented in the source scan this plan is based on — confirm against `gamescope --help` output from an installed build, or the man page, before finalizing those two dropdowns.
- Gamescope flags differ across versions (older/newer than what this plan was checked against). Worth having the app shell out to `gamescope --version` (or `--help`) at startup and grey out / hide catalog entries the installed binary doesn't support, rather than assuming the catalog is always accurate. Flagging as a v1-or-v1.1 decision.
- Whether to support editing games that live in a Steam library on a **second Steam install of a different kind** (e.g., native Steam but a library folder that's actually shared with a Flatpak install) — probably fine since library folders are just paths, but worth a test case.

## 10. Roadmap (post-v1)

- Non-Steam shortcuts (`userdata/<id>/config/shortcuts.vdf`, binary VDF — needs a different parser).
- Presets ("Steam Deck-like", "Performance", "HDR showcase") that fill the form in one click, then remain editable.
- Import/export a single game's gamescope config as a shareable snippet.
- Multi-user batch apply ("enable gamescope + these flags for every game tagged X").
