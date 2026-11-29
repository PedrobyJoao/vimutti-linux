use std::{cell::Cell, ffi::OsStr, rc::Rc};

use gtk::{gio, prelude::*};
use gtk4 as gtk;
use hyprbreathe_core::{BreakKind, Command, ReminderCountdowns};
use serde::Deserialize;

pub fn run() -> Result<(), String> {
    let instance = hyprbreathe_config::RuntimeInstance::current();
    let application = gtk::Application::builder()
        .application_id(instance.status_application_id())
        .build();
    application.connect_activate(move |application| {
        if let Some(window) = application.active_window() {
            window.present();
            return;
        }
        install_css();
        build_window(application, instance).present();
    });
    application.run_with_args(&[instance.name()]);
    Ok(())
}

#[derive(Debug, Deserialize)]
struct Status {
    state: String,
    paused: bool,
    idle: bool,
    awaiting_resume: bool,
    break_kind: Option<BreakKind>,
    remaining_ms: Option<u64>,
    // Older daemons: show unavailable rather than invented timers.
    reminders: Option<ReminderCountdowns>,
    #[serde(default)]
    daily_remaining_ms: DailyRemaining,
    enough: DailyUsage,
    #[serde(default)]
    configuration: hyprbreathe_core::ConfigurationStatus,
}

#[derive(Debug, Deserialize)]
struct DailyUsage {
    used_ms: u64,
}

#[derive(Debug, Default)]
enum DailyRemaining {
    #[default]
    Unknown,
    Disabled,
    Remaining(u64),
}

impl<'de> Deserialize<'de> for DailyRemaining {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Option::<u64>::deserialize(deserializer)?;
        Ok(value.map_or(Self::Disabled, Self::Remaining))
    }
}

impl DailyRemaining {
    fn text(&self) -> String {
        match self {
            Self::Unknown => "Unavailable".into(),
            Self::Disabled => "Disabled".into(),
            Self::Remaining(ms) => usage_time(*ms),
        }
    }
}

impl Status {
    fn state_label(&self) -> &'static str {
        match self.state.as_str() {
            "enough" => "Daily limit reached",
            "poweroff-countdown" => "Shutting down soon",
            "poweroff-failed" => "Shutdown failed",
            _ if self.paused => "Paused",
            _ if self.idle => "Idle",
            _ if self.awaiting_resume => "Waiting for resume",
            "mini-break" => "Mini break",
            "long-break" => "Long break",
            "rest-break" => "Rest break",
            "running" => "Running",
            state if state.starts_with("pre-") => "Running",
            _ => "Unavailable",
        }
    }

    fn row(&self, kind: BreakKind) -> (String, &'static str) {
        if self.paused || self.idle {
            return ("—".into(), "");
        }
        let active = matches!(
            self.state.as_str(),
            "mini-break" | "long-break" | "rest-break"
        );
        if active && self.break_kind == Some(kind) {
            return if self.awaiting_resume {
                ("Complete".into(), "")
            } else {
                (countdown(self.remaining_ms), "ACTIVE")
            };
        }
        let Some(reminders) = &self.reminders else {
            return ("—".into(), "");
        };
        let remaining = match kind {
            BreakKind::Mini => reminders.mini_ms,
            BreakKind::Long => reminders.long_ms,
            BreakKind::Rest => reminders.rest_ms,
        };
        let badge = if reminders.next_kind == kind {
            "NEXT"
        } else {
            ""
        };
        (countdown(remaining), badge)
    }
}

#[derive(Clone)]
struct Row {
    container: gtk::Box,
    value: gtk::Label,
    badge: gtk::Label,
}

impl Row {
    fn new(title: &str) -> Self {
        let horizontal = gtk::Orientation::Horizontal;
        let container = gtk::Box::new(horizontal, 12);
        container.add_css_class("reminder-row");
        let label = gtk::Label::new(Some(title));
        label.set_halign(gtk::Align::Start);
        label.set_hexpand(true);
        let value = gtk::Label::new(Some("—"));
        value.add_css_class("reminder-time");
        value.set_selectable(true);
        let badge = gtk::Label::new(None);
        badge.add_css_class("reminder-badge");
        // Reserve space so highlighting never shifts the countdowns.
        badge.set_width_chars(6);
        container.append(&label);
        container.append(&value);
        container.append(&badge);
        Self {
            container,
            value,
            badge,
        }
    }

