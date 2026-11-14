use chrono::{Local, NaiveDate};
use hyprbreathe_core::{EnoughOverride, ReminderProfile};
use hyprbreathe_core::{ScheduleOverride, TimingOverride, Weekday};

use super::SchedulerEvent as Event;
use super::*;
use super::{AppConfig as Config, ClockSample as Clock};
use super::{DurationMs as Ms, Scheduler as Timer};

const DAY_MS: u64 = 86_400_000;
const NOON: u64 = DAY_MS / 2;

// Day zero is Friday; clocks advance monotonically across days.
fn clock(day: u32, ms: u64) -> Clock {
    let date = NaiveDate::from_ymd_opt(2026, 11, 13 + day).unwrap();
    let midnight = date
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .earliest()
        .unwrap();
    Clock {
        monotonic_ms: u64::from(day) * DAY_MS + ms,
        boottime_ms: u64::from(day) * DAY_MS + ms,
        wall_unix_ms: midnight.timestamp_millis() as u64 + ms,
    }
}

fn profile(interval: u64, limit: u64) -> ReminderProfile {
    ReminderProfile {
        schedule: Some(ScheduleOverride {
            mini: Some(TimingOverride {
                interval: Some(Ms(interval)),
                duration: Some(Ms(30_000)),
            }),
            ..Default::default()
        }),
        enough: Some(EnoughOverride {
            limit: Some(Ms(limit)),
            ..Default::default()
        }),
    }
}

fn config(locked: bool) -> Config {
    let mut config = hyprbreathe_config::defaults();
    config.daily_config_lock.enabled = locked;
    config.enough.enabled = true;
    config
        .profiles
        .insert("work".into(), profile(1_200_000, 21_600_000));
    config
        .profiles
        .insert("weekend".into(), profile(900_000, 14_400_000));
    config.weekly_schedule.insert(Weekday::Fri, "work".into());
    config
        .weekly_schedule
        .insert(Weekday::Sat, "weekend".into());
    config
}

fn start(config: Config, now: Clock) -> Timer {
    Timer::new(config, "boot".into(), now, "test".into())
}

fn load(timer: &Timer, cfg: Config, boot: &str, now: Clock) -> Timer {
    let json = serde_json::to_string(&timer.snapshot()).unwrap();
    let snapshot = serde_json::from_str(&json).unwrap();
    Timer::restore(cfg, boot.into(), now, "test".into(), snapshot)
}

#[test]
fn startup_selects_each_weekday_and_keeps_base_inheritance() {
    let days = [
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
    ];
    let mut config = config(false);
    config.schedule.long.duration = Ms(420_000);
    config.enough.poweroff_countdown = Ms(90_000);
    for (day, weekday) in days.into_iter().enumerate() {
        let mut config = config.clone();
        config.weekly_schedule.clear();
        config.weekly_schedule.insert(weekday, "work".into());
        let now = clock(day as u32, NOON);
        let timer = start(config.clone(), now);
        let rules = &timer.config;
        assert_eq!(rules.schedule.mini.interval, Ms(1_200_000));
        assert_eq!(rules.schedule.long.duration, Ms(420_000));
        assert_eq!(rules.enough.limit, Ms(21_600_000));
        assert_eq!(rules.enough.poweroff_countdown, Ms(90_000));
        assert_eq!(timer.status(now).remaining_ms, Some(1_200_000));
        assert!(!timer.has_pending_config());
    }
}

#[test]
fn midnight_switches_without_reload_and_only_resets_enough() {
    for locked in [false, true] {
        let initial = clock(0, DAY_MS - 300_000);
        let mut timer = start(config(locked), initial);
        timer.handle_event(Event::Tick, clock(0, DAY_MS - 1));
        assert_eq!(timer.enough.used_ms, 299_999);
        let now = clock(1, 0);
        timer.handle_event(Event::Tick, now);
        assert_eq!(timer.config.schedule.mini.interval, Ms(900_000));
        assert_eq!(timer.config.enough.limit, Ms(14_400_000));
        assert_eq!(timer.enough.used_ms, 0);
        let status = timer.status(now);
        assert_eq!(status.screen_time.mini_ms, 300_000);
        assert_eq!(status.screen_time.long_ms, 300_000);
        assert_eq!(status.screen_time.rest_ms, 300_000);
        assert_eq!(status.remaining_ms, Some(600_000));
        assert!(!timer.has_pending_config());
    }
}

#[test]
fn unassigned_days_return_to_base_not_the_previous_profile() {
    let mut timer = start(config(true), clock(1, DAY_MS - 1));
    let now = clock(2, 0);
    timer.handle_event(Event::Tick, now);
    let base = hyprbreathe_config::defaults();
    assert_eq!(timer.config.schedule, base.schedule);
    assert_eq!(timer.config.enough.limit, base.enough.limit);
    assert_eq!(
        timer.config.enough.poweroff_countdown,
        base.enough.poweroff_countdown
    );
    assert!(timer.config.enough.enabled);
}

#[test]
fn a_shorter_profile_can_make_a_break_due_at_midnight() {
    let mut config = config(false);
    config.schedule.long.interval = Ms(7_200_000);
    let mut timer = start(config, clock(0, DAY_MS - 1_000_000));
    let effects = timer.handle_event(Event::Tick, clock(1, 0));
    let active = timer.active_break().unwrap();
    assert_eq!(active.due.kind, BreakKind::Mini);
    assert_eq!(active.ends_boot_ms, clock(1, 0).boottime_ms + 30_000);
    let started = |e: &Effect| matches!(e, Effect::StartOverlay(_));
    assert!(effects.iter().any(started));
}

