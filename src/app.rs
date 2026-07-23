use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::gamescope::{self, OptionSpec};
use crate::launchopts::{self, ParsedLaunchOptions};
use crate::steam::{self, GameEntry, GameSource, SteamInstall, SteamUser};
use crate::ui;

pub struct GameEditorState {
    pub original: String,
    pub parsed: ParsedLaunchOptions,
    pub dirty: bool,
}

/// All application state, independent of egui (README §2: `ui/` stays thin
/// and calls into this rather than owning business logic, so it's testable
/// without spinning up a real window — see README §8.3).
pub struct AppState {
    pub catalog: Vec<OptionSpec>,
    pub installs: Vec<SteamInstall>,
    pub install: Option<SteamInstall>,
    /// Every Steam account found on the selected install (README: multi-account support).
    pub users: Vec<SteamUser>,
    /// `None` while ambiguous (more than one account and none chosen yet) —
    /// the UI shows a picker in that case rather than guessing.
    pub active_user: Option<SteamUser>,
    pub games: Vec<GameEntry>,
    pub startup_error: Option<String>,
    /// Non-fatal: set if `shortcuts.vdf` existed but failed to parse. Kept
    /// separate from `startup_error` so a shortcuts.vdf problem can't hide
    /// the installed-games list, which loads independently.
    pub shortcuts_warning: Option<String>,
    pub search_query: String,
    pub selected_appid: Option<String>,
    pub editors: HashMap<String, GameEditorState>,
    pub toasts: ui::toast::ToastQueue,
}

impl AppState {
    pub fn new(steam_root_override: Option<&Path>) -> Self {
        let catalog = gamescope::catalog::load_embedded().unwrap_or_default();
        let installs = steam::locate::find_steam_installs(steam_root_override).unwrap_or_default();

        let mut state = Self {
            catalog,
            installs: installs.clone(),
            install: None,
            users: Vec::new(),
            active_user: None,
            games: Vec::new(),
            startup_error: None,
            shortcuts_warning: None,
            search_query: String::new(),
            selected_appid: None,
            editors: HashMap::new(),
            toasts: ui::toast::ToastQueue::default(),
        };

        match installs.len() {
            0 => {
                state.startup_error = Some(
                    "No Steam install detected (README §3). Set STEAM_GAMESCOPE_TOOL_ROOT to point \
                     at a fixture or a real Steam root, or pass --steam-root."
                        .to_string(),
                );
            }
            1 => state.select_install(installs.into_iter().next().expect("len == 1")),
            _ => {} // README §3: ambiguous — user picks via the install picker
        }

        state
    }

    pub fn select_install(&mut self, install: SteamInstall) {
        match Self::load_users_and_installed_games(&install) {
            Ok((users, games)) => {
                self.startup_error = None;
                // Zero-friction for the common case (one account); ambiguous
                // otherwise — the UI shows a picker rather than guessing
                // which account's data to edit (user request: multi-account
                // support). `active_user` starts unset either way; the
                // single-user case is finished immediately below via
                // `select_user`, which also merges in that user's shortcuts.
                self.users = users;
                self.games = games;
                self.active_user = None;
            }
            Err(e) => self.startup_error = Some(e.to_string()),
        }
        self.install = Some(install);

        if self.users.len() == 1 {
            self.select_user(self.users[0].clone());
        }
    }

    /// User-independent half of startup: which accounts exist, and the
    /// installed-games scan (README: `appmanifest_*.acf` isn't per-user).
    fn load_users_and_installed_games(install: &SteamInstall) -> anyhow::Result<(Vec<SteamUser>, Vec<GameEntry>)> {
        let users = steam::users::list_users(&install.root)?;

        let mut games = Vec::new();
        for folder in steam::library::list_library_folders(&install.root)? {
            games.extend(steam::appmanifest::scan_library_folder(&folder)?);
        }
        // Compatibility tools/runtimes (Proton builds, Steam Linux Runtime,
        // redistributables, SteamVR) show up as ordinary appmanifest entries
        // too; gamescope options don't apply to them, so hide them (README §3/§9).
        games.retain(|g| !steam::filters::is_likely_non_game(&g.appid, &g.name));
        games.sort_by(|a, b| a.name.cmp(&b.name));

        Ok((users, games))
    }

