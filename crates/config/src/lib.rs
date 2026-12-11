use std::{
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use nix::unistd::Uid;
use thiserror::Error;
use vimutti_core::StartupConfig;
use vimutti_core::{AppConfig, DurationMs};
use vimutti_core::{BreakTiming, LongBreakTiming, RestBreakTiming};
use vimutti_core::{CompletionConfig, CompletionSound};
use vimutti_core::{ContentConfig, ContentSelector};
use vimutti_core::{CoopConfig, CoopMode};
use vimutti_core::{DisplayConfig, DisplayMode};
use vimutti_core::{FullscreenBehavior, FullscreenConfig};
use vimutti_core::{HyprlandConfig, LoggingConfig, TrayConfig};
use vimutti_core::{KeyboardMode, Layer, PointerMode};
use vimutti_core::{MissedBreakPolicy, RecoveryConfig};
use vimutti_core::{NotificationsConfig, ScheduleConfig};
use vimutti_core::{PostponeConfig, PostponeRule};

mod messages;

#[cfg(test)]
mod profiles_tests;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const INSTANCE_ENV: &str = "VIMUTTI_INSTANCE";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeInstance {
    Production,
    Development,
}

impl RuntimeInstance {
    pub fn current() -> Self {
        Self::from_name(env::var(INSTANCE_ENV).ok().as_deref())
    }

    fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("dev") => Self::Development,
            _ => Self::Production,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Production => "vimutti",
            Self::Development => "vimutti-dev",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Production => "Vimutti",
            Self::Development => "Vimutti (development)",
        }
    }

    pub const fn settings_application_id(self) -> &'static str {
        match self {
            Self::Production => "io.github.PedrobyJoao.vimutti.settings",
            Self::Development => "io.github.PedrobyJoao.vimutti.settings.dev",
        }
    }

    pub const fn status_application_id(self) -> &'static str {
        match self {
            Self::Production => {
                "io.github.PedrobyJoao.\
                vimutti.status"
            }
            Self::Development => {
                "io.github.PedrobyJoao.\
                vimutti.status.dev"
            }
        }
    }

    pub const fn overlay_application_id(self) -> &'static str {
        match self {
            Self::Production => "io.github.PedrobyJoao.vimutti.Overlay",
            Self::Development => "io.github.PedrobyJoao.vimutti.Overlay.Dev",
        }
    }

    pub const fn overlay_namespace(self) -> &'static str {
        match self {
            Self::Production => "vimutti-overlay",
            Self::Development => "vimutti-dev-overlay",
        }
    }

    pub const fn hyprland_submap(self) -> &'static str {
        self.name()
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("failed to serialize configuration: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("failed to write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid configuration: {0}")]
    Validation(String),
}