#[test]
fn an_active_break_keeps_its_duration_across_profile_switches() {
    let mut config = config(true);
    config
        .profiles
        .get_mut("weekend")
        .unwrap()
        .schedule
        .as_mut()
        .unwrap()
        .mini
        .as_mut()
        .unwrap()
        .duration = Some(Ms(60_000));
    let mut timer = start(config, clock(0, DAY_MS - 1_000));
    timer
        .handle_command(&Command::Mini, clock(0, DAY_MS - 1_000))
        .unwrap();
    let active = timer.active_break().unwrap().clone();
    let effects = timer.handle_event(Event::Tick, clock(1, 0));
    assert_eq!(timer.config.schedule.mini.duration, Ms(60_000));
    assert_eq!(timer.active_break().unwrap(), &active);
    assert!(effects.is_empty());
}

#[test]
fn locked_profile_and_assignment_edits_wait_and_survive_restarts() {
    let original = config(true);
    let mut timer = start(original.clone(), clock(0, NOON));
    let mut edited = original.clone();
    edited
        .profiles
        .insert("work".into(), profile(300_000, 3_600_000));
    edited.weekly_schedule.insert(Weekday::Sat, "work".into());
    timer.replace_config(edited.clone(), clock(0, NOON));
    assert_eq!(timer.config.schedule.mini.interval, Ms(1_200_000));
    assert!(timer.has_pending_config());

    for boot in ["boot", "new-boot"] {
        let now = clock(0, NOON);
        let mut timer = load(&timer, edited.clone(), boot, now);
        let rules = &timer.config;
        assert_eq!(rules.schedule.mini.interval, Ms(1_200_000));
        assert!(timer.has_pending_config());
        timer.handle_event(Event::Tick, clock(1, 0));
        assert_eq!(timer.config.schedule.mini.interval, Ms(300_000));
        assert_eq!(timer.config.enough.limit, Ms(3_600_000));
        assert!(!timer.has_pending_config());
    }
}

#[test]
fn unlocked_profile_edits_apply_immediately() {
    let mut config = config(false);
    let now = clock(0, NOON);
    let mut timer = start(config.clone(), now);
    config
        .profiles
        .insert("work".into(), profile(300_000, 3_600_000));
    timer.replace_config(config, now);
    assert_eq!(timer.config.schedule.mini.interval, Ms(300_000));
    assert_eq!(timer.config.enough.limit, Ms(3_600_000));
    assert!(!timer.has_pending_config());
}

#[test]
fn profile_enough_settings_enforce_then_reset_at_midnight() {
    let mut config = config(false);
    config.enough.enabled = false;
    let work = config.profiles.get_mut("work").unwrap();
    work.enough = Some(EnoughOverride {
        enabled: Some(true),
        limit: Some(Ms(1_000)),
        poweroff_countdown: Some(Ms(2_500)),
    });
    let mut timer = start(config, clock(0, DAY_MS - 2_000));
    timer.handle_event(Event::Tick, clock(0, DAY_MS - 1_000));
    let session = timer.enough.session.as_ref().unwrap().clone();
    assert_eq!(session.poweroff_countdown, Ms(2_500));
    let now = clock(0, DAY_MS - 999);
    timer
        .handle_command(
            &Command::AcknowledgeEnough {
                session_id: session.id,
            },
            now,
        )
        .unwrap();
    assert!(
        timer
            .enough
            .session
            .as_ref()
            .unwrap()
            .deadline_boot_ms
            .is_some()
    );

    let effects = timer.handle_event(Event::Tick, clock(1, 0));
    assert!(!timer.config.enough.enabled);
    assert_eq!(timer.config.enough.limit, Ms(14_400_000));
    assert_eq!(timer.enough.used_ms, 0);
    assert!(timer.enough.session.is_none());
    assert!(effects.contains(&Effect::StopOverlay {
        session_id: session.id,
    }));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::RequestPoweroff { .. }))
    );
}

#[test]
fn missed_midnight_selects_todays_profile_on_wake_and_restart() {
    let config = config(true);
    let mut timer = start(config.clone(), clock(0, DAY_MS - 1_000));
    timer.handle_event(Event::SuspendStarted, clock(0, DAY_MS - 1));
    timer.handle_event(Event::SuspendEnded, clock(1, NOON));
    assert_eq!(timer.config.schedule.mini.interval, Ms(900_000));
    for boot in ["boot", "new-boot"] {
        let now = clock(2, NOON);
        let timer = load(&timer, config.clone(), boot, now);
        assert_eq!(timer.config.schedule, config.schedule);
        assert_eq!(timer.config.enough, config.enough);
        assert!(!timer.has_pending_config());
    }
}

#[test]
fn moving_the_clock_back_does_not_bypass_todays_locked_profile() {
    let config = config(true);
    let mut timer = start(config.clone(), clock(1, NOON));
    timer.replace_config(config, clock(0, NOON));
    assert_eq!(timer.config.schedule.mini.interval, Ms(900_000));
    assert!(!timer.has_pending_config());
}
