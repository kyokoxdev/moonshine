use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::settings::{self, DEFAULT, SETTINGS};

pub const GAME_EXE: &str = "game_scarlett_master.exe";
pub const THEME_TOKENS: &[&str] = &[
    "bg",
    "bg-elevated",
    "surface",
    "surface-hover",
    "border",
    "border-strong",
    "fg",
    "fg-muted",
    "fg-subtle",
    "accent",
    "accent-fg",
    "ok",
    "warn",
    "danger",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Paths {
    pub game_dir: PathBuf,
    pub larp_exe: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub bindings: PathBuf,
    pub shader_replace: PathBuf,
    /// Extra mods folder (`LARP_MODS_DIR`), searched before `mods` beside vodka.exe.
    pub mods_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayStationInput {
    #[default]
    Auto,
    Native,
    Sdl,
}

// Read the old checkbox only when the new selection is absent. A serde
// alias would reject configs containing both keys as a duplicate field.
mod ds_input {
    use super::PlayStationInput;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PlayStationInput, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct SavedInput {
            ds_input: Option<PlayStationInput>,
            #[serde(default)]
            ds_prefer_native: bool,
        }
        let saved = SavedInput::deserialize(deserializer)?;
        Ok(saved.ds_input.unwrap_or(if saved.ds_prefer_native {
            PlayStationInput::Native
        } else {
            PlayStationInput::Auto
        }))
    }

    pub fn serialize<S: Serializer>(mode: &PlayStationInput, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([("dsInput", mode)])
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LaunchOptions {
    pub console: String,
    pub resolution: String,
    pub skip_intro: bool,
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    /// `LARP_CARD_OVER_MOST`: how far streamed textures thin while the card is past its target
    /// (2-4; default: 3 on cards under 7 GB, else 2).
    pub card_over_most: String,
    pub kept_mips_mb: Option<u64>,
    pub ultimate_edition: bool,
    pub bonus_pack: bool,
    pub dlss_preset: String,
    pub dlss_int8: String,
    pub rt: String,
    pub mip_bias: Option<f32>,
    /// `LARP_MAX_ANISO`: the most anisotropic taps of the title's samplers (1-16; none: 16).
    pub max_aniso: Option<u32>,
    /// `LARP_DYN_LOD`: object detail distance that follows the frame rate,
    /// as `low,high,min,max` (see [`dyn_lod_valid`]); `off` leaves it unset.
    pub dyn_lod: String,
    /// `LARP_VRS`: variable rate shading mode; `off` leaves it unset.
    pub vrs: String,
    /// `LARP_EVEN_PACE=1`: even out frames below the frame cap; off leaves it unset.
    pub even_pace: bool,
    /// `LARP_RT_OFF_SKIP`: what ray work is skipped with `LARP_RT=off`;
    /// `default` leaves it unset (probes, cache and skinning).
    pub rt_off_skip: String,
    /// Zero lets the runtime choose based on the available CPU threads.
    pub subrender_workers: u8,
    pub lazy_pipelines: bool,
    pub prepare_mode: String,
    pub perf_overlay: bool,
    pub hide_pipeline_banner: bool,
    pub auto_minimize: bool,
    pub auto_runtimes: bool,
    pub game_language: String,
    pub ultrawide: bool,
    pub disable_native_mods: bool,
    pub allow_tearing: bool,
    pub vsync: bool,
    pub async_compute: bool,
    pub weather_fix: bool,
    /// Restore missing rainfall during free roam.
    pub rain_fix: bool,
    pub gpu_crash_diagnostics: bool,
    /// Off sets `LARP_PROMOTED_ROW_ZERO=0`: the NVIDIA material flicker fix (VODKA #3213) is left out.
    pub nvidia_flicker_fix: bool,
    #[serde(flatten, with = "ds_input")]
    pub ds_input: PlayStationInput,
    pub ds_triggers: bool,
    pub ds_trigger_strength: String,
    pub ds_lightbar: String,
    pub ds_haptics: bool,
    pub dstorage_cache_gb: Option<u64>,
    pub use_mfg_unlocker: bool,
    pub mfg_unlocker: PathBuf,
}

/// The texture thinning levels the launcher offers (`LARP_CARD_OVER_MOST`).
pub(crate) const CARD_OVER_MOSTS: [&str; 4] = [DEFAULT, "2", "3", "4"];

impl LaunchOptions {
    /// Strips machine- and user-local fields (DLL path, DLC entitlements,
    /// language, mod/debug/window preferences) so shared profiles carry only
    /// portable graphics and input tuning.
    pub(crate) fn portable(&self) -> Self {
        let defaults = Self::default();
        Self {
            mfg_unlocker: defaults.mfg_unlocker,
            ultimate_edition: defaults.ultimate_edition,
            bonus_pack: defaults.bonus_pack,
            game_language: defaults.game_language,
            disable_native_mods: defaults.disable_native_mods,
            auto_minimize: defaults.auto_minimize,
            auto_runtimes: defaults.auto_runtimes,
            gpu_crash_diagnostics: defaults.gpu_crash_diagnostics,
            ..self.clone()
        }
    }

    /// Re-applies this machine's local and DLC fields onto a selected or
    /// imported profile so switching/deleting never drops entitlements or
    /// overwrites local paths.
    pub(crate) fn with_local_from(&self, local: &Self) -> Self {
        Self {
            mfg_unlocker: local.mfg_unlocker.clone(),
            ultimate_edition: local.ultimate_edition,
            bonus_pack: local.bonus_pack,
            game_language: local.game_language.clone(),
            disable_native_mods: local.disable_native_mods,
            auto_minimize: local.auto_minimize,
            auto_runtimes: local.auto_runtimes,
            gpu_crash_diagnostics: local.gpu_crash_diagnostics,
            ..self.clone()
        }
    }
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            console: "series-s".into(),
            resolution: DEFAULT.into(),
            skip_intro: true,
            stream_budget: None,
            card_budget: None,
            card_over_most: DEFAULT.into(),
            kept_mips_mb: None,
            ultimate_edition: false,
            bonus_pack: false,
            dlss_preset: DEFAULT.into(),
            dlss_int8: "off".into(),
            rt: "hardware".into(),
            mip_bias: None,
            max_aniso: None,
            dyn_lod: "off".into(),
            vrs: "off".into(),
            even_pace: false,
            rt_off_skip: DEFAULT.into(),
            subrender_workers: 0,
            lazy_pipelines: false,
            prepare_mode: "full".into(),
            perf_overlay: false,
            hide_pipeline_banner: false,
            auto_minimize: true,
            auto_runtimes: true,
            game_language: "auto".into(),
            ultrawide: false,
            disable_native_mods: false,
            allow_tearing: true,
            vsync: false,
            async_compute: true,
            weather_fix: false,
            rain_fix: false,
            gpu_crash_diagnostics: false,
            nvidia_flicker_fix: true,
            ds_input: PlayStationInput::Auto,
            ds_triggers: true,
            ds_trigger_strength: "strong".into(),
            ds_lightbar: "dynamic".into(),
            ds_haptics: true,
            dstorage_cache_gb: None,
            use_mfg_unlocker: true,
            mfg_unlocker: PathBuf::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Theme {
    pub preset: String,
    pub colors: settings::Values,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: "ember".into(),
            colors: Default::default(),
        }
    }
}

pub(crate) use crate::platform::system_language;
fn default_language() -> String {
    "auto".into()
}

// Shared with the importer's validation hints.
pub(crate) const CONSOLES: &[&str] = &["series-x", "series-s"];
pub(crate) const DLSS_PRESETS: &[&str] = &["default", "M", "L", "K", "J", "E", "D", "C", "B", "A"];
pub(crate) const DLSS_INT8_MODES: &[&str] = &[
    "off", "auto-precision", "auto-performance", "m-int8", "m-perf", "l-int8", "l-perf",
];
pub(crate) const PREPARE_MODES: &[&str] = &["full", "balanced", "fast"];
pub(crate) const MAX_BUDGET_MB: u64 = u64::MAX >> 20;
pub(crate) const MAX_CACHE_GB: u64 = u64::MAX >> 30;

pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "auto", "ar", "en", "zh-CN", "zh-TW", "es", "pt-BR", "fr", "de", "ru", "it", "pl", "tr", "ja", "ko",
];

pub const SUPPORTED_GAME_LANGUAGES: &[&str] = &[
    "auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU",
    "pl-PL", "ko-KR", "zh-CN", "zh-TW",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct SettingsProfile {
    pub launch: LaunchOptions,
    pub settings: settings::Values,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Config {
    #[cfg(target_os = "linux")]
    pub(crate) linux: crate::platform::Options,
    pub paths: Paths,
    pub launch: LaunchOptions,
    // The active profile lives in launch + settings.ini. Only inactive copies go in profiles.
    #[serde(rename = "activeProfile", alias = "active_profile")]
    pub active_profile: String,
    pub profiles: BTreeMap<String, SettingsProfile>,
    pub theme: Theme,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(rename = "rememberWindowState")]
    pub remember_window_state: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            linux: Default::default(),
            paths: Paths::default(),
            launch: LaunchOptions::default(),
            active_profile: "Default".into(),
            profiles: BTreeMap::new(),
            theme: Theme::default(),
            language: default_language(),
            remember_window_state: true,
        }
    }
}

