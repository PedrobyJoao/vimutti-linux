use super::*;
use hyprbreathe_core::Weekday;

fn parse(extra: &str) -> Result<AppConfig, toml::de::Error> {
    toml::from_str(&format!("{}\n{extra}", example_toml()))
}

#[test]
fn profiles_inherit_fields_from_the_users_base_settings() {
    let mut config = parse(
        r#"
[profiles.work.schedule.mini]
interval = "20m"
[profiles.work.schedule.long]
duration = "7m"
[profiles.work.schedule.rest]
interval = "3h"
duration = "40m"
[profiles.work.enough]
enabled = false
limit = "6h"
[weekly_schedule]
mon = "work"
"#,
    )
    .unwrap();
    config.schedule.mini.duration = DurationMs(45_000);
    config.schedule.long.interval = DurationMs(3_600_000);
    config.enough.enabled = true;
    config.enough.poweroff_countdown = DurationMs(90_000);
    validate(&config).unwrap();

    let mut schedule = config.schedule.clone();
    let mut enough = config.enough.clone();
    config.profiles["work"].apply(&mut schedule, &mut enough);
    assert_eq!(schedule.mini.interval, DurationMs(1_200_000));
    assert_eq!(schedule.mini.duration, DurationMs(45_000));
    assert_eq!(schedule.long.interval, DurationMs(3_600_000));
    assert_eq!(schedule.long.duration, DurationMs(420_000));
    assert_eq!(schedule.rest.interval, DurationMs(10_800_000));
    assert_eq!(schedule.rest.duration, DurationMs(2_400_000));
    assert!(!enough.enabled);
    assert_eq!(enough.limit, DurationMs(21_600_000));
    assert_eq!(enough.poweroff_countdown, DurationMs(90_000));
    assert_eq!(config.weekly_schedule[&Weekday::Mon], "work");
    assert_eq!(config.schedule.mini.interval, DurationMs(600_000));
}

#[test]
fn sparse_profiles_survive_saving_without_gaining_defaults() {
    let config = parse(
        r#"
[profiles.weekend.enough]
poweroff_countdown = "1m"
[weekly_schedule]
sat = "weekend"
sun = "weekend"
"#,
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.toml");
    save_to(&path, &config).unwrap();
    let restored = load_from(path).unwrap();
    assert_eq!(restored, config);
    let profile = &restored.profiles["weekend"];
    assert!(profile.schedule.is_none());
    let enough = profile.enough.as_ref().unwrap();
    assert!(enough.enabled.is_none());
    assert!(enough.limit.is_none());
    assert_eq!(enough.poweroff_countdown, Some(DurationMs(60_000)));
}

#[test]
fn unknown_weekdays_and_profile_fields_are_rejected() {
    for extra in [
        "[weekly_schedule]\nmondy = 'work'",
        "[profiles.work.strict]\nmode = 'off'",
        "[profiles.work.schedule.mni]\ninterval = '20m'",
        "[profiles.work.schedule.mini]\ninteval = '20m'",
        "[profiles.work.enough]\nlimt = '4h'",
    ] {
        assert!(parse(extra).is_err(), "accepted {extra}");
    }
}

#[test]
fn unknown_profile_references_are_rejected() {
    let config = parse("[weekly_schedule]\nmon = 'missing'").unwrap();
    let error = validate(&config).unwrap_err().to_string();
    assert!(error.contains("weekly_schedule"));
    assert!(error.contains("missing"));
}

#[test]
fn every_profile_is_validated_including_unused_profiles() {
    for extra in [
        "[profiles.work.schedule.mini]\ninterval = '0s'",
        "[profiles.work.schedule.mini]\nduration = '11m'",
        "[profiles.work.schedule.long]\ninterval = '10s'",
        "[profiles.work.schedule.rest]\nduration = '0s'",
        "[profiles.work.enough]\nlimit = '0s'",
        "[profiles.work.enough]\npoweroff_countdown = '0s'",
    ] {
        let config = parse(extra).unwrap();
        let error = validate(&config).unwrap_err().to_string();
        assert!(error.contains("profile \"work\""), "{error}");
    }
}
