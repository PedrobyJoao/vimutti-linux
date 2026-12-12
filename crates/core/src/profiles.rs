use serde::{Deserialize, Serialize};

use crate::DurationMs;
use crate::{EnoughConfig as Enough, ScheduleConfig as Schedule};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

/// Only schedule and Enough settings can vary by weekday.
#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReminderProfile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<ScheduleOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enough: Option<EnoughOverride>,
}

#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mini: Option<TimingOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long: Option<TimingOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<TimingOverride>,
}

#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimingOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<DurationMs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<DurationMs>,
}

#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnoughOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<DurationMs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poweroff_countdown: Option<DurationMs>,
}

impl ReminderProfile {
    /// Apply explicit fields, preserving the caller's base settings.
    pub fn apply(&self, times: &mut Schedule, daily: &mut Enough) {
        if let Some(overrides) = &self.schedule {
            if let Some(timing) = &overrides.mini {
                let mini = &mut times.mini;
                timing.apply(&mut mini.interval, &mut mini.duration);
            }
            if let Some(timing) = &overrides.long {
                let long = &mut times.long;
                timing.apply(&mut long.interval, &mut long.duration);
            }
            if let Some(timing) = &overrides.rest {
                let rest = &mut times.rest;
                timing.apply(&mut rest.interval, &mut rest.duration);
            }
        }
        if let Some(overrides) = &self.enough {
            if let Some(enabled) = overrides.enabled {
                daily.enabled = enabled;
            }
            if let Some(limit) = overrides.limit {
                daily.limit = limit;
            }
            if let Some(countdown) = overrides.poweroff_countdown {
                daily.poweroff_countdown = countdown;
            }
        }
    }
}

impl TimingOverride {
    fn apply(&self, interval: &mut DurationMs, len: &mut DurationMs) {
        if let Some(value) = self.interval {
            *interval = value;
        }
        if let Some(value) = self.duration {
            *len = value;
        }
    }
}