impl Config {
    pub fn initial(base: &Path) -> Self {
        let mut config = crate::platform::initial(base);
        config.migrate_profiles();
        config
    }

    pub(crate) fn migrate_profiles(&mut self) -> bool {
        if self.active_profile != "Default" {
            return false;
        }
        // Do not rewrite an untouched legacy config just to add profile metadata.
        let data = &self.paths.data_dir;
        let customized = self.launch.portable() != LaunchOptions::default()
            || (!data.as_os_str().is_empty()
                && settings::load(data).map_or(true, |values| !values.is_empty()));
        if customized {
            self.active_profile = (1..)
                .map(|index| format!("Profile {index}"))
                .find(|name| !self.profiles.keys().any(|key| key.eq_ignore_ascii_case(name)))
                .expect("a free profile name");
        }
        customized
    }

    /// Read saved settings without migrating anything. Updates use this while they
    /// own settings, and window restoration uses it before bootstrap takes the lock.
    pub fn read_saved(base: &Path) -> Result<Option<Self>> {
        let path = base.join("launcher-config.json");
        match fs::read_to_string(&path) {
            Ok(json) => {
                // Windows editors may add a UTF-8 byte order mark on each save.
                serde_json::from_str(json.trim_start_matches('\u{feff}'))
                    .map(Some)
                    .with_context(|| format!("Reading {}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("Opening {}", path.display())),
        }
    }

    pub fn load(base: &Path) -> Result<Self> {
        match Self::read_saved(base)? {
            Some(mut config) => {
                #[cfg(target_os = "linux")]
                crate::platform::Environment::capture().populate(&mut config)?;
                let beside = env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(Path::to_owned));
                let mut dirty = crate::platform::migrate_core(&mut config.paths, beside.as_deref());
                let workers = config.launch.subrender_workers;
                if workers != 0 && !(5..=8).contains(&workers) {
                    config.launch.subrender_workers = workers.clamp(5, 8);
                    dirty = true;
                }
                if !SUPPORTED_LANGUAGES.contains(&config.language.as_str()) {
                    config.language = default_language();
                    dirty = true;
                }
                if !SUPPORTED_GAME_LANGUAGES.contains(&config.launch.game_language.as_str()) {
                    config.launch.game_language = "auto".into();
                    dirty = true;
                }
                if config.migrate_profiles() || dirty {
                    let _ = config.save(base);
                }
                Ok(config)
            }
            None => {
                crate::platform::ready(base)?;
                Ok(Self::initial(base))
            },
        }
    }

    pub fn save(&self, base: &Path) -> Result<()> {
        self.validate()?;
        #[cfg(target_os = "linux")]
        let saved = &crate::platform::for_storage(self);
        #[cfg(windows)]
        let saved = self;
        let mut bytes = serde_json::to_vec_pretty(saved)?;
        bytes.push(b'\n');
        settings::atomic_write(&base.join("launcher-config.json"), &bytes)
    }

    pub fn validate(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        self.linux.overrides()?;
        let options = &self.launch;
        ensure!(
            CONSOLES.contains(&options.console.as_str()),
            "Choose a console"
        );
        ensure!(
            options.resolution == DEFAULT
                || SETTINGS.iter().any(|def| {
                    def.key == "resolution"
                        && def
                            .choices
                            .iter()
                            .any(|choice| choice.text == options.resolution)
                }),
            "Choose a supported resolution"
        );
        ensure!(
            DLSS_PRESETS.contains(&options.dlss_preset.as_str()),
            "Choose a supported DLSS preset"
        );
        ensure!(
            DLSS_INT8_MODES.contains(&options.dlss_int8.as_str()),
            "Choose a supported DLSS INT8 mode"
        );
        ensure!(
            matches!(options.rt.as_str(), "hardware" | "off"),
            "Choose a ray tracing mode"
        );
        ensure!(
            SUPPORTED_LANGUAGES.contains(&self.language.as_str()),
            "Choose a supported launcher language"
        );
        ensure!(
            SUPPORTED_GAME_LANGUAGES.contains(&options.game_language.as_str()),
            "Choose a supported game language"
        );
        ensure!(
            options.mip_bias.is_none_or(f32::is_finite),
            "Mip bias must be a finite number"
        );
        ensure!(
            options.max_aniso.is_none_or(|taps| (1..=16).contains(&taps)),
            "Max anisotropy must be between 1 and 16"
        );
        ensure!(
            dyn_lod_valid(&options.dyn_lod),
            "Dynamic detail distance must be off or low,high,min,max (for example 30,38,0.5,1)"
        );
        ensure!(VRS_MODES.contains(&options.vrs.as_str()), "Choose a supported variable rate shading mode");
        ensure!(
            RT_OFF_SKIPS.contains(&options.rt_off_skip.as_str()),
            "Choose a supported set of skipped ray tracing work"
        );
        ensure!(
            PREPARE_MODES.contains(&options.prepare_mode.as_str()),
            "Choose a supported shader preparation mode"
        );
        ensure!(
            matches!(options.subrender_workers, 0 | 5..=8),
            "Choose Auto to match your CPU or select 5 to 8 rendering threads."
        );
        for (label, value) in [
            ("Stream budget", options.stream_budget),
            ("Card budget", options.card_budget),
        ] {
            ensure!(
                value.is_none_or(|amount| (1..=MAX_BUDGET_MB).contains(&amount)),
                "{label} must be a positive number of MB"
            );
        }
        ensure!(
            CARD_OVER_MOSTS.contains(&options.card_over_most.as_str()),
            "Unknown texture thinning level: {}",
            options.card_over_most
        );
        ensure!(
            options
                .dstorage_cache_gb
                .is_none_or(|amount| amount <= MAX_CACHE_GB),
            "DirectStorage cache cap is too large"
        );
        ensure!(
            matches!(
                self.theme.preset.as_str(),
                "ember" | "obsidian" | "paper" | "vice" | "ocean" | "leonida" | "zinc" | "chalk"
            ),
            "Unknown theme"
        );
        for (key, value) in &self.theme.colors {
            let digits = value.strip_prefix('#').unwrap_or("");
            ensure!(
                THEME_TOKENS.contains(&key.as_str())
                    && digits.len() == 6
                    && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
                "Invalid theme color {key}"
            );
        }
        Ok(())
    }
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "Choose an absolute path");
    // Keep the user-facing Windows path syntax for arguments and environment variables.
    Ok(path.to_owned())
}

fn is_in_source_tree(path: &Path) -> bool {
    // Test fixtures can live under the checkout when TMP is on the build drive.
    // Still check markers inside each fixture, including the path picker contract.
    #[cfg(test)]
    let temp = env::temp_dir().canonicalize().ok();
    let mut ancestors = path.ancestors();
    #[cfg(test)]
    let mut ancestors = ancestors.by_ref().take_while(|dir| Some(*dir) != temp.as_deref());
    ancestors.any(|dir| dir.join(".larp-root").is_file())
}

pub fn writable_dir(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    let parent = path
        .ancestors()
        .find(|dir| dir.exists())
        .context("This drive does not exist")?;
    let resolved = parent.canonicalize()?;
    ensure!(resolved.is_dir(), "{} is a file", parent.display());
    ensure!(
        !is_in_source_tree(&resolved),
        "Choose a folder outside the VODKA source tree"
    );
    Ok(path)
}

/// Moves the shader cache at `from` to `to`, and returns where it went: `to`
/// itself when it is missing or an empty folder, else `vodka-cache` inside it.
/// On one drive the folder is renamed; across drives it is copied whole, and
/// `from` is removed only after the copy succeeded (`false` beside the new
/// place if some of it could not be). A failed copy removes what it made and
/// leaves `from` as it was.
pub fn move_cache(from: &Path, to: &Path) -> Result<(PathBuf, bool)> {
    let from = writable_dir(from)?;
    ensure!(from.is_dir(), "The current cache folder does not exist yet. Prepare shaders first.");
    let mut to = writable_dir(to)?;
    let empty = |dir: &Path| fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none());
    if to.parent().is_none() || (to.exists() && !empty(&to)) {
        to = to.join("vodka-cache");
    }
    ensure!(!to.exists() || empty(&to), "{} is not empty. Pick an empty folder.", to.display());
    let real = |path: &Path| {
        let parent = path.ancestors().find(|dir| dir.exists()).unwrap_or(path);
        let rest = path.strip_prefix(parent).unwrap_or(Path::new(""));
        parent.canonicalize().map(|dir| dir.join(rest))
    };
    let (real_from, real_to) = (real(&from)?, real(&to)?);
    ensure!(
        !real_to.starts_with(&real_from) && !real_from.starts_with(&real_to),
        "Pick a folder outside the current cache folder"
    );
    if to.exists() {
        fs::remove_dir(&to).with_context(|| format!("Using {}", to.display()))?;
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
    }
    if fs::rename(&from, &to).is_ok() {
        return Ok((to, true));
    }
    if let Err(error) = copy_tree(&from, &to) {
        let _ = fs::remove_dir_all(&to);
        return Err(error.context(format!("Copying the cache to {}", to.display())));
    }
    Ok((to, fs::remove_dir_all(&from).is_ok()))
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).with_context(|| format!("Copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

pub fn data_dir(path: &Path) -> Result<PathBuf> {
    ensure!(
        !path.as_os_str().is_empty(),
        "Choose the data directory in Settings → Launcher → Folders first."
    );
    let dir = writable_dir(path)?;
    writable_dir(&dir.join("7952987A"))?;
    Ok(dir)
}

/// A custom runner may have any name, including in the title directory.
/// Check both the saved name and the file it points at before launching (#1456).
pub fn validate_runner_target(path: &Path) -> Result<()> {
    let resolved = path.canonicalize().ok();
    check_runner_names(path, resolved.as_deref())
}

fn check_runner_names(path: &Path, resolved: Option<&Path>) -> Result<()> {
    const LAUNCHER: &str =
        "That is the launcher itself. Check the VODKA core in Settings → Launcher → Folders.";
    for candidate in std::iter::once(path).chain(resolved) {
        if let Some(name) = candidate.file_name() {
            ensure!(
                !name.eq_ignore_ascii_case(GAME_EXE),
                "Check the VODKA core in Settings → Launcher → Folders."
            );
            ensure!(
                !name.eq_ignore_ascii_case("moonshine.exe")
                    && !name.eq_ignore_ascii_case("vodka-launcher.exe")
                    && !name.eq_ignore_ascii_case("larp-launcher.exe"),
                LAUNCHER
            );
        }
    }
    if let Some(given) = resolved
        && let Ok(current) = env::current_exe().and_then(|p| p.canonicalize())
    {
        ensure!(given != current, LAUNCHER);
    }
    Ok(())
}

pub fn validate_path(key: &str, path: &Path) -> Result<()> {
    match key {
        "gameDir" => {
            ensure!(
                absolute(path)?.join(GAME_EXE).is_file(),
                "Select the folder containing {GAME_EXE}"
            );
        }
        "larpExe" => {
            ensure!(
                absolute(path)?.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
                "Check the VODKA core in Settings → Launcher → Folders."
            );
            validate_runner_target(path)?;
        }
        "dataDir" => {
            data_dir(path)?;
        }
        "cacheDir" => {
            writable_dir(path)?;
        }
        "modsDir" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a mods folder"
            );
        }
        "shaderReplace" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a shader replacement folder"
            );
        }
        "bindings" | "mfgUnlocker" => {
            let ext = if key == "bindings" { "ini" } else { "dll" };
            ensure!(
                path.as_os_str().is_empty()
                    || (absolute(path)?.is_file()
                        && path
                            .extension()
                            .is_some_and(|given| given.eq_ignore_ascii_case(ext))),
                "Select an existing .{ext} file"
            );
        }
        _ => anyhow::bail!("Unknown path field"),
    }
    Ok(())
}