    fn apply(&self, value: &str, badge: &str) {
        self.value.set_text(value);
        self.badge.set_text(badge);
        if badge.is_empty() {
            self.container.remove_css_class("reminder-next");
        } else {
            self.container.add_css_class("reminder-next");
        }
    }
}

#[derive(Clone)]
struct Widgets {
    state: gtk::Label,
    rows: [Row; 3],
    usage: gtk::Label,
    remaining: gtk::Label,
    error: gtk::Label,
    refreshing: Rc<Cell<bool>>,
}

impl Widgets {
    fn apply(&self, status: &Status) {
        self.state.set_text(status.state_label());
        use BreakKind::{Long, Mini, Rest};
        let kinds = [Mini, Long, Rest];
        for (row, kind) in self.rows.iter().zip(kinds) {
            let (value, badge) = status.row(kind);
            row.apply(&value, badge);
        }
        self.usage.set_text(&usage_time(status.enough.used_ms));
        self.remaining.set_text(&status.daily_remaining_ms.text());
        super::configuration::apply(&self.error, &status.configuration);
    }

    fn unavailable(&self, error: &str) {
        self.state.set_text("Daemon unavailable");
        for row in &self.rows {
            row.apply("—", "");
        }
        self.usage.set_text("—");
        self.remaining.set_text("—");
        self.show_error(error);
    }

    fn show_error(&self, error: &str) {
        self.error.set_text(error);
        self.error.add_css_class("error");
        self.error.set_visible(true);
    }

    fn refresh(&self, window: &gtk::ApplicationWindow) {
        if self.refreshing.replace(true) {
            return;
        }
        let widgets = self.clone();
        let window = window.downgrade();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(load_status).await;
            widgets.refreshing.set(false);
            if !window.upgrade().is_some_and(|w| w.is_visible()) {
                return;
            }
            match result {
                Ok(Ok(status)) => widgets.apply(&status),
                Ok(Err(error)) => widgets.unavailable(&error),
                Err(_) => {
                    widgets.unavailable("Could not read status.");
                }
            }
        });
    }
}

fn build_window(
    application: &gtk::Application,
    instance: hyprbreathe_config::RuntimeInstance,
) -> gtk::ApplicationWindow {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.set_margin_top(20);
    root.set_margin_bottom(20);
    root.set_margin_start(24);
    root.set_margin_end(24);

    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let title = gtk::Label::new(Some(instance.name()));
    title.set_halign(gtk::Align::Start);
    title.set_hexpand(true);
    title.add_css_class("status-title");
    let state = gtk::Label::new(Some("Connecting…"));
    state.add_css_class("dim-label");
    heading.append(&title);
    heading.append(&state);
    root.append(&heading);

    let reminders = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let rows = [
        Row::new("Mini break"),
        Row::new("Long break"),
        Row::new("Rest"),
    ];
    for row in &rows {
        reminders.append(&row.container);
    }
    root.append(&reminders);
    root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let summary = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let usage = summary_row(&summary, "Screen usage today");
    let remaining = summary_row(&summary, "Daily limit remaining");
    root.append(&summary);

    let error = gtk::Label::new(None);
    error.set_wrap(true);
    error.set_xalign(0.0);
    error.add_css_class("error");
    error.set_visible(false);
    root.append(&error);

    let settings = gtk::Button::with_label("Settings");
    settings.set_halign(gtk::Align::End);
    settings.set_valign(gtk::Align::End);
    settings.set_vexpand(true);
    root.append(&settings);

    let window = gtk::ApplicationWindow::builder()
        .application(application)
        .title(format!("{} Status", instance.name()))
        .default_width(460)
        .default_height(340)
        .child(&root)
        .build();
    let widgets = Widgets {
        state,
        rows,
        usage,
        remaining,
        error,
        refreshing: Rc::new(Cell::new(false)),
    };
    let controls = widgets.clone();
    settings.connect_clicked(move |_| {
        if let Err(error) = open_settings() {
            controls.show_error(&error);
        }
    });

    widgets.refresh(&window);
    let weak = window.downgrade();
    let timer = glib::timeout_add_seconds_local(1, move || {
        let Some(window) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        widgets.refresh(&window);
        glib::ControlFlow::Continue
    });
    let timer = std::cell::RefCell::new(Some(timer));
    window.connect_close_request(move |_| {
        if let Some(timer) = timer.borrow_mut().take() {
            timer.remove();
        }
        glib::Propagation::Proceed
    });
    window
}

