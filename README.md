# Steam Gamescope Tool

A native Linux desktop app (Rust + [egui](https://github.com/emilk/egui)/[eframe](https://github.com/emilk/egui/tree/master/crates/eframe)) that edits a Steam game's Launch Options for you, so you don't have to hand-write `gamescope -W 1920 -H 1080 -f -- %command%` strings and look up flags every time.

You pick a game from a list pulled from your Steam library — installed games and manually-added ("non-Steam") games alike — flip a switch to wrap its launch command in `gamescope`, and fill in a form (checkboxes, dropdowns, number fields) instead of memorizing CLI flags. The app writes the result back into Steam's own config: `localconfig.vdf` for installed games, `shortcuts.vdf` for non-Steam ones (§3).

Upstream reference: https://github.com/ValveSoftware/gamescope

UI style reference: https://github.com/bottlesdevs/bottles (see §6)

License: [GPL-3.0](LICENSE), matching Bottles' license.

> **Status: implemented and in active use.** This document started as a design plan; it's now kept updated to match what's actually built, with real deviations from the original plan called out explicitly (search for "**Deviation from plan:**"). Core editing (installed games + non-Steam shortcuts) works end to end against a real Steam install.

---

## 1. Goals / Non-goals

**Goals (v1) — status**
- ✅ Detect Steam installs — both native package (deb/rpm/tarball under `~/.local/share/Steam`) and Flatpak (`com.valvesoftware.Steam`) — and let the user pick if both exist.
- ✅ List installed Steam games (from library `appmanifest_*.acf` files), filtering out Proton/runtime/redistributable helper apps that aren't real games (§3).
- ✅ Per game: toggle "run with gamescope" on/off, and edit gamescope's flags through a generated form.
- ✅ Preserve anything else already in Launch Options that isn't part of the gamescope invocation (env vars, `mangohud`, `%command%` trailing args, etc.) instead of clobbering the whole field.
- ✅ Write changes back safely (backup + atomic write).
- ✅ Editing non-Steam shortcuts (`shortcuts.vdf`, binary VDF format) — **originally a non-goal/roadmap item, implemented ahead of schedule** because it turned out to matter for real usage. See §3.
- ✅ Let the user pick which Steam account to edit when a install has more than one, rather than guessing — **originally scoped down to "just pick one automatically,"** expanded once multi-account use came up. See §3/§6.
- ⚠️ **Gap:** warn if Steam is currently running (Steam overwrites `localconfig.vdf`/`shortcuts.vdf` from memory on exit, so edits made while Steam is open can be lost). `steam::process` (the running-Steam check) exists and is unit-tested, but isn't wired into the UI yet — no warning banner actually shows today. Treat this as not-yet-done; close Steam manually before saving.

**Non-goals (v1, candidates for later)**
- Installing/updating gamescope itself, or validating that the installed gamescope binary actually supports every flag shown (see §9, version-awareness is a stretch goal).
- A bundled copy of gamescope's `--help` text; the option catalog is our own data file (§5) that we maintain.
- Category collapsing in the UI (§6.2 describes it; it isn't implemented — every category always renders).
- Editing more than one Steam account's games in the same session (you can switch which account is "active," but there's no batch/cross-account view).

---

## 2. Project layout

```
steam-gamescope-tool/
├── Cargo.toml
├── README.md
├── LICENSE
├── .gitignore
├── assets/
│   └── gamescope_options.ron       # declarative catalog of every gamescope CLI flag (source of truth for the form, see §5)
├── debug/                          # scratch space for real Steam-file samples used while debugging (gitignored — see §8)
├── src/
│   ├── main.rs                     # entry point: parses `--steam-root <path>`, then calls the lib's run()
│   ├── lib.rs                      # crate root, re-exports app/gamescope/launchopts/steam/ui/util as a library — needed so tests/*.rs integration tests can exercise them (README §8)
│   ├── app.rs                      # AppState (business logic, no egui) + GamescopeToolApp (eframe::App impl) + run()
│   │
│   ├── steam/
│   │   ├── mod.rs
│   │   ├── locate.rs                # find candidate Steam installs (native + flatpak), SteamInstall { root: PathBuf, kind: InstallKind }
│   │   ├── users.rs                 # parse config/loginusers.vdf -> SteamUser; converts each SteamID64 key to the account ID `userdata/` folders actually use — see §3, this was a real bug
│   │   ├── library.rs               # parse steamapps/libraryfolders.vdf -> library mount points; dedupes since modern Steam lists the default library among the numbered entries too (§3)
│   │   ├── appmanifest.rs           # parse each library's appmanifest_<appid>.acf -> GameEntry { appid, name, installdir, source: GameSource }
│   │   ├── filters.rs               # heuristic: hides Proton builds / Steam Linux Runtime / redistributables that show up as ordinary appmanifest entries but aren't games (§3)
│   │   ├── localconfig.rs           # get/set LaunchOptions for an installed game, in userdata/<id>/config/localconfig.vdf
│   │   ├── shortcuts.rs             # get/set LaunchOptions for a non-Steam ("shortcut") game, in userdata/<id>/config/shortcuts.vdf — §3
│   │   ├── backup.rs                # shared backup-then-atomic-write helper used by localconfig.rs and shortcuts.rs
│   │   ├── process.rs               # is Steam currently running? (/proc scan) — implemented and unit-tested, but not yet wired to a UI warning (§1 gap)
│   │   └── vdf.rs                   # hand-rolled VDF codec: **both** the text KeyValues format (localconfig.vdf, appmanifest, loginusers, libraryfolders) and the binary KeyValues format (shortcuts.vdf) — see §3/§7 for why this replaced a planned external crate
│   │
│   ├── launchopts/
│   │   ├── mod.rs
│   │   ├── parser.rs                # LaunchOptions string -> ParsedLaunchOptions { pre_env, gamescope: Option<GamescopeInvocation>, suffix }
│   │   └── builder.rs               # ParsedLaunchOptions -> LaunchOptions string; always emits long-form flags (`--fullscreen`, never `-f`) when rebuilding the gamescope segment
│   │
│   ├── gamescope/
│   │   ├── mod.rs
│   │   ├── catalog.rs               # loads/embeds assets/gamescope_options.ron into OptionSpec structs at startup
│   │   ├── options.rs               # OptionSpec, OptionKind (Bool/Int/Float/Choice/Text/Path), GamescopeInvocation (flag -> value map)
│   │   └── categories.rs            # category enum used to group the form (Window, Scaling, Performance, HDR, Input, Steam Integration, VR, Advanced)
│   │
│   ├── ui/
│   │   ├── mod.rs
│   │   ├── install_picker.rs        # shown when more than one Steam install (native/Flatpak) is detected
│   │   ├── user_picker.rs           # shown when the selected install has more than one Steam account — see §3/§6
│   │   ├── game_list_panel.rs       # left panel: search box + scrollable game list, gamescope-enabled + shortcut badges per row
│   │   ├── detail_panel.rs          # right panel: master enable toggle, per-category forms, "Custom gamescope options" escape hatch; live preview + Save/Revert are a pinned bottom bar (§6.2)
│   │   ├── widgets.rs               # reusable widgets: the group() card helper, and option_row() which dispatches each OptionKind to the right egui widget
│   │   ├── theme.rs                 # spacing/rounding/accent-color setup — Bottles-inspired: neutral surfaces, one accent color reserved for primary actions and active toggles (§6.1)
│   │   └── toast.rs                 # small auto-dismissing toast queue for save confirmations/errors (§6.2)
│   │
│   └── util.rs                      # shell-token validation (via `shlex`) for the "Custom gamescope options" field
│
└── tests/
    ├── support/
    │   ├── mod.rs
    │   └── fixture.rs                # FixtureSteamInstall builder: programmatically lays out a throwaway Steam-shaped directory tree for tests, modeling the SteamID64-vs-account-ID split for real (§3/§8)
    ├── vdf_roundtrip.rs              # load a fixture localconfig.vdf, edit one key, save, confirm the rest is byte-for-byte preserved
    ├── launchopts_parse.rs           # public-API sanity check for launchopts::parse/build (the exhaustive table lives as unit tests next to the code, see §4)
    ├── discovery_integration.rs      # end-to-end: point locate.rs at a fixture root, verify users/games/launch-options come out right; includes the real-world SteamID64/account-ID regression test
    └── shortcuts_integration.rs      # shortcuts.vdf read/write, binary-codec edge cases (missing `appid` field), and the multi-account picker flow, end to end
```

**Design choice worth calling out:** the gamescope flag catalog (`assets/gamescope_options.ron`) is data, not Rust code. Gamescope adds/renames flags across releases; keeping the catalog in a RON file means updating it doesn't touch `src/gamescope/options.rs` or the UI code at all — just the data file. `catalog.rs` parses it into `OptionSpec` structs once at startup.

**Deviation from plan:** the original plan (§7) was to depend on an external `keyvalues-parser` crate for VDF I/O, with an open question about whether it actually preserves file structure well enough for the byte-exact-editing guarantee this app depends on. That question got resolved by not depending on it at all — `steam/vdf.rs` is a small hand-rolled codec instead, covering both the text format used everywhere else and the binary format `shortcuts.vdf` uses. It's not a general-purpose VDF library; it only supports exactly what this app needs (read a tree; surgically replace one value's bytes and leave everything else untouched), which is both simpler to get right and gives the byte-exact guarantee by construction rather than by hoping a third-party writer happens to behave that way.

---

## 3. Where Steam stores its config

Steam's per-app Launch Options live in `localconfig.vdf` for installed games, or in `shortcuts.vdf` for manually-added ("non-Steam") games — both nested under the account that's logged in. `localconfig.vdf` is Valve's text "KeyValues" (VDF) format; `shortcuts.vdf` is a *different, binary-encoded* variant of the same format (§3's "Non-Steam games" section below). The game list comes from `appmanifest_*.acf` files (also text VDF) in each Steam library folder. Locations differ between a native package install and the Flatpak.