#[cfg(any(windows,test))]
pub fn migrate_core_exe(paths: &mut Paths, beside: Option<&Path>) -> bool {
    migrate_core_for_build(paths, beside, env!("VODKA_BUILD_ID"))
}

#[cfg(any(windows,test))]
fn migrate_core_for_build(paths: &mut Paths, beside: Option<&Path>, build: &str) -> bool {
    // A release must not persist an unverified replacement before the UI can
    // present the choice. Local dev builds have no comparable release stamp.
    let replacement = |path: &Path| {
        validate_path("larpExe", path).is_ok()
            && (build == "dev" || crate::updater::installed_build_id(path).as_deref() == Some(build))
    };
    let is_legacy_name = paths
        .larp_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("larp.exe"));
    if is_legacy_name
        && let Some(parent) = paths.larp_exe.parent()
    {
        let sibling = parent.join("vodka.exe");
        if replacement(&sibling) {
            paths.larp_exe = sibling;
            return true;
        }
    }
    if (paths.larp_exe.as_os_str().is_empty() || !paths.larp_exe.is_file())
        && let Some(dir) = beside
    {
        let beside_vodka = dir.join("vodka.exe");
        if replacement(&beside_vodka) {
            paths.larp_exe = beside_vodka;
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {

    #[test]
    fn move_cache_keeps_the_files_and_refuses_folders_inside_itself() {
        let temp = tempfile::tempdir().unwrap();
        let from = temp.path().join("cache");
        fs::create_dir_all(from.join("shaders")).unwrap();
        fs::write(from.join("shaders").join("a.bin"), b"abc").unwrap();
        assert!(move_cache(&from, &from.join("inside")).is_err());
        // An occupied folder takes the cache in a folder of its own.
        let busy = temp.path().join("busy");
        fs::create_dir_all(&busy).unwrap();
        fs::write(busy.join("other.txt"), b"x").unwrap();
        let (to, removed) = move_cache(&from, &busy).unwrap();
        assert!(removed);
        assert_eq!(to, busy.join("vodka-cache"));
        assert_eq!(fs::read(to.join("shaders").join("a.bin")).unwrap(), b"abc");
        assert!(!from.exists());
        assert_eq!(fs::read(busy.join("other.txt")).unwrap(), b"x");
        // The copy that crosses drives.
        let copy = temp.path().join("copy");
        copy_tree(&to, &copy).unwrap();
        assert_eq!(fs::read(copy.join("shaders").join("a.bin")).unwrap(), b"abc");
    }
    use super::*;

    #[test]
    fn auto_runtimes_defaults_on_and_round_trips_without_forking_default() {
        let mut config: Config = serde_json::from_str(r#"{"launch":{"autoMinimize":false}}"#).unwrap();
        assert!(config.launch.auto_runtimes);
        config.launch.auto_runtimes = false;
        let saved = serde_json::to_value(&config).unwrap();
        assert_eq!(saved["launch"]["autoRuntimes"], false);
        let mut restored: Config = serde_json::from_value(saved).unwrap();
        assert!(!restored.launch.auto_runtimes);
        assert!(!restored.migrate_profiles());
    }

    #[test]
    fn runner_check_uses_both_selected_and_resolved_names() {
        let alias = Path::new("custom-runner.exe");
        let game = Path::new(GAME_EXE);
        let launcher = Path::new("VODKA-Launcher.exe");
        assert!(check_runner_names(alias, Some(game)).is_err());
        assert!(check_runner_names(game, Some(alias)).is_err());
        assert!(check_runner_names(alias, Some(launcher)).is_err());
        assert!(check_runner_names(launcher, None).is_err());
        assert!(check_runner_names(alias, Some(Path::new("vodka.exe"))).is_ok());
    }

    #[test]
    fn playstation_input_migrates_the_checkbox_and_round_trips_one_choice() {
        use PlayStationInput::{Auto, Native, Sdl};
        for (json, expected) in [
            (r#"{}"#, Auto),
            (r#"{"launch":{}}"#, Auto),
            (r#"{"launch":{"dsPreferNative":false}}"#, Auto),
            (r#"{"launch":{"dsPreferNative":true}}"#, Native),
            (r#"{"launch":{"dsPreferNative":true,"dsInput":"sdl"}}"#, Sdl),
            (r#"{"launch":{"dsInput":"auto","dsPreferNative":true}}"#, Auto),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.launch.ds_input, expected);
        }
        let mut config = Config::default();
        config.launch.ds_triggers = false;
        config.launch.ds_haptics = false;
        config.launch.ds_trigger_strength = "weak".into();
        config.launch.ds_lightbar = "amber".into();
        for (mode, value) in [(Native, "native"), (Sdl, "sdl"), (Auto, "auto")] {
            config.launch.ds_input = mode;
            config.validate().unwrap();
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["launch"]["dsInput"], value);
            assert!(saved["launch"].get("dsPreferNative").is_none());
            assert_eq!(serde_json::from_value::<Config>(saved).unwrap(), config);
        }
    }

    #[test]
    fn old_configs_keep_full_preparation_and_modes_round_trip() {
        let mut config: Config = serde_json::from_str(r#"{"launch": {"lazyPipelines": true}}"#).unwrap();
        assert_eq!(config.launch.prepare_mode, "full");
        for mode in ["fast", "balanced", "full"] {
            config.launch.prepare_mode = mode.into();
            config.validate().unwrap();
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["launch"]["prepareMode"], mode);
            let restored = serde_json::from_value::<Config>(saved).unwrap();
            assert_eq!(restored.launch.prepare_mode, mode);
            assert!(restored.launch.lazy_pipelines);
        }
        config.launch.prepare_mode = "unsupported".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn seeds_default_for_new_users_and_preserves_legacy_settings_in_profile_one() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::load(dir.path()).unwrap().active_profile, "Default");
        let data = dir.path().join("data");
        let path = settings::path(&data);
        settings::atomic_write(&path, b"[picture]\nupscaler = dlss\n").unwrap();
        let legacy = serde_json::json!({ "paths": { "dataDir": data }, "launch": { "vsync": true } });
        fs::write(dir.path().join("launcher-config.json"), legacy.to_string()).unwrap();

        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.active_profile, "Profile 1");
        assert!(loaded.launch.vsync);
        assert!(!loaded.profiles.contains_key("Default"));
        assert_eq!(settings::load(&data).unwrap()["upscaler"], "dlss");
        assert_eq!(Config::load(dir.path()).unwrap(), loaded);
    }

    #[test]
    fn migrates_launch_or_ini_customizations_independently_and_skips_local_paths() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        let file = base.join("launcher-config.json");
        let data = base.join("data");
        for (launch, ini, expected) in [
            (serde_json::json!({"mfgUnlocker":"local.dll"}), "", "Default"),
            (serde_json::json!({"mipBias":-0.5}), "", "Profile 1"),
            (serde_json::json!({}), "frame_warp = on\n", "Profile 1"),
        ] {
            settings::atomic_write(&settings::path(&data), ini.as_bytes()).unwrap();
            fs::write(&file, serde_json::json!({"paths":{"dataDir":data},"launch":launch}).to_string()).unwrap();
            let loaded = Config::load(base).unwrap();
            assert_eq!(loaded.active_profile, expected);
            assert_eq!(Config::load(base).unwrap(), loaded);
        }
    }

    #[test]
    fn dlss_int8_defaults_to_off_and_validates_modes() {
        let mut config: Config =
            serde_json::from_str(r#"{"launch": {"dlssPreset": "K"}}"#).unwrap();
        assert_eq!(config.launch.dlss_int8, "off");
        for mode in [
            "off",
            "auto-precision",
            "auto-performance",
            "m-int8",
            "m-perf",
            "l-int8",
            "l-perf",
        ] {
            config.launch.dlss_int8 = mode.into();
            config.validate().unwrap();
        }
        config.launch.dlss_int8 = "unsupported".into();
        assert_eq!(
            config.validate().unwrap_err().to_string(),
            "Choose a supported DLSS INT8 mode"
        );
    }

    #[test]
    fn launcher_language_follows_windows_unless_explicitly_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-config.json");
        for (json, expected) in [
            ("{}", "auto"),
            (r#"{"language":"en"}"#, "en"),
            (r#"{"language":"ar"}"#, "ar"),
            (r#"{"language":"ja"}"#, "ja"),
            (r#"{"language":"unknown"}"#, "auto"),
        ] {
            fs::write(&path, json).unwrap();
            let config = Config::load(dir.path()).unwrap();
            assert_eq!(config.language, expected);
            assert_eq!(config.launch.game_language, "auto");
            config.validate().unwrap();
        }
    }

    #[test]
    fn loads_a_config_saved_with_a_utf8_bom() {
        // Windows PowerShell and older Notepad write UTF-8 with a byte order mark.
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("custom data");
        let json = serde_json::json!({
            "paths": { "dataDir": data },
            "language": "de",
            "launch": { "console": "series-x" }
        });
        for prefix in ["\u{feff}", "\u{feff}\u{feff}"] {
            fs::write(dir.path().join("launcher-config.json"), format!("{prefix}{json}")).unwrap();
            let loaded = Config::load(dir.path()).unwrap();
            assert_eq!(loaded.paths.data_dir, data);
            assert_eq!(loaded.language, "de");
            assert_eq!(loaded.launch.console, "series-x");
        }
    }

    #[test]
    fn keeps_rt_off_for_the_stand_in_lighting() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            r#"{"launch": {"rt": "off"}}"#,
        )
        .unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.launch.rt, "off");
    }

    #[test]
    fn release_migration_never_persists_an_unverified_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let bundled = dir.path().join("vodka.exe");
        let current = "926b76cb0a93-20261215054955";
        for name in ["missing.exe", "larp.exe"] {
            let original = dir.path().join(name);
            let mut paths = Paths { larp_exe: original.clone(), ..Paths::default() };
            for bytes in ["unstamped", "MZ\0VODKA-BUILD-ID:88d765f72692-20261211220843;"] {
                fs::write(&bundled, bytes).unwrap();
                assert!(!migrate_core_for_build(&mut paths, Some(dir.path()), current));
                assert_eq!(paths.larp_exe, original);
            }
            fs::write(&bundled, format!("MZ\0VODKA-BUILD-ID:{current};")).unwrap();
            assert!(migrate_core_for_build(&mut paths, Some(dir.path()), current));
            assert_eq!(paths.larp_exe, bundled);
        }
    }

    #[test]
    fn migrates_legacy_larp_exe_to_vodka_exe() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("larp.exe");
        let vodka = dir.path().join("vodka.exe");
        fs::write(&legacy, b"old").unwrap();
        fs::write(&vodka, format!("MZ\0VODKA-BUILD-ID:{};", env!("VODKA_BUILD_ID"))).unwrap();
        let mut paths = Paths {
            larp_exe: legacy,
            ..Paths::default()
        };
        assert!(migrate_core_exe(&mut paths, None));
        assert_eq!(paths.larp_exe, vodka);
    }

    #[test]
    fn config_round_trips_paths_launch_and_palette() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::initial(dir.path());
        config.active_profile = "Profile 1".into();
        config.launch.resolution = "2560x1440".into();
        config.launch.card_budget = Some(6144);
        config.theme.preset = "paper".into();
        config
            .theme
            .colors
            .insert("accent".into(), "#333333".into());
        config.save(dir.path()).unwrap();
        assert_eq!(Config::load(dir.path()).unwrap(), config);
        config
            .theme
            .colors
            .insert("accent".into(), "#xyzxyz".into());
        assert!(config.save(dir.path()).is_err());
        assert_eq!(
            Config::load(dir.path()).unwrap().theme.colors["accent"],
            "#333333"
        );
    }

    #[cfg(windows)]
    #[test]
    fn existing_subdir_finds_portable_folders_only_when_present() {
        let install = tempfile::tempdir().unwrap();
        fs::create_dir(install.path().join("cache")).unwrap();
        fs::write(install.path().join("data"), b"").unwrap();

        assert_eq!(
            crate::platform::existing_subdir(install.path(), "cache"),
            Some(install.path().join("cache"))
        );
        assert_eq!(
            crate::platform::existing_subdir(install.path(), "data"),
            None,
            "a file is not a folder"
        );
        assert_eq!(crate::platform::existing_subdir(install.path(), "missing"), None);
        assert_eq!(
            crate::platform::existing_subdir(Path::new(""), "src"),
            None,
            "an unset directory never resolves against the working directory"
        );
    }
}

/// `off`, or `low,high,min,max` as `larp-hle` reads `LARP_DYN_LOD`: frame
/// rates with `low` above 1 and `high` above `low`, scales with `min` above
/// 0.05 and `max` at least `min`.
pub(crate) fn dyn_lod_valid(value: &str) -> bool {
    if value == "off" {
        return true;
    }
    let parts: Vec<f32> = value.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    match parts.as_slice() {
        [low, high, min, max] => {
            parts.iter().all(|v| v.is_finite()) && *low > 1.0 && high > low && *min > 0.05 && max >= min
        }
        _ => false,
    }
}

/// `LARP_VRS` modes the launcher offers (`off`: unset).
pub(crate) const VRS_MODES: &[&str] =
    &["off", "opaque_1x2", "opaque_2x1", "opaque_1x2_blended_1x2", "force_opaque_2x2", "opaque_1x2_blended_2x2"];

/// `LARP_RT_OFF_SKIP` sets the launcher offers (`default`: unset; the others get `skinning` added).
pub(crate) const RT_OFF_SKIPS: &[&str] =
    &["default", "probes,cache,distant", "probes,cache,distant,screen", "probes,cache,distant,screen,reflect", "0"];