fn summary_row(parent: &gtk::Box, title: &str) -> gtk::Label {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let label = gtk::Label::new(Some(title));
    label.set_hexpand(true);
    label.set_halign(gtk::Align::Start);
    let value = gtk::Label::new(Some("—"));
    value.add_css_class("numeric");
    value.set_selectable(true);
    row.append(&label);
    row.append(&value);
    parent.append(&row);
    value
}

fn load_status() -> Result<Status, String> {
    serde_json::from_value(super::request_daemon(Command::Status)?)
        .map_err(|error| format!("Invalid daemon status: {error}"))
}

fn open_settings() -> Result<(), String> {
    let executable = std::env::current_exe();
    let executable = executable.map_err(|e| e.to_string())?;
    gio::Subprocess::newv(
        &[executable.as_os_str(), OsStr::new("settings")],
        gio::SubprocessFlags::NONE,
    )
    .map_err(|error| format!("Could not open settings: {error}"))?;
    Ok(())
}

fn countdown(ms: Option<u64>) -> String {
    let Some(ms) = ms else { return "—".into() };
    let seconds = ms.div_ceil(1_000);
    if seconds >= 3_600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3_600,
            seconds / 60 % 60,
            seconds % 60,
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn usage_time(ms: u64) -> String {
    let minutes = ms / 60_000;
    if minutes >= 60 {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}m")
    }
}

fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(
        r#"
        .status-title { font-weight: 700; font-size: 1.1em; }
        .reminder-row { padding: 8px 10px; border-radius: 6px; }
        .reminder-time {
            font-size: 1.5em;
            font-weight: 600;
            font-variant-numeric: tabular-nums;
        }
        .reminder-badge { font-size: 0.75em; font-weight: 700; }
        .reminder-next {
            background-color: alpha(@theme_selected_bg_color, 0.15);
        }
        .numeric { font-variant-numeric: tabular-nums; }
        "#,
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> Status {
        Status {
            state: "running".into(),
            paused: false,
            idle: false,
            awaiting_resume: false,
            break_kind: None,
            remaining_ms: Some(272_000),
            reminders: Some(ReminderCountdowns {
                mini_ms: Some(272_000),
                long_ms: Some(1_390_000),
                rest_ms: Some(3_130_000),
                next_kind: BreakKind::Mini,
            }),
            daily_remaining_ms: DailyRemaining::Remaining(13_320_000),
            enough: DailyUsage { used_ms: 8_280_000 },
            configuration: Default::default(),
        }
    }

    #[test]
    fn formats_timers_without_rounding_down_early() {
        assert_eq!(countdown(Some(1)), "00:01");
        assert_eq!(countdown(Some(272_000)), "04:32");
        assert_eq!(countdown(Some(3_661_000)), "1:01:01");
        assert_eq!(countdown(Some(0)), "00:00");
        assert_eq!(countdown(None), "—");
        assert_eq!(usage_time(8_280_000), "2h 18m");
    }

    #[test]
    fn older_daemons_do_not_appear_to_have_disabled_the_limit() {
        let mut value = serde_json::json!({
            "state": "running", "paused": false, "idle": false,
            "awaiting_resume": false, "break_kind": null,
            "remaining_ms": 1_000, "enough": { "used_ms": 0 },
        });
        let copy = value.clone();
        let status: Status = serde_json::from_value(copy).unwrap();
        assert_eq!(status.daily_remaining_ms.text(), "Unavailable");
        value["daily_remaining_ms"] = serde_json::Value::Null;
        let copy = value.clone();
        let status: Status = serde_json::from_value(copy).unwrap();
        assert_eq!(status.daily_remaining_ms.text(), "Disabled");
        value["daily_remaining_ms"] = 13_320_000.into();
        let status: Status = serde_json::from_value(value).unwrap();
        assert_eq!(status.daily_remaining_ms.text(), "3h 42m");
    }

    #[test]
    fn displays_next_and_active_breaks() {
        let mut status = running();
        let mini = status.row(BreakKind::Mini);
        assert_eq!(mini, ("04:32".into(), "NEXT"));
        assert_eq!(status.row(BreakKind::Long), ("23:10".into(), ""));
        status.state = "mini-break".into();
        status.break_kind = Some(BreakKind::Mini);
        status.reminders = None;
        status.remaining_ms = Some(20_000);
        let mini = status.row(BreakKind::Mini);
        assert_eq!(mini, ("00:20".into(), "ACTIVE"));
        assert_eq!(status.row(BreakKind::Long), ("—".into(), ""));
        status.awaiting_resume = true;
        assert_eq!(status.state_label(), "Waiting for resume");
        let mini = status.row(BreakKind::Mini);
        assert_eq!(mini, ("Complete".into(), ""));
    }

    #[test]
    fn paused_and_idle_do_not_display_live_countdowns() {
        let mut status = running();
        status.paused = true;
        assert_eq!(status.state_label(), "Paused");
        assert_eq!(status.row(BreakKind::Mini), ("—".into(), ""));
        status.paused = false;
        status.idle = true;
        assert_eq!(status.state_label(), "Idle");
        assert_eq!(status.row(BreakKind::Mini), ("—".into(), ""));
    }

    #[test]
    #[ignore = "requires a graphical display"]
    fn gtk_window_updates_and_clears_stale_values() {
        gtk::init().unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.hyprbreathe.StatusTest")
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        use hyprbreathe_config::RuntimeInstance;
        let instance = RuntimeInstance::Development;
        let window = build_window(&app, instance);
        let root = window.child().unwrap();
        let heading = root.first_child().unwrap();
        let reminders = heading.next_sibling().unwrap();
        let mini = reminders.first_child().unwrap();
        let value = mini
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        let badge = value
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        let state = heading
            .last_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        // Update the actual window's widgets, including NEXT styling.
        let row = Row {
            container: mini.downcast().unwrap(),
            value,
            badge,
        };
        let widgets = Widgets {
            state,
            rows: [row, Row::new("Long"), Row::new("Rest")],
            usage: gtk::Label::new(None),
            remaining: gtk::Label::new(None),
            error: gtk::Label::new(None),
            refreshing: Rc::new(Cell::new(false)),
        };
        widgets.apply(&running());
        assert_eq!(widgets.rows[0].value.text(), "04:32");
        assert_eq!(widgets.rows[0].badge.text(), "NEXT");
        let mini = &widgets.rows[0];
        assert!(mini.container.has_css_class("reminder-next"));
        assert_eq!(widgets.usage.text(), "2h 18m");
        assert_eq!(widgets.remaining.text(), "3h 42m");
        widgets.unavailable("Connection lost");
        assert_eq!(widgets.rows[0].value.text(), "—");
        assert_eq!(widgets.rows[0].badge.text(), "");
        assert!(!mini.container.has_css_class("reminder-next"));
        assert_eq!(widgets.usage.text(), "—");
        assert_eq!(widgets.error.text(), "Connection lost");
        assert!(widgets.error.is_visible());
        widgets.apply(&running());
        assert!(!widgets.error.is_visible());
        let mut rejected = serde_json::json!({
            "state": "running", "paused": false, "idle": false,
            "awaiting_resume": false, "break_kind": null,
            "remaining_ms": 1_000, "enough": { "used_ms": 0 },
            "configuration": {
                "reload_error": "Changes were not applied; \
                    previous settings remain active.",
                "pending": false,
            },
        });
        let status = serde_json::from_value(rejected.clone()).unwrap();
        widgets.apply(&status);
        assert!(widgets.error.is_visible());
        assert!(widgets.error.text().contains("not applied"));
        // Normal refreshes must not hide a rejected reload.
        widgets.apply(&status);
        assert!(widgets.error.is_visible());
        rejected["configuration"]["reload_error"] = serde_json::Value::Null;
        rejected["configuration"]["pending"] = true.into();
        let status = serde_json::from_value(rejected).unwrap();
        widgets.apply(&status);
        assert!(widgets.error.is_visible());
        assert!(widgets.error.text().contains("midnight"));
        assert!(!widgets.error.has_css_class("error"));
        widgets.apply(&running());
        assert!(!widgets.error.is_visible());
        let horizontal = gtk::Orientation::Horizontal;
        assert!(root.measure(horizontal, -1).0 <= 460);
        window.close();

        let invalid = crate::invalid_config_window(&app, "bad TOML");
        let message = invalid
            .child()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(message.text().contains("Changes were not applied"));
        assert!(message.text().contains("bad TOML"));
        crate::configuration::apply_file_status(&invalid, &message, &Ok(()));
        assert_eq!(invalid.title().as_deref(), Some("Settings"));
        assert!(!message.text().contains("not applied"));
        assert!(!message.has_css_class("settings-error"));
        crate::configuration::apply_file_status(&invalid, &message, &Err("new parse error".into()));
        assert!(message.text().contains("new parse error"));
        assert!(message.has_css_class("settings-error"));
        invalid.close();
    }
}