### Native install (deb/rpm/tarball, official installer)

| What | Path |
|---|---|
| Steam root | `~/.local/share/Steam` (often symlinked from `~/.steam/steam`; some distro packages use `~/.steam/debian-installation` or `~/.steam/root` as the real target) |
| Logged-in users | `<root>/config/loginusers.vdf` |
| Default library / games | `<root>/steamapps/appmanifest_<appid>.acf` |
| Extra library folders | `<root>/steamapps/libraryfolders.vdf` — lists additional mount points, each with its own `steamapps/appmanifest_*.acf` |
| Per-user local config (**Launch Options live here**) | `<root>/userdata/<account ID>/config/localconfig.vdf` |
| Non-Steam ("shortcut") games (**Launch Options live here too**) | `<root>/userdata/<account ID>/config/shortcuts.vdf` |

> **The `<account ID>` in those two paths is *not* the same number `loginusers.vdf` is keyed by — this bit us in practice, see the callout right after the tables below.**

### Flatpak install (`com.valvesoftware.Steam`)

Flatpak apps get a private, persisted home directory at `~/.var/app/<app-id>/`. Steam's manifest persists that whole directory (`--persist=.`) and points Steam's own `$HOME`-relative paths inside it, so the **same internal layout as native appears, just rooted differently**:

