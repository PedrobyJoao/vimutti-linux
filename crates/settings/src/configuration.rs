use std::{cell::Cell, rc::Rc};

use gtk::{gio, prelude::*};
use gtk4 as gtk;
use hyprbreathe_core::{Command, ConfigurationStatus};
use serde::Deserialize;

#[derive(Deserialize)]
struct DaemonStatus {
    #[serde(default)]
    configuration: ConfigurationStatus,
}

pub(super) fn apply(label: &gtk::Label, status: &ConfigurationStatus) {
    let notice = status.notice();
    label.set_text(notice.unwrap_or_default());
    label.set_visible(notice.is_some());
    if status.reload_error.is_some() {
        label.add_css_class("error");
    } else {
        label.remove_css_class("error");
    }
}

pub(super) fn watch(window: &gtk::ApplicationWindow, label: &gtk::Label) {
    watch_inner(window, label, None);
}

pub(super) fn watch_invalid(
    window: &gtk::ApplicationWindow,
    notice: &gtk::Label,
    message: &gtk::Label,
) {
    watch_inner(window, notice, Some(message.clone()));
}

pub(super) fn apply_file_status(
    window: &gtk::ApplicationWindow,
    message: &gtk::Label,
    result: &Result<(), String>,
) {
    match result {
        Ok(()) => {
            window.set_title(Some("Settings"));
            message.set_text(
                "Configuration file is valid. Reopen Settings to \
                 edit preferences. Reload status is shown below.",
            );
            message.remove_css_class("settings-error");
        }
        Err(error) => {
            window.set_title(Some("Configuration not applied"));
            message.set_text(&format!(
                "Configuration could not be loaded.\n\
                 Changes were not applied.\n\
                 Fix the file and reopen Settings.\n\n{error}"
            ));
            message.add_css_class("settings-error");
        }
    }
}

fn watch_inner(
    window: &gtk::ApplicationWindow,
    label: &gtk::Label,
    file_message: Option<gtk::Label>,
) {
    let refreshing = Rc::new(Cell::new(false));
    let weak = window.downgrade();
    let label = label.clone();
    let refresh = move || {
        if refreshing.replace(true) {
            return;
        }
        let refreshing = refreshing.clone();
        let weak = weak.clone();
        let label = label.clone();
        let file_message = file_message.clone();
        let check_file = file_message.is_some();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let file = check_file.then(|| {
                    hyprbreathe_config::load()
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                });
                let status = super::request_daemon(Command::Status).and_then(|data| {
                    serde_json::from_value::<DaemonStatus>(data).map_err(|error| error.to_string())
                });
                (status, file)
            })
            .await;
            refreshing.set(false);
            let Some(window) = weak.upgrade() else {
                return;
            };
            let status = match result {
                Ok((status, file)) => {
                    if let (Some(message), Some(file)) = (file_message, file) {
                        apply_file_status(&window, &message, &file);
                    }
                    status
                }
                Err(_) => Err("Could not read configuration status.".into()),
            };
            match status {
                Ok(status) => apply(&label, &status.configuration),
                _ => {
                    label.set_text(
                        "Could not verify applied configuration: \
                         daemon status is unavailable.",
                    );
                    label.add_css_class("error");
                    label.set_visible(true);
                }
            }
        });
    };
    refresh();
    let weak = window.downgrade();
    let timer = glib::timeout_add_seconds_local(1, move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        refresh();
        glib::ControlFlow::Continue
    });
    let timer = std::cell::RefCell::new(Some(timer));
    window.connect_close_request(move |_| {
        if let Some(timer) = timer.borrow_mut().take() {
            timer.remove();
        }
        glib::Propagation::Proceed
    });
}