pub fn defaults() -> AppConfig {
    AppConfig {
        schema_version: CONFIG_SCHEMA_VERSION,
        daily_config_lock: Default::default(),
        enough: Default::default(),
        profiles: Default::default(),
        weekly_schedule: Default::default(),
        schedule: ScheduleConfig {
            mini: BreakTiming {
                interval: DurationMs::from_millis(10 * 60 * 1_000),
                duration: DurationMs::from_millis(20 * 1_000),
            },
            long: LongBreakTiming {
                interval: DurationMs::from_millis(30 * 60 * 1_000),
                duration: DurationMs::from_millis(5 * 60 * 1_000),
            },
            rest: RestBreakTiming::default(),
        },
        completion: CompletionConfig {
            manual_resume: false,
            sound: CompletionSound::WarmRise,
        },
        notifications: NotificationsConfig {
            enabled: true,
            mini_lead: DurationMs::from_millis(10 * 1_000),
            long_lead: DurationMs::from_millis(30 * 1_000),
            rest_lead: DurationMs::from_millis(60 * 1_000),
            actions: true,
        },
        postpone: PostponeConfig {
            mini: PostponeRule {
                enabled: true,
                duration: DurationMs::from_millis(2 * 60 * 1_000),
            },
            long: PostponeRule {
                enabled: true,
                duration: DurationMs::from_millis(5 * 60 * 1_000),
            },
            rest: PostponeRule {
                enabled: true,
                duration: DurationMs::from_millis(10 * 60 * 1_000),
            },
        },
        display: DisplayConfig {
            mode: DisplayMode::DimAllContentOne,
            content_selector: ContentSelector::Focused,
            preferred_monitor: None,
            primary_monitor: None,
            fallback: vec![
                ContentSelector::Focused,
                ContentSelector::Cursor,
                ContentSelector::Primary,
            ],
            layer: Layer::Overlay,
            dim_color: "#101418".into(),
            pointer_mode: PointerMode::Block,
            keyboard_mode: KeyboardMode::OnDemand,
        },
        content: ContentConfig {
            show_message: true,
            messages: messages::defaults(),
        },
        recovery: RecoveryConfig {
            wake_grace: DurationMs::from_millis(3 * 1_000),
            missed_break: MissedBreakPolicy::ShowOnce,
        },
        fullscreen: FullscreenConfig {
            behavior: FullscreenBehavior::Show,
            max_delay: DurationMs::from_millis(10 * 60 * 1_000),
        },
        startup: StartupConfig {
            recover_state: true,
        },
        hyprland: HyprlandConfig {
            enabled: true,
            submap_fallback: true,
        },
        tray: TrayConfig { enabled: true },
        coop: CoopConfig::default(),
        logging: LoggingConfig {
            level: "info".into(),
            format: "journald".into(),
        },
    }
}

pub fn config_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join(RuntimeInstance::current().name())
        .join("config.toml")
}

pub fn state_path() -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/state"))
        .join(RuntimeInstance::current().name())
        .join("state.json")
}

pub fn runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", Uid::effective())))
        .join(RuntimeInstance::current().name())
}

pub fn socket_path() -> PathBuf {
    runtime_dir().join("control.sock")
}

pub fn load() -> Result<AppConfig, ConfigError> {
    load_from(config_path())
}

pub fn load_from(path: PathBuf) -> Result<AppConfig, ConfigError> {
    if !path.exists() {
        let config = defaults();
        validate(&config)?;
        return Ok(config);
    }

    let source = fs::read_to_string(&path).map_err(|source| ConfigError::Read {
        path: path.clone(),
        source,
    })?;
    let config = toml::from_str(&source).map_err(|source| ConfigError::Parse {
        path: path.clone(),
        source,
    })?;
    validate(&config)?;
    Ok(config)
}

pub fn save(config: &AppConfig) -> Result<(), ConfigError> {
    save_to(&config_path(), config)
}

pub fn save_to(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    validate(config)?;
    let mut encoded = toml::to_string_pretty(config)?;
    if !encoded.ends_with('\n') {
        encoded.push('\n');
    }

    let parent = path.parent().ok_or_else(|| {
        ConfigError::Validation("configuration path has no parent directory".into())
    })?;
    fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
        path: parent.to_path_buf(),
        source,
    })?;
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).map_err(|source| {
        ConfigError::Write {
            path: parent.to_path_buf(),
            source,
        }
    })?;

    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        })?;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        })?;
    temporary
        .write_all(encoded.as_bytes())
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        })?;
    temporary
        .persist(path)
        .map_err(|error| ConfigError::Write {
            path: path.to_path_buf(),
            source: error.error,
        })?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|source| {
        ConfigError::Write {
            path: path.to_path_buf(),
            source,
        }
    })?;
    fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|source| ConfigError::Write {
            path: parent.to_path_buf(),
            source,
        })
}

pub fn validate(config: &AppConfig) -> Result<(), ConfigError> {
    validate_effective(config)?;
    for (day, name) in &config.weekly_schedule {
        if !config.profiles.contains_key(name) {
            return Err(ConfigError::Validation(format!(
                "weekly_schedule.{day:?}: unknown profile {name:?}"
            )));
        }
    }
    for (name, profile) in &config.profiles {
        let mut effective = config.clone();
        profile.apply(&mut effective.schedule, &mut effective.enough);
        validate_effective(&effective).map_err(|error| {
            let message = format!("profile {name:?}: {error}");
            ConfigError::Validation(message)
        })?;
    }
    Ok(())
}