| What | Path |
|---|---|
| Sandbox home | `~/.var/app/com.valvesoftware.Steam/` |
| Steam root | `~/.var/app/com.valvesoftware.Steam/.local/share/Steam` (symlinked from `~/.var/app/com.valvesoftware.Steam/.steam/steam`, mirroring native) |
| Everything else | same relative sub-paths as native, rooted under the Flatpak Steam root above |

### ⚠️ SteamID64 vs. account ID — a real bug this project hit

`config/loginusers.vdf` keys each account by its **SteamID64** (e.g. `76561198011458660` — the long number shown in Steam URLs/APIs). The `userdata/<...>/` folder name — and so every per-account path in the tables above — uses a **different, 32-bit "account ID"** (e.g. `51192932`). The conversion is a fixed offset:

```
account_id = steam_id64 - 76561197960265728
```

(`76561197960265728` is the base of Steam's "Individual" account ID-space; it's a fixed constant, not something to look up per-install.) Early implementations of `steam::users::list_users` used the `loginusers.vdf` key directly as the account ID without converting it — which silently pointed every per-account read (`localconfig.vdf`, `shortcuts.vdf`) at a `userdata/<SteamID64>/` directory that never existed. That fails silently ("not found" → "no data"), not with an error, so the only visible symptom was specific data being missing — a non-Steam game not showing up in the list, in the case that surfaced it. The fix and a regression test using the real reported numbers are in `steam::users` (`converts_real_world_steam_id64_to_account_id`) and `tests/discovery_integration.rs` (`resolves_the_real_world_reported_steam_id64_to_account_id_pair`).

### Non-Steam games (`shortcuts.vdf`)

Manually-added ("non-Steam") games don't get an `appmanifest_*.acf` — Steam doesn't consider them "installed" in the library-folder sense. Instead, **all of one account's non-Steam games live together in a single file**, `userdata/<account ID>/config/shortcuts.vdf`, in a binary-encoded variant of the KeyValues format:

```
0x00 <key>\0 <fields...> 0x08     nested object
0x01 <key>\0 <value>\0            string
0x02 <key>\0 <4 bytes LE>         int32
```

