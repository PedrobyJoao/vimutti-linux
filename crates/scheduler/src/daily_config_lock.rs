use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use hyprbreathe_core::{AppConfig as Config, ClockSample as Clock};
use hyprbreathe_core::{EnoughConfig, ScheduleConfig};
use hyprbreathe_core::{ReminderProfile, Weekday};
use serde::{Deserialize, Serialize};

use crate::enough::local_day;

/// Today's rules and the latest accepted preferences for tomorrow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyConfigLock {
    day: String,
    active: Rules,
    pending: Option<Rules>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Rules {
    enabled: bool,
    schedule: ScheduleConfig,
    enough: EnoughConfig,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    profiles: BTreeMap<String, ReminderProfile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    weekly_schedule: BTreeMap<Weekday, String>,
}

impl Rules {
    fn from_config(config: &Config) -> Self {
        Self {
            enabled: config.daily_config_lock.enabled,
            schedule: config.schedule.clone(),
            enough: config.enough.clone(),
            profiles: config.profiles.clone(),
            weekly_schedule: config.weekly_schedule.clone(),
        }
    }

    fn apply(&self, config: &mut Config, day: &str) {
        config.daily_config_lock.enabled = self.enabled;
        config.schedule = self.schedule.clone();
        config.enough = self.enough.clone();
        config.profiles = self.profiles.clone();
        config.weekly_schedule = self.weekly_schedule.clone();
        let date: NaiveDate = day.parse().expect("valid local date");
        let day = match date.weekday() {
            chrono::Weekday::Mon => Weekday::Mon,
            chrono::Weekday::Tue => Weekday::Tue,
            chrono::Weekday::Wed => Weekday::Wed,
            chrono::Weekday::Thu => Weekday::Thu,
            chrono::Weekday::Fri => Weekday::Fri,
            chrono::Weekday::Sat => Weekday::Sat,
            chrono::Weekday::Sun => Weekday::Sun,
        };
        if let Some(profile) = self
            .weekly_schedule
            .get(&day)
            .and_then(|name| self.profiles.get(name))
        {
            profile.apply(&mut config.schedule, &mut config.enough);
        }
    }
}

impl DailyConfigLock {
    pub(crate) fn new(config: &Config, now: Clock) -> Self {
        Self {
            day: local_day(now.wall_unix_ms).0,
            active: Rules::from_config(config),
            pending: None,
        }
    }

    pub(crate) fn advance(&mut self, cfg: &mut Config, now: Clock) {
        let day = local_day(now.wall_unix_ms).0;
        // A backwards clock adjustment must not unlock today's rules.
        if day <= self.day {
            return;
        }
        self.day = day;
        if let Some(rules) = self.pending.take() {
            self.active = rules;
        }
        self.active.apply(cfg, &self.day);
    }

    pub(crate) fn replace(&mut self, cfg: &mut Config, now: Clock) {
        let requested = Rules::from_config(cfg);
        self.advance(cfg, now);
        if !self.active.enabled {
            if requested.enabled {
                // Enabling freezes the rules already active today.
                self.active.enabled = true;
            } else {
                self.active = requested.clone();
            }
        }
        let changed = requested != self.active;
        self.pending = changed.then_some(requested);
        self.active.apply(cfg, &self.day);
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
}
