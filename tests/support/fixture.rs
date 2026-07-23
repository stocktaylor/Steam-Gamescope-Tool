// Each `tests/*.rs` file is compiled as its own separate crate and only
// exercises a subset of this shared builder's API, so per-binary "never
// used" warnings here are expected noise, not a real problem.
#![allow(dead_code)]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

/// Programmatically lays out a throwaway, Steam-shaped directory tree under a
/// `tempfile::TempDir` for tests (README §8.1) — no automated test should
/// ever touch a real `$HOME` or Steam install.
pub struct FixtureSteamInstall {
    dir: TempDir,
    root: PathBuf,
    users: Vec<String>,
    /// (steam_id3, appid, name, launch_options) — writes an appmanifest too.
    games: Vec<(String, String, String, Option<String>)>,
    /// (steam_id3, appid, launch_options) — config-only, no appmanifest, so
    /// it's excluded from the visible game list but must round-trip untouched.
    orphan_configs: Vec<(String, String, Option<String>)>,
    extra_library_dirs: Vec<PathBuf>,
    /// (steam_id3, appid, name, launch_options) — non-Steam ("shortcut")
    /// games, written to a binary `shortcuts.vdf`, a completely different
    /// file/format from appmanifest+localconfig. `appid: None` simulates a
    /// shortcut with no `appid` field at all (older Steam / third-party
    /// writers) — the app identifies shortcuts by position
    /// (`"shortcut:0"`, `"shortcut:1"`, in the order they're added here)
    /// specifically so that's not a problem — see `steam::shortcuts`.
    shortcuts: Vec<(String, Option<u32>, String, Option<String>)>,
}

impl FixtureSteamInstall {
    /// The install-kind "shape" (native vs. flatpak) only matters to
    /// `steam::locate`'s path *guessing*; once a root is handed to the rest
    /// of `steam::*` directly (as tests do via `STEAM_GAMESCOPE_TOOL_ROOT`),
    /// the internal layout is identical either way (README §3), so both
    /// constructors build the same tree.
    pub fn native() -> Self {
        Self::new()
    }

    pub fn flatpak() -> Self {
        Self::new()
    }

    fn new() -> Self {
        let dir = TempDir::new().expect("create temp dir for fixture");
        let root = dir.path().to_path_buf();
        fs::create_dir_all(root.join("config")).unwrap();
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(root.join("userdata")).unwrap();
        Self {
            dir,
            root,
            users: Vec::new(),
            games: Vec::new(),
            orphan_configs: Vec::new(),
            extra_library_dirs: Vec::new(),
            shortcuts: Vec::new(),
        }
    }

    pub fn with_user(mut self, steam_id3: impl Into<String>) -> Self {
        let steam_id3 = steam_id3.into();
        fs::create_dir_all(self.root.join(format!("userdata/{steam_id3}/config"))).unwrap();
        self.users.push(steam_id3);
        self
    }

    pub fn with_game(
        mut self,
        steam_id3: impl Into<String>,
        appid: impl Into<String>,
        name: impl Into<String>,
        launch_options: Option<&str>,
    ) -> Self {
        self.games.push((
            steam_id3.into(),
            appid.into(),
            name.into(),
            launch_options.map(str::to_string),
        ));
        self
    }

    pub fn with_orphan_app_in_config(
        mut self,
        steam_id3: impl Into<String>,
        appid: impl Into<String>,
        launch_options: Option<&str>,
    ) -> Self {
        self.orphan_configs
            .push((steam_id3.into(), appid.into(), launch_options.map(str::to_string)));
        self
    }

    pub fn with_shortcut(
        mut self,
        steam_id3: impl Into<String>,
        appid: u32,
        name: impl Into<String>,
        launch_options: Option<&str>,
    ) -> Self {
        self.shortcuts.push((
            steam_id3.into(),
            Some(appid),
            name.into(),
            launch_options.map(str::to_string),
        ));
        self
    }

    /// Same as `with_shortcut`, but writes no `appid` field at all — the
    /// scenario that used to make a manually-added, non-Steam game invisible
    /// to this app (README/steam::shortcuts).
    pub fn with_shortcut_no_appid(
        mut self,
        steam_id3: impl Into<String>,
        name: impl Into<String>,
        launch_options: Option<&str>,
    ) -> Self {
        self.shortcuts.push((steam_id3.into(), None, name.into(), launch_options.map(str::to_string)));
        self
    }

    pub fn with_library_folder(mut self, subdir: impl Into<String>) -> Self {
        let path = self.root.join(subdir.into());
        fs::create_dir_all(path.join("steamapps")).unwrap();
        self.extra_library_dirs.push(path);
        self
    }

    pub fn build(self) -> BuiltFixture {
        write_loginusers(&self.root, &self.users);
        write_library_folders(&self.root, &self.extra_library_dirs);

        let mut per_user_apps: HashMap<String, Vec<(String, Option<String>)>> = HashMap::new();

        for (steam_id3, appid, name, launch_options) in &self.games {
            write_appmanifest(&self.root, appid, name);
            per_user_apps
                .entry(steam_id3.clone())
                .or_default()
                .push((appid.clone(), launch_options.clone()));
        }
        for (steam_id3, appid, launch_options) in &self.orphan_configs {
            per_user_apps
                .entry(steam_id3.clone())
                .or_default()
                .push((appid.clone(), launch_options.clone()));
        }

        for steam_id3 in &self.users {
            let apps = per_user_apps.get(steam_id3).cloned().unwrap_or_default();
            write_localconfig(&self.root, steam_id3, &apps);
        }

        let mut per_user_shortcuts: HashMap<String, Vec<(Option<u32>, String, Option<String>)>> = HashMap::new();
        for (steam_id3, appid, name, launch_options) in &self.shortcuts {
            per_user_shortcuts
                .entry(steam_id3.clone())
                .or_default()
                .push((*appid, name.clone(), launch_options.clone()));
        }
        for (steam_id3, shortcuts) in &per_user_shortcuts {
            write_shortcuts_vdf(&self.root, steam_id3, shortcuts);
        }

        BuiltFixture { _dir: self.dir, root: self.root }
    }
}