The document is one implicit root object whose first (and typically only) field is `"shortcuts"`, itself an object of numbered entries (`"0"`, `"1"`, ...), each holding that game's `AppName`, `Exe`, `LaunchOptions`, and assorted other fields (`IsHidden`, `LastPlayTime`, a `tags` sub-object, etc.). Confirmed against a real-world file: `LaunchOptions` behaves identically to `localconfig.vdf`'s — `%command%` substitution works the same way, so §4's parser/builder apply unchanged; only *locating* the right value differs (§2's `steam::vdf` covers the binary codec).

**Identified by position, not by Steam's own `appid` field.** Modern `shortcuts.vdf` entries usually include an `appid` field (a Steam-computed ID also used for `compatdata/`/grid-artwork), and an earlier version of this app matched shortcuts by that field. But it's only present on files written by a sufficiently recent Steam client — a shortcut without one (older client, or added by something other than Steam's own UI) was invisible to this app entirely, which was a second real bug behind the same "my game is missing" report. Shortcuts are now identified by their positional index key (`"0"`, `"1"`, ...) instead, which the binary format guarantees exists regardless of `appid`. See `steam::shortcuts` and the regression test `binary_shortcut_without_appid_field_is_still_found` in `steam::vdf`.

### Filtering out non-games

`appmanifest_*.acf` scanning also picks up Proton builds, Steam Linux Runtime containers, and redistributable-installer helper apps — Steam treats them as ordinary "installed apps," but gamescope options don't apply to them. There's no reliable *structural* signal for "game vs. tool" in the text VDF files this app reads (that distinction lives in Steam's binary `appinfo.vdf` cache, which isn't parsed here — see §9). `steam::filters` uses a heuristic instead: a short list of known non-game appids, plus name-prefix matching (`"Proton "`, `"Steam Linux Runtime"`) so newly-released Proton versions are still caught without needing the list updated every time Valve ships one.

### Discovery strategy (`steam/locate.rs`, `steam/users.rs`)

0. Check for an explicit root override first, before any probing: the `STEAM_GAMESCOPE_TOOL_ROOT` env var, or a `--steam-root <path>` CLI flag. If set, treat that single path as the only candidate, tag it `InstallKind::Override`, and skip steps 1–2 entirely. This is the same seam used for both the manual-override folder picker (step 3) and for pointing the whole app at a test fixture instead of a real Steam install (§8) — one code path, two uses. **Gap:** the design called for a persistent "TEST MODE" banner whenever `InstallKind::Override` is active; that banner was never actually built — there's currently no on-screen indication you're pointed at a fixture instead of a real install.
1. Otherwise, probe both candidate roots (native and Flatpak) for existence of `config/loginusers.vdf`.
2. If exactly one exists, use it. If both exist (dual install), the install picker (§6) asks the user which to use.
3. Also allow a manual override — a folder picker in Settings — for non-standard setups (Snap builds, custom `STEAM_DIR`, symlink weirdness). This sets the same override as step 0. **Not yet built** — there's no Settings screen yet, so this is currently only reachable via the CLI flag/env var in step 0.
4. Within the chosen root, read `config/loginusers.vdf` to find the Steam account(s), converting each SteamID64 key to its account ID (see the callout above). **One account:** select it automatically, no friction. **More than one:** don't guess — leave it unselected and show the account picker (§6), which merges that account's `shortcuts.vdf` entries into the game list once chosen.
5. Read `steamapps/libraryfolders.vdf` to enumerate all library folders (games are often installed on a second drive, not just under the Steam root), then scan each for `appmanifest_*.acf` to build the game list. **Dedupe by canonical path**: modern Steam lists the *default* library among `libraryfolders.vdf`'s own numbered entries (commonly as `"0"`), not just extra ones — without deduping, every game in the default library showed up twice.

### Safety around editing

- Steam holds `localconfig.vdf`/`shortcuts.vdf` in memory and rewrites them on exit — **edits made while Steam is running can be silently lost**. `steam/process.rs` (a `/proc` scan for a running `steam` process) exists and is unit-tested, but **is not yet wired into the UI** — no warning banner actually shows before a save today. Close Steam manually before saving until this is connected.
- Before writing, copy the existing file to `<file>.bak-<timestamp>`.
- Write via temp-file-then-rename (atomic on the same filesystem) rather than truncating in place, so a crash mid-write can't corrupt the file.
- Both VDF writers (text and binary, `steam::vdf`) work by locating the byte span of just the target value and splicing in the replacement — they never reconstruct the rest of the file, so anything they don't understand is preserved by construction, not by best effort.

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

1. Tokenize (quote-aware, tracking each token's byte span in the original string) purely to *find where things are* — locate the token that is exactly `%command%`. **Deviation from plan:** the plan said to use the `shlex` crate for this; the implementation (`launchopts::parser`'s `tokenize_with_spans`) is a small hand-rolled tokenizer instead, specifically because step 3 below needs each token's exact byte offsets in the original string, which wasn't confidently available through `shlex`'s API. `shlex` is still a dependency (§7), just for a different, simpler job — validating the free-form "Custom gamescope options" field.
2. Everything before it is `prefix`, everything after it is `suffix`.
3. **`prefix` and `suffix` are stored and re-emitted as the original raw substrings of the input string, not rebuilt from re-joined tokens.** This is deliberate: re-joining tokens can normalize quoting/whitespace in ways that look equivalent but change the literal on-disk string. Since Steam users often hand-tune things like `WINEDLLOVERRIDES="dxgi=n,d3d11=n"` or `SteamDeck=0`, those substrings are treated as opaque and preserved byte-for-byte.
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

The table below is the full flag set pulled directly from gamescope's current `main.cpp` option table (checked against upstream master as of this plan), organized into the categories the UI will use. **Flag availability varies by gamescope version** — see §9 for the (not-yet-implemented) idea to make this version-aware rather than static.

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
│  Baldur's Gate 3    🔗   ▸   │ │  Output height         [ 1080        ] px   │  │
│  Cyberpunk 2077      🎮  ▸   │ │  Fullscreen            [x]                   │  │
│    ...                       │ └───────────────────────────────────────────┘  │
│                               │ ┌ Scaling & Filtering ─────────────────────────┐│
│                               │ │  Scaler                    ( auto       ▾ ) ││
│                               │ │  Filter                    ( fsr        ▾ ) ││
│                               │ │  FSR sharpness              ●────────── 8   ││
│                               │ └───────────────────────────────────────────┘  │
│                               │ ┌ Performance ─────────────────────────────────┐│
│                               │ │  ... (every category renders, all the time) ││
│                               │ ┌ HDR & Color / Input & Cursor / VR / ... ────┐│
│                               │ │  ...                                        ││
│                               ├──────────────────────────────────────────────┤
│                               │  gamescope -f --adaptive-sync -- %command%      │
│                               │                              [ Revert ] [ Save ]│
└─────────────────────────────┴──────────────────────────────────────────────────┘
```

- **Left panel** (`game_list_panel.rs`): search/filter box + scrollable list of games as single-line rows — installed games and non-Steam ("shortcut") games are merged into one list, distinguished by a 🔗 badge on shortcut rows; a 🎮 badge additionally marks rows whose gamescope config has already been loaded this session and is enabled; a `▸` chevron since selecting a row loads that game's detail on the right.
- **Right panel** (`detail_panel.rs`): master enable toggle in the header row. When off, the form below shows a single "Gamescope is disabled for this game" line but the in-memory config is retained so re-enabling doesn't lose prior edits. Categories render as Bottles-style **grouped cards** (title + framed row list) via a shared `group()` helper in `widgets.rs`, not bare `CollapsingHeader`s. **Deviation from plan:** the design called for only Window & Scaling expanded by default, with Performance/HDR/Input/Steam Integration collapsing to a one-line header and VR/Advanced tucked behind explicit "Show …" expanders — none of that collapsing was actually built. Every category (all 8, including VR and Advanced/Debug — around 70 fields total) renders unconditionally inside one scroll area today. It works, but it's a long scroll; implementing the collapsing behavior described above is on the roadmap (§10).
- **Deviation from plan:** small (2–3-way) `Choice` fields were meant to use linked segmented toggle buttons rather than a dropdown, matching Bottles' "Window Type" row. That threshold was never implemented — `widgets::option_row` renders every `Choice` field as an `egui::ComboBox` regardless of how many variants it has.
- The "Custom gamescope options" free-text row (§5's escape hatch) sits at the bottom of the scrollable form, not hidden inside Advanced, matching Bottles' placement of the same field.
- **The live command-line preview and the Save/Revert buttons are a `TopBottomPanel::bottom`, added before the scrollable category content — not part of the same scrolling region.** This was a real bug fix, not just a design choice: with everything in one panel, the unbounded category list (previous bullet) could grow tall enough to push the buttons below the visible window with no way to scroll down to them. Pinning them to their own bottom panel means egui reserves their space first, so they're always visible regardless of how long the category list gets.
- An **install picker** (`install_picker.rs`) shows when more than one Steam install (native/Flatpak) is detected, and a separate **account picker** (`user_picker.rs`) shows when the selected install has more than one Steam account (§3) — both block on a choice before the game list becomes usable. **Not yet built:** a Settings menu to reopen either picker later (e.g. to switch accounts mid-session); right now the choice only happens once, at startup.
- Save is disabled (greyed) until something changed; Revert discards in-memory edits and reloads from disk. Successful saves surface as a brief toast notification (bottom of window, auto-dismissing) rather than a blocking dialog — the same low-friction confirmation pattern Bottles uses for background operations. **Gap:** there's no "Steam is running" warning before save yet (§3).

---

## 7. Dependencies

| Crate | Purpose |
|---|---|
| `eframe` / `egui` | UI framework |
| `shlex` | validating the free-form "Custom gamescope options" field (`util::validate_shell_tokens`) |
| `serde` / `ron` | loading `gamescope_options.ron` |
| `anyhow` / `thiserror` | error handling |
| `directories` | resolving `$HOME` |
| `tempfile` *(dev-dependency)* | isolated throwaway directories for fixture-based tests (§8) |
| `proptest` *(dev-dependency, present but unused)* | added for the property-based round-trip fuzzing described in §8.3 — that test was never actually written, so this dependency isn't exercised by anything yet. Either write it or drop the dependency. |

**Deviations from the original plan:**
- **`keyvalues-parser` was dropped entirely.** The plan flagged its round-trip fidelity as an open risk worth spiking before committing to it. That question got resolved by not depending on it — `steam/vdf.rs` is a small hand-rolled codec (both the text and binary KeyValues variants) purpose-built for exactly what this app needs: read a tree, and surgically replace one value's bytes while leaving everything else untouched. See §2's "Design choice worth calling out."
- **`sysinfo` was dropped.** `steam/process.rs` checks for a running Steam process via a direct `/proc` scan instead — simple enough not to need a dependency, though as noted in §3 it isn't wired into the UI yet regardless.
- **`steamlocate` was considered** for install/library discovery but never adopted; `steam/locate.rs` + `steam/library.rs` turned out to cover what was needed directly.

---

## 8. Testing plan

Nothing in `steam/` or `launchopts/` should ever touch a real `$HOME` or a real Steam install during automated tests. Everything is exercised against synthetic, throwaway directory trees, using the same `STEAM_GAMESCOPE_TOOL_ROOT` override described in §3 that the real app uses for its manual-override picker — so tests run the exact same code paths a user's install would.

### 8.1 Fixture generation (`tests/support/fixture.rs`)

A small builder that programmatically lays out a Steam-shaped directory tree under a `tempfile::TempDir` (auto-deleted on drop, never touches the real filesystem outside the temp dir):

```rust
let fixture = FixtureSteamInstall::native()               // or ::flatpak(), builds the right root shape
    .with_user("100")                                      // an account ID, e.g. userdata/100/ — NOT a SteamID64
    .with_game("100", "620", "Portal 2",
        Some("gamescope -f -- %command%"))
    .with_game("100", "730", "CS2",
        Some("SteamDeck=0 %command%"))
    .with_game("100", "570", "Dota 2 (no launch opts)", None)
    .with_shortcut("100", 2357688734, "My Homebrew Game",
        Some("gamescope -h 2160 -H 1080 -- %command%"))
    .with_library_folder("extra_lib")                     // second steamapps mount, its own appmanifests
    .build();

let installs = steam::locate::find_steam_installs(Some(fixture.root_path())).unwrap();
```

Internally it writes real `loginusers.vdf`, `libraryfolders.vdf`, `appmanifest_<id>.acf`, `localconfig.vdf`, and (binary) `shortcuts.vdf` files matching the formats the app itself reads/writes — so fixtures are guaranteed to be structurally valid, and any drift in the codec would show up as a self-inconsistency, not silently pass. Being a builder (not a fixed set of files) means a new edge case is a one-line addition to a test, not a new checked-in file. **Deviation from plan:** tests pass the fixture root directly via `find_steam_installs`'s `cli_override` parameter rather than the `STEAM_GAMESCOPE_TOOL_ROOT` env var shown in the original plan — env vars are process-global and Rust runs tests in the same binary in parallel by default, so mutating one from multiple tests risked a race; passing it as a plain argument sidesteps that entirely.

**`.with_user("100")` writes `loginusers.vdf` keyed by a synthesized SteamID64 (`100 + 76561197960265728`), not by `"100"` directly** — modeling the real SteamID64-vs-account-ID split from §3 rather than (as an earlier version of this fixture did) using the same fake value on both sides of that relationship, which is exactly why the bug in §3 wasn't caught by this test suite the first time around.

Builder methods:
- `.with_user(account_id)` — supports **multiple accounts** in one fixture, to test that editing one account's data never touches another's `userdata/<id>/` subtree, and to exercise the account-picker flow (§6).
- `.with_game(account_id, appid, name, launch_options)` — `launch_options: Option<&str>` covers "no `LaunchOptions` key at all" (`None`) vs. "key present but empty" (`Some("")`) vs. any hand-written string, so every row of the round-trip table in §4 can be constructed directly.
- `.with_shortcut(account_id, appid, name, launch_options)` / `.with_shortcut_no_appid(account_id, name, launch_options)` — writes a binary `shortcuts.vdf` entry, with or without the `appid` field present (§3's second shortcuts bug — a shortcut must be discoverable either way).
- `.with_library_folder(path)` — adds a second/third library mount via `libraryfolders.vdf`, to test that games outside the default `steamapps/` are still discovered.
- `.with_orphan_app_in_config(account_id, appid, launch_options)` — writes a `localconfig.vdf` entry for an appid that has **no matching `appmanifest`** (uninstalled/config-only), to confirm it's excluded from the visible game list but its `LaunchOptions` value is preserved untouched on save (we only ever rewrite the one targeted appid node, never the whole apps subtree).

### 8.2 Golden fixtures

**Not implemented.** The plan called for a `tests/fixtures/golden/` directory of hand-authored, checked-in `localconfig.vdf` files for tricky formatting edge cases (irregular whitespace, unicode, a flag value starting with `-`, malformed input missing `--`), each with an expected post-edit output for byte-for-byte diffing. None of that exists — those specific cases ended up covered a different way instead: as inline unit tests next to the code (e.g. `flag_value_starting_with_dash_is_not_mistaken_for_a_flag` and `malformed_gamescope_without_separator_fails_closed` in `launchopts::parser`, and hand-built byte buffers for the binary format's edge cases in `steam::vdf`), which was simpler than maintaining separate checked-in fixture files for the same coverage. A real, checked-in golden file is still a good idea if a bug ever needs a literal reproduction case — just note that today there isn't one.

### 8.3 Test layers

1. **Pure unit tests** (`launchopts::parser`/`builder`, `gamescope::catalog`, `steam::vdf`, `steam::users`, `steam::library`, `steam::filters`) — no filesystem beyond `tempfile` temp dirs, just strings/structs/bytes in, strings/structs/bytes out. This is where the §4 round-trip table lives as literal test cases, alongside the binary-VDF codec tests (hand-built byte buffers modeling `shortcuts.vdf`) and the regression tests for both real-world bugs in §3 (SteamID64 conversion; a shortcut with no `appid` field).
2. **VDF round-trip tests** (`vdf_roundtrip.rs`) — load a fixture `localconfig.vdf`, mutate one key via `steam::localconfig`, save, and assert every *other* key is byte-identical to the original (proves we never touch unrelated data).
3. **End-to-end discovery integration tests** (`discovery_integration.rs`) — build a fixture, drive the real `steam::locate` → `steam::users` → `steam::library` → `steam::appmanifest` chain exactly as `app.rs` would at startup, asserting the resulting game list and users match what the builder was given. Includes the real-world regression test using the exact SteamID64/account-ID pair from the §3 bug report.
4. **`shortcuts.vdf` and multi-account integration tests** (`shortcuts_integration.rs`) — shortcuts read/written in isolation from installed games' `localconfig.vdf`; a shortcut with no `appid` field still appearing through the full `AppState` flow (not just the codec layer); and the account-picker flow (more than one account leaves `active_user` unset until `AppState::select_user` is called, and switching accounts swaps in that account's shortcuts rather than mixing accounts' data).
5. **Property-based round-trip check — planned, not implemented.** The idea (generate arbitrary env-var-looking prefixes/gamescope flags/suffix args and assert disable→enable→disable is idempotent) is still a good one for catching "did we lose someone's flags" as the parser evolves, beyond the fixed example table. `proptest` is in `Cargo.toml` as a dev-dependency for this but nothing uses it yet.
6. **Manual/exploratory QA against test mode** — since `ui/` renders real egui widgets, it isn't practically unit-testable end-to-end. The mitigation is that `ui/` stays thin (widgets read/write `GamescopeInvocation` and call into `gamescope::options`/`launchopts`/`AppState`, no business logic of its own), and the actual app binary is run against a fixture root for manual verification:
   ```
   cargo run -- --steam-root /path/to/fixture
   ```
   (or `STEAM_GAMESCOPE_TOOL_ROOT=/path/to/fixture cargo run`). Because this points at throwaway fixture files instead of a real Steam config, it's safe to click through every toggle/category/save/revert without risking the developer's actual Steam setup. In practice, real bugs so far were found by testing against an actual Steam install (not a synthetic fixture) and inspecting a copy of the real file — see `debug/` below.

### 8.4 Debugging against a real file

`debug/` (gitignored) is scratch space for a real, exported Steam config file — e.g. a copy of an actual `shortcuts.vdf` — used to check an assumption about file structure directly instead of guessing from documentation. This is how both real-world bugs in §3 were actually found: a standalone script mirroring the Rust parser's exact logic was run against the real file to confirm/rule out the codec itself, and a hex dump (`od -A d -t x1z`) cross-referenced against the parser's byte-offset tracing pinned down exactly where an assumption (that a shortcut always has an `appid` field) didn't hold. Worth reaching for this again before re-guessing at any other file-format assumption in this project — it's much faster than iterating blind.

### 8.5 Failure-mode tests — planned, not implemented

These were in the original plan and are still worth having, but none of them exist yet:
- **Read-only/failed write**: confirm a failed save leaves the original file and its `.bak-*` untouched — no partial/truncated file.
- **Malformed VDF on load**: a truncated/corrupt file should produce a clear load error surfaced in the UI, never a panic.
- **Concurrent Steam process**: `steam::process::FakeProcessCheck` exists specifically to let a test inject "Steam is running" without a real process, but nothing calls it yet — partly because there's no save-warning banner in the UI to test against either (§3).

## 9. Open questions / things to verify

- Exact accepted values for `--virtual-connector-strategy` and the numeric meanings of `--default-touch-mode 0-4` are still unconfirmed — check against `gamescope --help` output from an installed build, or the man page, before finalizing those two dropdowns.
- Gamescope flags differ across versions. Worth having the app shell out to `gamescope --version` (or `--help`) at startup and grey out / hide catalog entries the installed binary doesn't support, rather than assuming the catalog is always accurate. Still just an idea, not started.
- Whether to support editing games that live in a Steam library on a **second Steam install of a different kind** (e.g., native Steam but a library folder that's actually shared with a Flatpak install) — probably fine since library folders are just paths, but untested.
- **The binary `shortcuts.vdf` codec (§3, §7) has only been checked against one real-world file.** It self-tests against hand-built synthetic buffers, plus that one real sample, but a different Steam version, a third-party shortcut-adding tool, or a field type this app doesn't handle yet (only string/int32/nested-object are supported; anything else is rejected outright, see `steam::vdf`) could still behave differently. If a shortcut still doesn't show up correctly, the `debug/`-plus-hex-dump approach in §8.4 is the fastest way to check why.
- "Game vs. tool" filtering (`steam::filters`, §3) is a heuristic (known appids + name-prefix matching), not a structural read of Steam's real app-type metadata (which lives in the binary `appinfo.vdf` cache — not parsed here). It'll miss anything that doesn't match those patterns.

## 10. Roadmap (post-v1)

Everything below is genuinely not built yet:

- **Category collapsing in the detail panel** (§6.2) — only Window & Scaling expanded by default, others collapsed, VR/Advanced behind explicit "Show …" expanders, as originally designed. Today all 8 categories always render.
- **Wire the "Steam is running" warning into the UI** (§1, §3) — `steam::process` already does the detection; it just isn't called from anywhere in `app.rs`/`ui/` yet.
- **A "TEST MODE" indicator** when `InstallKind::Override` is active (§3), so pointing the app at a fixture/test root is never silently indistinguishable from a real install.
- **A Settings screen** to reopen the install/account pickers after startup (switch accounts, change Steam root) — right now that choice only happens once.
- Segmented toggle buttons for small (2–3 variant) `Choice` fields instead of always using a dropdown (§6.2) — a cosmetic Bottles-alignment item, not a functional gap.
- Avoid cloning the whole gamescope catalog every frame in `detail_panel.rs` (marked with a `// TODO` in the code) — fine at ~70 entries, worth revisiting if the catalog grows a lot or the redraw cost becomes noticeable.
- Presets ("Steam Deck-like", "Performance", "HDR showcase") that fill the form in one click, then remain editable.
- Import/export a single game's gamescope config as a shareable snippet.
- Batch apply across many games at once ("enable gamescope + these flags for every game tagged X") — multi-*account* support (picking which one to edit) is done; this would be multi-*game* batch editing within an account, which is a different, larger feature.