fn validate_effective(config: &AppConfig) -> Result<(), ConfigError> {
    if config.enough.limit.as_millis() == 0 || config.enough.poweroff_countdown.as_millis() == 0 {
        return Err(ConfigError::Validation(
            "Enough limit and poweroff_countdown must be positive".into(),
        ));
    }
    if config.schema_version != CONFIG_SCHEMA_VERSION {
        return Err(ConfigError::Validation(format!(
            "unsupported schema_version {}; expected {CONFIG_SCHEMA_VERSION}",
            config.schema_version
        )));
    }
    if config.schedule.mini.interval.as_millis() == 0
        || config.schedule.mini.duration.as_millis() == 0
    {
        return Err(ConfigError::Validation(
            "mini interval and duration must be positive".into(),
        ));
    }
    if config.schedule.mini.duration >= config.schedule.mini.interval {
        return Err(ConfigError::Validation(
            "mini duration must be shorter than mini interval".into(),
        ));
    }
    if config.schedule.long.interval.as_millis() == 0
        || config.schedule.long.duration.as_millis() == 0
    {
        return Err(ConfigError::Validation(
            "long interval and duration must be positive".into(),
        ));
    }
    if config.schedule.rest.interval.as_millis() == 0
        || config.schedule.rest.duration.as_millis() == 0
    {
        return Err(ConfigError::Validation(
            "rest interval and duration must be positive".into(),
        ));
    }
    if config.notifications.mini_lead >= config.schedule.mini.interval
        || config.notifications.long_lead >= config.schedule.long.interval
        || config.notifications.rest_lead >= config.schedule.rest.interval
    {
        return Err(ConfigError::Validation(
            "notification lead must be shorter than its interval".into(),
        ));
    }
    for (name, rule) in [
        ("postpone.mini", &config.postpone.mini),
        ("postpone.long", &config.postpone.long),
        ("postpone.rest", &config.postpone.rest),
    ] {
        if rule.enabled && rule.duration.as_millis() == 0 {
            return Err(ConfigError::Validation(format!(
                "{name}.duration must be positive when postponement is enabled"
            )));
        }
    }
    if config.display.dim_color.len() != 7
        || !config.display.dim_color.starts_with('#')
        || !config.display.dim_color[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err(ConfigError::Validation(
            "display.dim_color must be a #RRGGBB value".into(),
        ));
    }
    if config.fullscreen.behavior != FullscreenBehavior::Show {
        return Err(ConfigError::Validation(
            "only fullscreen.behavior = \"show\" is supported in this release".into(),
        ));
    }
    if !matches!(
        config.logging.level.as_str(),
        "error" | "warn" | "info" | "debug" | "trace"
    ) {
        return Err(ConfigError::Validation(
            "logging.level must be error, warn, info, debug, or trace".into(),
        ));
    }
    if !matches!(
        config.logging.format.as_str(),
        "journald" | "compact" | "json"
    ) {
        return Err(ConfigError::Validation(
            "logging.format must be journald, compact, or json".into(),
        ));
    }
    if config.coop.disconnect_grace.as_millis() == 0
        || config.coop.disconnect_grace.as_millis() > 5 * 60 * 1_000
    {
        return Err(ConfigError::Validation(
            "coop.disconnect_grace must be between 1ms and 5m".into(),
        ));
    }
    if config.coop.mode != CoopMode::Off {
        let relay_url = config.coop.relay_url.as_deref().ok_or_else(|| {
            ConfigError::Validation("coop.relay_url is required in host or guest mode".into())
        })?;
        if !vimutti_coop::valid_relay_url(relay_url) {
            return Err(ConfigError::Validation(
                "coop.relay_url must be a ws:// or wss:// URL without a fragment".into(),
            ));
        }
        let room_token = config.coop.room_token.as_deref().ok_or_else(|| {
            ConfigError::Validation("coop.room_token is required in host or guest mode".into())
        })?;
        if !vimutti_coop::valid_room_token(room_token) {
            return Err(ConfigError::Validation(
                "coop.room_token must contain exactly 32 hexadecimal characters".into(),
            ));
        }
    }
    Ok(())
}