pub struct BuiltFixture {
    _dir: TempDir,
    root: PathBuf,
}

impl BuiltFixture {
    pub fn root_path(&self) -> &Path {
        &self.root
    }
}

/// Must match `steam::users::STEAM_ID64_ACCOUNT_BASE` — `loginusers.vdf` is
/// keyed by SteamID64, which is *not* the same number as the account ID
/// `userdata/<id>/` folders use (real-world bug: see `steam::users` tests).
/// Fixtures deliberately use this real offset rather than the bare
/// `steam_id3` as the login key, so tests actually exercise that conversion
/// instead of silently matching on the same (wrong) value on both sides.
const STEAM_ID64_ACCOUNT_BASE: u64 = 76561197960265728;

fn write_loginusers(root: &Path, users: &[String]) {
    let mut contents = String::from("\"users\"\n{\n");
    for (i, steam_id3) in users.iter().enumerate() {
        let most_recent = if i == 0 { "1" } else { "0" };
        let steam_id64 = steam_id3.parse::<u64>().expect("test steam_id3 must be numeric") + STEAM_ID64_ACCOUNT_BASE;
        contents.push_str(&format!(
            "\t\"{steam_id64}\"\n\t{{\n\t\t\"AccountName\"\t\t\"tester{i}\"\n\t\t\"MostRecent\"\t\t\"{most_recent}\"\n\t}}\n"
        ));
    }
    contents.push_str("}\n");
    fs::write(root.join("config/loginusers.vdf"), contents).unwrap();
}

fn write_library_folders(root: &Path, extra_dirs: &[PathBuf]) {
    if extra_dirs.is_empty() {
        return;
    }
    let mut contents = String::from("\"libraryfolders\"\n{\n");
    for (i, dir) in extra_dirs.iter().enumerate() {
        // Library dirs live under the temp root's own path, which typically
        // won't contain quotes/backslashes, but escape defensively anyway.
        let escaped = dir.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
        contents.push_str(&format!("\t\"{i}\"\n\t{{\n\t\t\"path\"\t\t\"{escaped}\"\n\t}}\n"));
    }
    contents.push_str("}\n");
    fs::write(root.join("steamapps/libraryfolders.vdf"), contents).unwrap();
}

fn write_appmanifest(root: &Path, appid: &str, name: &str) {
    let contents = format!(
        "\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n"
    );
    fs::write(root.join(format!("steamapps/appmanifest_{appid}.acf")), contents).unwrap();
}

fn write_localconfig(root: &Path, steam_id3: &str, apps: &[(String, Option<String>)]) {
    let mut apps_block = String::new();
    for (appid, launch_options) in apps {
        match launch_options {
            Some(value) => {
                let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
                apps_block.push_str(&format!(
                    "\t\t\t\t\t\"{appid}\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{escaped}\"\n\t\t\t\t\t}}\n"
                ));
            }
            None => {
                apps_block.push_str(&format!("\t\t\t\t\t\"{appid}\"\n\t\t\t\t\t{{\n\t\t\t\t\t}}\n"));
            }
        }
    }

    let contents = format!(
        "\"UserLocalConfigStore\"\n{{\n\t\"Software\"\n\t{{\n\t\t\"Valve\"\n\t\t{{\n\t\t\t\"Steam\"\n\t\t\t{{\n\t\t\t\t\"apps\"\n\t\t\t\t{{\n{apps_block}\t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t}}\n}}\n"
    );
    fs::write(root.join(format!("userdata/{steam_id3}/config/localconfig.vdf")), contents).unwrap();
}

/// Binary-VDF encoder matching `steam::vdf`'s `parse_binary` (README, binary
/// VDF section): `0x00 key\0 <fields> 0x08` for objects, `0x01 key\0 val\0`
/// for strings, `0x02 key\0 <4 LE bytes>` for int32.
fn write_shortcuts_vdf(root: &Path, steam_id3: &str, shortcuts: &[(Option<u32>, String, Option<String>)]) {
    let mut buf = Vec::new();
    buf.push(0x00);
    push_binary_cstring(&mut buf, "shortcuts");

    for (index, (appid, name, launch_options)) in shortcuts.iter().enumerate() {
        buf.push(0x00);
        push_binary_cstring(&mut buf, &index.to_string());

        buf.push(0x01);
        push_binary_cstring(&mut buf, "AppName");
        push_binary_cstring(&mut buf, name);

        buf.push(0x01);
        push_binary_cstring(&mut buf, "LaunchOptions");
        push_binary_cstring(&mut buf, launch_options.as_deref().unwrap_or(""));

        if let Some(appid) = appid {
            buf.push(0x02);
            push_binary_cstring(&mut buf, "appid");
            buf.extend_from_slice(&appid.to_le_bytes());
        }

        buf.push(0x08); // close this shortcut
    }

    buf.push(0x08); // close "shortcuts"
    buf.push(0x08); // close root

    fs::create_dir_all(root.join(format!("userdata/{steam_id3}/config"))).unwrap();
    fs::write(root.join(format!("userdata/{steam_id3}/config/shortcuts.vdf")), buf).unwrap();
}

fn push_binary_cstring(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(s.as_bytes());
    buf.push(0);
}