    /// Chooses which Steam account's data to edit — called automatically for
    /// the single-account case, or from the account picker when there's more
    /// than one. Merges that account's non-Steam ("shortcut") games into the
    /// game list, since those are per-user (README: multi-account support).
    pub fn select_user(&mut self, user: SteamUser) {
        self.games.retain(|g| g.source != GameSource::Shortcut);
        self.shortcuts_warning = None;

        if let Some(install) = &self.install {
            // Deliberately *not* propagated as a hard error: shortcuts.vdf is
            // a binary format this app can't yet fully verify against every
            // Steam version, so a problem reading it shouldn't hide the
            // already-scanned installed games — it's reported separately.
            match steam::shortcuts::list_shortcuts(&install.root, &user.steam_id3) {
                Ok(found) => {
                    for shortcut in found {
                        self.games.push(GameEntry {
                            appid: shortcut.id,
                            name: shortcut.name,
                            installdir: String::new(),
                            source: GameSource::Shortcut,
                        });
                    }
                    self.games.sort_by(|a, b| a.name.cmp(&b.name));
                }
                Err(e) => self.shortcuts_warning = Some(format!("Couldn't read shortcuts.vdf: {e:#}")),
            }
        }

        self.active_user = Some(user);
    }

    /// Lazily load and parse a game's Launch Options the first time it's selected.
    pub fn ensure_editor_loaded(&mut self, appid: &str) {
        if self.editors.contains_key(appid) {
            return;
        }
        let (Some(install), Some(user)) = (&self.install, &self.active_user) else {
            return;
        };
        let Some(source) = self.games.iter().find(|g| g.appid == appid).map(|g| g.source) else {
            return;
        };

        let load_result = match source {
            GameSource::Installed => steam::localconfig::get_launch_options(&install.root, &user.steam_id3, appid),
            GameSource::Shortcut => steam::shortcuts::get_launch_options(&install.root, &user.steam_id3, appid),
        };
        let original = load_result.ok().flatten().unwrap_or_else(|| "%command%".to_string());

        let parsed = launchopts::parse(&original, &self.catalog).unwrap_or_default();

        self.editors.insert(appid.to_string(), GameEditorState { original, parsed, dirty: false });
    }

    pub fn save_selected(&mut self) {
        let Some(appid) = self.selected_appid.clone() else { return };
        let (Some(install), Some(user)) = (&self.install, &self.active_user) else {
            return;
        };
        let Some(source) = self.games.iter().find(|g| g.appid == appid).map(|g| g.source) else {
            return;
        };
        let Some(editor) = self.editors.get_mut(&appid) else { return };

        let rebuilt = launchopts::build(&editor.parsed, &self.catalog);
        let save_result = match source {
            GameSource::Installed => {
                steam::localconfig::set_launch_options(&install.root, &user.steam_id3, &appid, &rebuilt)
            }
            GameSource::Shortcut => {
                steam::shortcuts::set_launch_options(&install.root, &user.steam_id3, &appid, &rebuilt)
            }
        };
        match save_result {
            Ok(()) => {
                editor.original = rebuilt;
                editor.dirty = false;
                self.toasts.push("Saved");
            }
            Err(e) => self.toasts.push(format!("Save failed: {e}")),
        }
    }

    pub fn revert_selected(&mut self) {
        let Some(appid) = self.selected_appid.clone() else { return };
        let catalog = self.catalog.clone();
        let Some(editor) = self.editors.get_mut(&appid) else { return };
        editor.parsed = launchopts::parse(&editor.original, &catalog).unwrap_or_default();
        editor.dirty = false;
    }
}

pub struct GamescopeToolApp {
    pub state: AppState,
}

impl GamescopeToolApp {
    pub fn new(cc: &eframe::CreationContext<'_>, steam_root_override: Option<&Path>) -> Self {
        ui::theme::apply(&cc.egui_ctx);
        Self { state: AppState::new(steam_root_override) }
    }
}

impl eframe::App for GamescopeToolApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ui::install_picker::maybe_show(ctx, &mut self.state);
        ui::user_picker::maybe_show(ctx, &mut self.state);
        ui::game_list_panel::show(ctx, &mut self.state);
        ui::detail_panel::show(ctx, &mut self.state);
        self.state.toasts.show(ctx);
    }
}

/// Entry point called from `main.rs`. `steam_root_override` comes from a
/// `--steam-root <path>` CLI flag (README §3, §8): the same seam used for
/// pointing the whole app at a test fixture instead of a real Steam install.
pub fn run(steam_root_override: Option<PathBuf>) -> eframe::Result<()> {
    let native_options = eframe::NativeOptions::default();
    eframe::run_native(
        "Steam Gamescope Tool",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(GamescopeToolApp::new(cc, steam_root_override.as_deref())))
        }),
    )
}