pub fn example_toml() -> String {
    toml::to_string_pretty(&defaults()).expect("default configuration is serializable")
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trips_through_toml() {
        let encoded = example_toml();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, defaults());
    }

    #[test]
    fn development_identity_is_separate_from_production() {
        let production = RuntimeInstance::Production;
        let development = RuntimeInstance::Development;

        assert_ne!(development.name(), production.name());
        assert_ne!(
            development.status_application_id(),
            production.status_application_id()
        );
        assert_ne!(
            production.status_application_id(),
            production.settings_application_id()
        );
        assert_ne!(
            development.settings_application_id(),
            production.settings_application_id()
        );
        assert_ne!(
            development.overlay_application_id(),
            production.overlay_application_id()
        );
        assert_ne!(
            development.overlay_namespace(),
            production.overlay_namespace()
        );
        assert_ne!(development.hyprland_submap(), production.hyprland_submap());
    }

    #[test]
    fn dev_instance_is_selected_explicitly() {
        assert_eq!(
            RuntimeInstance::from_name(Some("dev")),
            RuntimeInstance::Development
        );
        assert_eq!(
            RuntimeInstance::from_name(None),
            RuntimeInstance::Production
        );
        assert_eq!(
            RuntimeInstance::from_name(Some("unknown")),
            RuntimeInstance::Production
        );
    }

    #[test]
    fn checked_in_example_has_nonempty_unique_messages() {
        use std::collections::HashSet;

        let source = include_str!("../../../config.example.toml");
        let config: AppConfig = toml::from_str(source).unwrap();
        let messages = &config.content.messages;
        let unique: HashSet<_> = messages.iter().collect();

        assert!(!messages.is_empty());
        assert_eq!(unique.len(), messages.len());
    }

    #[test]
    fn invalid_dim_color_is_rejected() {
        let mut config = defaults();
        config.display.dim_color = "#nothex".into();
        assert!(validate(&config).is_err());
    }

    #[test]
    fn enabled_coop_requires_a_valid_relay_and_room_token() {
        let mut config = defaults();
        config.coop.mode = CoopMode::Guest;
        assert!(validate(&config).is_err());

        config.coop.relay_url = Some("https://relay.example/ws".into());
        config.coop.room_token = Some("not-secret-enough".into());
        assert!(validate(&config).is_err());

        config.coop.relay_url = Some("wss://relay.example/ws".into());
        config.coop.room_token = Some("0123456789abcdef0123456789abcdef".into());
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn missing_file_uses_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let config = load_from(directory.path().join("missing.toml")).unwrap();
        assert_eq!(config, defaults());
    }

    #[test]
    fn daily_config_lock_is_opt_in_and_round_trips() {
        let text = example_toml();
        let mut value: toml::Value = toml::from_str(&text).unwrap();
        value.as_table_mut().unwrap().remove("daily_config_lock");
        let mut config: AppConfig = value.try_into().unwrap();
        assert!(!config.daily_config_lock.enabled);
        config.daily_config_lock.enabled = true;
        let text = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(restored, config);
    }

    #[test]
    fn old_configs_and_partial_enough_use_safe_defaults() {
        let mut value: toml::Value = toml::from_str(&example_toml()).unwrap();
        value.as_table_mut().unwrap().remove("enough");
        let config: AppConfig = value.clone().try_into().unwrap();
        assert!(!config.enough.enabled);
        assert_eq!(config.enough, Default::default());
        let mut enough = toml::map::Map::new();
        enough.insert("enabled".into(), toml::Value::Boolean(true));
        value
            .as_table_mut()
            .unwrap()
            .insert("enough".into(), toml::Value::Table(enough));
        let config: AppConfig = value.try_into().unwrap();
        assert!(config.enough.enabled);
        assert_eq!(config.enough.limit, DurationMs(28_800_000));
        assert_eq!(config.enough.poweroff_countdown, DurationMs(180_000));
    }

    #[test]
    fn enough_requires_positive_limit_and_poweroff_countdown() {
        let mut config = defaults();
        config.enough.limit = DurationMs(0);
        assert!(validate(&config).is_err());
        config.enough.limit = DurationMs(1);
        config.enough.poweroff_countdown = DurationMs(0);
        assert!(validate(&config).is_err());
    }

    #[test]
    fn unsupported_fullscreen_policy_is_rejected() {
        let mut config = defaults();
        config.fullscreen.behavior = FullscreenBehavior::Postpone;
        assert!(validate(&config).is_err());
    }

    #[test]
    fn old_postpone_rules_remain_enabled() {
        let mut value: toml::Value = toml::from_str(&example_toml()).unwrap();
        let root = value.as_table_mut().unwrap();
        root.remove("completion");
        root.remove("tray");
        root["postpone"]["mini"]
            .as_table_mut()
            .unwrap()
            .remove("enabled");
        root["postpone"]["long"]
            .as_table_mut()
            .unwrap()
            .remove("enabled");
        root["hyprland"]
            .as_table_mut()
            .unwrap()
            .remove("submap_fallback");
        let source = toml::to_string(&value).unwrap();
        let decoded: AppConfig = toml::from_str(&source).unwrap();
        assert!(decoded.postpone.mini.enabled);
        assert!(decoded.postpone.long.enabled);
        assert!(!decoded.hyprland.submap_fallback);
        assert!(!decoded.completion.manual_resume);
        assert_eq!(decoded.completion.sound, CompletionSound::WarmRise);
        assert!(decoded.tray.enabled);
    }

    #[test]
    fn obsolete_strict_settings_are_ignored_and_not_saved() {
        let source = format!(
            "{}\n[strict]\nmode = 'off'\nallow_postpone_during_lockout = true\ninhibit_shortcuts = false\n",
            example_toml()
        );
        let decoded: AppConfig = toml::from_str(&source).unwrap();
        assert_eq!(decoded, defaults());
        assert!(!toml::to_string(&decoded).unwrap().contains("[strict]"));
    }

    #[test]
    fn old_config_without_rest_sections_parses() {
        let mut value: toml::Value = toml::from_str(&example_toml()).unwrap();
        let root = value.as_table_mut().unwrap();
        root["schedule"].as_table_mut().unwrap().remove("rest");
        root["notifications"]
            .as_table_mut()
            .unwrap()
            .remove("rest_lead");
        root["postpone"].as_table_mut().unwrap().remove("rest");
        let source = toml::to_string(&value).unwrap();
        let decoded: AppConfig = toml::from_str(&source).unwrap();
        assert_eq!(decoded, defaults());
    }

    #[test]
    fn invalid_rest_schedule_is_rejected() {
        let mut config = defaults();
        config.schedule.rest.interval = DurationMs::from_millis(0);
        assert!(validate(&config).is_err());

        let mut config = defaults();
        config.notifications.rest_lead = config.schedule.rest.interval;
        assert!(validate(&config).is_err());

        let mut config = defaults();
        config.postpone.rest.duration = DurationMs::from_millis(0);
        assert!(validate(&config).is_err());
    }

    #[test]
    fn old_completion_config_uses_the_default_sound() {
        let mut value: toml::Value = toml::from_str(&example_toml()).unwrap();
        value["completion"].as_table_mut().unwrap().remove("sound");

        let source = toml::to_string(&value).unwrap();
        let decoded: AppConfig = toml::from_str(&source).unwrap();
        assert_eq!(decoded.completion.sound, CompletionSound::WarmRise);
    }

    #[test]
    fn save_is_atomic_private_and_loadable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("vimutti/config.toml");
        let config = defaults();

        save_to(&path, &config).unwrap();

        assert_eq!(load_from(path.clone()).unwrap(), config);
        let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn invalid_config_does_not_replace_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let original = defaults();
        save_to(&path, &original).unwrap();
        let original_bytes = fs::read(&path).unwrap();

        let mut invalid = original;
        invalid.display.dim_color = "#nothex".into();
        assert!(save_to(&path, &invalid).is_err());
        assert_eq!(fs::read(path).unwrap(), original_bytes);
    }
}
