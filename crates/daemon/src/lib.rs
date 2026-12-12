use std::{
    collections::VecDeque,
    ffi::OsString,
    fs,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
    process::Stdio,
};

use anyhow::{Context, Result};
use tokio::{
    process::{Child, Command as TokioCommand},
    signal::unix::{SignalKind, signal},
    sync::mpsc,
    time::{Duration, Instant, interval},
};
use vimutti_coop::{CoopAction, Invite};
use vimutti_core::{
    BreakSessionId, Command, CompletionSound, CoopConfig, CoopMode, OverlayLaunch, OverlayRequest,
    OverlaySettings, Response,
};
use vimutti_ipc::{IPC_VERSION, IncomingRequest, Server};
use vimutti_platform_linux::{
    DesktopState, EventSoundClient, HyprlandClient, LinuxClock, NotificationClient, PowerEvent,
    SELF_EXECUTABLE, StateStore, probe_wayland_globals, spawn_desktop_monitor,
    spawn_logind_monitor,
};
use vimutti_scheduler::{Effect, Scheduler, SchedulerEvent, SchedulerStatus};
use vimutti_tray::{TrayAction, TrayController, TrayState};

mod coop;

#[cfg(test)]
mod reload_tests;

use coop::{AcceptedEvent, CoopRuntime};

pub async fn run() -> Result<()> {
    let instance = vimutti_config::RuntimeInstance::current();
    let mut config = vimutti_config::load().context("load configuration")?;
    let socket_path = vimutti_config::socket_path();
    let state_store = StateStore::new(vimutti_config::state_path());
    let clock = LinuxClock;
    let now = clock.sample()?;
    let boot_id = clock.boot_id()?;
    // Enough recovery is independent of ordinary break recovery.
    let snapshot = match state_store.load() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            tracing::error!(%error, "state is corrupt; starting a fresh schedule");
            let _ = state_store.quarantine_corrupt();
            None
        }
    };
    let mut scheduler = match snapshot {
        Some(snapshot) => Scheduler::restore(
            config.clone(),
            boot_id,
            now,
            socket_path.display().to_string(),
            snapshot,
        ),
        None => Scheduler::new(
            config.clone(),
            boot_id,
            now,
            socket_path.display().to_string(),
        ),
    };
    state_store.save(&scheduler.snapshot())?;

    let (coop_event_sender, mut coop_event_receiver) = mpsc::channel(64);
    let mut coop = CoopRuntime::new(config.coop.clone(), coop_event_sender);

    let server = Server::bind(&socket_path)?;
    let (request_sender, mut request_receiver) = mpsc::channel::<IncomingRequest>(32);
    tokio::spawn(async move {
        if let Err(error) = server.run(request_sender).await {
            tracing::error!(%error, "IPC server stopped");
        }
    });

    let (power_sender, mut power_receiver) = mpsc::channel(16);
    spawn_logind_monitor(power_sender);
    let mut display_receiver = spawn_desktop_monitor().await;
    let now = clock.sample()?;
    let desktop = *display_receiver.borrow_and_update();
    scheduler.handle_event(SchedulerEvent::SuspendEnded, now);
    scheduler.handle_event(desktop_event(desktop), now);
    while let Ok(event) = power_receiver.try_recv() {
        let event = match event {
            PowerEvent::PreparingForSleep => SchedulerEvent::SuspendStarted,
            PowerEvent::Resumed => SchedulerEvent::SuspendEnded,
        };
        scheduler.handle_event(event, now);
    }
    state_store.save(&scheduler.snapshot())?;

    let notifications = NotificationClient::new(instance.display_name());
    let event_sounds = match EventSoundClient::new(&completion_sound_directory(instance)) {
        Ok(client) => Some(client),
        Err(error) => {
            tracing::warn!(%error, "event sound integration unavailable");
            None
        }
    };
    let mut overlay = OverlaySupervisor::new(&config);
    apply_effects(
        if coop.holds_local_schedule() {
            Vec::new()
        } else {
            scheduler.startup_effects(now)
        },
        &mut overlay,
        &notifications,
        event_sounds.as_ref(),
        config.completion.sound,
        &mut scheduler,
        &state_store,
    )
    .await;

    let (tray_sender, mut tray_receiver) = mpsc::unbounded_channel();
    let mut tray = TrayController::new(tray_sender, instance.name(), instance.display_name());
    let mut tray_enabled = config.tray.enabled;
    if let Err(error) = tray
        .set_enabled(tray_enabled, tray_state(scheduler.status(now)))
        .await
    {
        tracing::warn!(%error, "tray integration unavailable");
    }

    let mut shortcut_guard = HyprlandShortcutGuard::new(instance.hyprland_submap());
    shortcut_guard.initialize(&config).await;
    shortcut_guard
        .reconcile(
            &config,
            scheduler.shortcut_inhibition_enabled(),
            &scheduler.status(now),
        )
        .await;

    let mut ticker = interval(Duration::from_millis(250));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut recent_requests: VecDeque<(uuid::Uuid, Response)> = VecDeque::new();
    let mut config_reload_error = None;
    let mut terminate = signal(SignalKind::terminate()).context("install SIGTERM handler")?;
    let mut next_coop_publish = Instant::now();
    let mut next_checkpoint = Instant::now() + Duration::from_secs(5);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let now = clock.sample()?;
                if coop.take_fallback_transition() {
                    tracing::warn!("co-op host timed out; starting a fresh local schedule");
                    let effects = scheduler.reset_after_coop_disconnect(now);
                    state_store.save(&scheduler.snapshot())?;
                    apply_effects(
                        effects,
                        &mut overlay,
                        &notifications,
                        event_sounds.as_ref(),
                        config.completion.sound,
                        &mut scheduler,
                        &state_store,
                    ).await;
                }
                if !coop.holds_local_schedule() || coop.has_fresh_snapshot() {
                    let previous = scheduler.state().clone();
                    let mut effects = if coop.holds_local_schedule() {
                        Vec::new()
                    } else {
                        let desktop = *display_receiver.borrow();
                        scheduler.handle_event(desktop_event(desktop), now)
                    };
                    effects.extend(scheduler.handle_event(
                        SchedulerEvent::Tick, now,
                    ));
                    let transition = std::mem::discriminant(&previous)
                        != std::mem::discriminant(scheduler.state())
                        || !effects.is_empty();
                    if !coop.has_fresh_snapshot()
                        && (transition || Instant::now() >= next_checkpoint)
                    {
                        state_store.save(&scheduler.snapshot())?;
                        next_checkpoint = Instant::now()
                            + Duration::from_secs(5);
                    }
                    apply_effects(
                        effects,
                        &mut overlay,
                        &notifications,
                        event_sounds.as_ref(),
                        config.completion.sound,
                        &mut scheduler,
                        &state_store,
                    ).await;
                }
                if let Some((session_id, reason)) = overlay.poll_exit().await? {
                    let status = scheduler.status(now);
                    if status.active_session == Some(session_id)
                        && (status.remaining_ms.unwrap_or_default() > 1_000
                            || status.awaiting_resume
                            || status.enough.session.is_some())
                    {
                        let previous = scheduler.snapshot();
                        let effects = scheduler.handle_event(
                            SchedulerEvent::OverlayFailed { session_id, reason },
                            now,
                        );
                        persist_if_changed(&state_store, &scheduler, &previous)?;
                        apply_effects(
                            effects,
                            &mut overlay,
                            &notifications,
                            event_sounds.as_ref(),
                            config.completion.sound,
                            &mut scheduler,
                            &state_store,
                        ).await;
                    }
                }
                // Scheduler effects (including midnight cancellation)
                // take precedence over any pending overlay retry.
                overlay.retry_pending().await;
            }
            Some(incoming) = request_receiver.recv() => {
                let desktop = *display_receiver.borrow();
                if let Some((_, cached)) = recent_requests.iter().find(|(id, _)| *id == incoming.request.request_id) {
                    let _ = incoming.respond_to.send(cached.clone());
                    continue;
                }
                let response = handle_request(
                    &incoming,
                    &clock,
                    &state_store,
                    &mut scheduler,
                    &mut config,
                    &mut config_reload_error,
                    &mut overlay,
                    &notifications,
                    event_sounds.as_ref(),
                    &mut coop,
                    desktop,
                    tray.available(),
                ).await;
                if coop.is_host() {
                    next_coop_publish = Instant::now();
                }
                recent_requests.push_back((incoming.request.request_id, response.clone()));
                if recent_requests.len() > 128 {
                    recent_requests.pop_front();
                }
                let _ = incoming.respond_to.send(response);
            }
            Some(action) = tray_receiver.recv() => {
                let desktop = *display_receiver.borrow();
                match action {
                    TrayAction::Command(command) => {
                        match execute_command(
                            &command,
                            CommandOrigin::Local,
                            &clock,
                            &state_store,
                            &mut scheduler,
                            &mut config,
                            &mut config_reload_error,
                            &mut overlay,
                            &notifications,
                            event_sounds.as_ref(),
                            &mut coop,
                            desktop,
                            tray.available(),
                        ).await {
                            Ok((message, _)) => tracing::info!(%message, "tray command handled"),
                            Err(error) => tracing::warn!(%error, "tray command failed"),
                        }
                        if coop.is_host() {
                            next_coop_publish = Instant::now();
                        }
                    }
                    TrayAction::OpenSettings => {
                        if let Err(error) = spawn_settings().await {
                            tracing::warn!(error = %format_args!("{error:#}"), "failed to open settings");
                        }
                    }
                }
            }
            Some(event) = power_receiver.recv() => {
                if coop.holds_local_schedule() {
                    continue;
                }
                tracing::info!(?event, "logind state changed");
                let now = clock.sample()?;
                let scheduler_event = match event {
                    PowerEvent::PreparingForSleep => SchedulerEvent::SuspendStarted,
                    PowerEvent::Resumed => SchedulerEvent::SuspendEnded,
                };
                let effects = scheduler.handle_event(scheduler_event, now);
                state_store.save(&scheduler.snapshot())?;
                apply_effects(
                    effects,
                    &mut overlay,
                    &notifications,
                    event_sounds.as_ref(),
                    config.completion.sound,
                    &mut scheduler,
                    &state_store,
                ).await;
                if coop.is_host() {
                    next_coop_publish = Instant::now();
                }
            }
            Ok(()) = display_receiver.changed() => {
                let desktop = *display_receiver.borrow_and_update();
                if coop.holds_local_schedule() {
                    continue;
                }
                let now = clock.sample()?;
                let effects = scheduler.handle_event(
                    desktop_event(desktop),
                    now,
                );
                state_store.save(&scheduler.snapshot())?;
                apply_effects(
                    effects,
                    &mut overlay,
                    &notifications,
                    event_sounds.as_ref(),
                    config.completion.sound,
                    &mut scheduler,
                    &state_store,
                ).await;
                if coop.is_host() {
                    next_coop_publish = Instant::now();
                }
            }
            Some(event) = coop_event_receiver.recv() => {
                let desktop = *display_receiver.borrow();
                match coop.accept(event) {
                    AcceptedEvent::Snapshot(snapshot) => {
                        let now = clock.sample()?;
                        let effects = scheduler.adopt_coop_snapshot(&snapshot, now);
                        apply_effects(
                            effects,
                            &mut overlay,
                            &notifications,
                            event_sounds.as_ref(),
                            config.completion.sound,
                            &mut scheduler,
                            &state_store,
                        ).await;
                    }
                    AcceptedEvent::ActionRequest { request_id, action } => {
                        let command = action.into_command();
                        match execute_command(
                            &command,
                            CommandOrigin::CoopGuest,
                            &clock,
                            &state_store,
                            &mut scheduler,
                            &mut config,
                            &mut config_reload_error,
                            &mut overlay,
                            &notifications,
                            event_sounds.as_ref(),
                            &mut coop,
                            desktop,
                            tray.available(),
                        ).await {
                            Ok((message, _)) => tracing::info!(%request_id, %message, "co-op action handled"),
                            Err(error) => tracing::warn!(%request_id, %error, "co-op action rejected"),
                        }
                        next_coop_publish = Instant::now();
                    }
                    AcceptedEvent::Error(error) => tracing::warn!(%error, "co-op relay error"),
                    AcceptedEvent::StateChanged | AcceptedEvent::Stale => {}
                }
            }
            result = tokio::signal::ctrl_c() => {
                result?;
                overlay.stop_any().await;
                break;
            }
            _ = terminate.recv() => {
                overlay.stop_any().await;
                break;
            }
        }

        if coop.is_host() && Instant::now() >= next_coop_publish {
            let now = clock.sample()?;
            let (host_id, revision) = coop.next_snapshot_identity();
            let (snapshot, scheduler_changed) = scheduler.coop_snapshot(host_id, revision, now);
            if scheduler_changed {
                state_store.save(&scheduler.snapshot())?;
            }
            coop.publish(snapshot);
            next_coop_publish = Instant::now() + Duration::from_secs(1);
        }

        let now = clock.sample()?;
        let status = scheduler.status(now);
        let next_tray_state = tray_state(status.clone());
        if config.tray.enabled != tray_enabled {
            tray_enabled = config.tray.enabled;
            if let Err(error) = tray.set_enabled(tray_enabled, next_tray_state).await {
                tracing::warn!(%error, "tray integration unavailable");
            }
        } else if tray_enabled {
            tray.update(next_tray_state).await;
        }
        shortcut_guard
            .reconcile(&config, scheduler.shortcut_inhibition_enabled(), &status)
            .await;
    }
    shortcut_guard.release().await;
    state_store.save(&scheduler.snapshot())?;
    Ok(())
}

fn completion_sound_directory(instance: vimutti_config::RuntimeInstance) -> PathBuf {
    match instance {
        vimutti_config::RuntimeInstance::Production => std::env::current_exe()
            .ok()
            .and_then(|executable| installed_data_directory(&executable))
            .filter(|directory| directory.is_dir())
            .unwrap_or_else(|| PathBuf::from("/usr/share/vimutti")),
        vimutti_config::RuntimeInstance::Development => {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../platform-linux/assets")
        }
    }
}

fn installed_data_directory(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()?
        .parent()
        .map(|prefix| prefix.join("share/vimutti"))
}

async fn spawn_settings() -> Result<()> {
    let mut child = TokioCommand::new(SELF_EXECUTABLE)
        .arg("settings")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("start settings process")?;
    tokio::spawn(async move {
        if let Err(error) = child.wait().await {
            tracing::warn!(%error, "settings process could not be reaped");
        }
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn handle_request(
    incoming: &IncomingRequest,
    clock: &LinuxClock,
    state_store: &StateStore,
    scheduler: &mut Scheduler,
    config: &mut vimutti_core::AppConfig,
    config_reload_error: &mut Option<String>,
    overlay: &mut OverlaySupervisor,
    notifications: &NotificationClient,
    event_sounds: Option<&EventSoundClient>,
    coop: &mut CoopRuntime,
    desktop: DesktopState,
    tray_available: bool,
) -> Response {
    let request_id = incoming.request.request_id;
    let result = execute_command(
        &incoming.request.command,
        CommandOrigin::Local,
        clock,
        state_store,
        scheduler,
        config,
        config_reload_error,
        overlay,
        notifications,
        event_sounds,
        coop,
        desktop,
        tray_available,
    )
    .await;

    match result {
        Ok((message, data)) => Response {
            version: IPC_VERSION,
            request_id,
            ok: true,
            message,
            data,
        },
        Err(error) => Response {
            version: IPC_VERSION,
            request_id,
            ok: false,
            message: format!("{error:#}"),
            data: None,
        },
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CommandOrigin {
    Local,
    CoopGuest,
}

#[allow(clippy::too_many_arguments)]
async fn execute_command(
    command: &Command,
    origin: CommandOrigin,
    clock: &LinuxClock,
    state_store: &StateStore,
    scheduler: &mut Scheduler,
    config: &mut vimutti_core::AppConfig,
    config_reload_error: &mut Option<String>,
    overlay: &mut OverlaySupervisor,
    notifications: &NotificationClient,
    event_sounds: Option<&EventSoundClient>,
    coop: &mut CoopRuntime,
    desktop: DesktopState,
    tray_available: bool,
) -> Result<(String, Option<serde_json::Value>)> {
    let now = clock.sample()?;
    if coop.holds_local_schedule()
        && let Some(action) = CoopAction::from_command(command)
    {
        let request_id = coop.request_action(action)?;
        return Ok((
            "request sent to co-op host".into(),
            Some(serde_json::json!({ "request_id": request_id })),
        ));
    }
    match command {
        Command::Status => Ok((
            "status".into(),
            Some(status_data(scheduler, now, config_reload_error)?),
        )),
        Command::Outputs => {
            let outputs = match HyprlandClient::from_env() {
                Ok(client) => client.outputs().await.unwrap_or_default(),
                Err(_) => Vec::new(),
            };
            Ok(("outputs".into(), Some(serde_json::to_value(outputs)?)))
        }
        Command::Doctor => {
            let instance = vimutti_config::RuntimeInstance::current();
            let break_submap = instance.hyprland_submap();
            let hyprland = HyprlandClient::from_env().ok();
            let hyprland_current_submap = match &hyprland {
                Some(client) => client.current_submap().await.ok(),
                None => None,
            };
            let vimutti_submap_registered = match &hyprland {
                Some(client) => client.submap_exists(break_submap).await.ok(),
                None => None,
            };
            let notification_capabilities = notifications.capabilities().await.unwrap_or_default();
            let wayland_globals = tokio::task::spawn_blocking(probe_wayland_globals)
                .await
                .context("Wayland probe task failed")??;
            let protocol = |name: &str| {
                wayland_globals
                    .iter()
                    .find(|global| global.interface == name)
                    .map(|global| global.version)
            };
            let report = serde_json::json!({
                "instance": instance.name(),
                "config_path": vimutti_config::config_path(),
                "state_path": state_store.path(),
                "socket_path": vimutti_config::socket_path(),
                "wayland_display": std::env::var("WAYLAND_DISPLAY").ok(),
                "hyprland_ipc": hyprland.as_ref().is_some_and(HyprlandClient::available),
                "hyprland": {
                    "submap_fallback_enabled": config.hyprland.submap_fallback,
                    "current_submap": hyprland_current_submap,
                    "vimutti_submap_registered": vimutti_submap_registered,
                },
                "idle": {
                    "source": "hyprland-display-power-and-lock",
                    "display_power_available":
                        desktop.displays_off.is_some(),
                    "lock_available": desktop.locked.is_some(),
                    "displays_off": desktop.displays_off,
                    "locked": desktop.locked,
                    "recover_screen_time": true,
                },
                "notifications": notification_capabilities,
                "tray": {
                    "enabled": config.tray.enabled,
                    "available": tray_available,
                },
                "protocols": {
                    "zwlr_layer_shell_v1": protocol("zwlr_layer_shell_v1"),
                    "wp_fractional_scale_manager_v1": protocol("wp_fractional_scale_manager_v1"),
                    "zxdg_output_manager_v1": protocol("zxdg_output_manager_v1"),
                    "zwp_keyboard_shortcuts_inhibit_manager_v1": protocol("zwp_keyboard_shortcuts_inhibit_manager_v1"),
                },
                "wayland_globals": wayland_globals,
                "boot_id": clock.boot_id()?,
            });
            Ok(("doctor report".into(), Some(report)))
        }
        Command::CoopHost { relay_url } => {
            let token = uuid::Uuid::new_v4().simple().to_string();
            let invite = Invite::new(relay_url, &token)?;
            config.coop = CoopConfig {
                mode: CoopMode::Host,
                relay_url: Some(invite.relay_url().into()),
                room_token: Some(invite.room_token().into()),
                disconnect_grace: config.coop.disconnect_grace,
            };
            vimutti_config::save(config)?;
            coop.reconfigure(config.coop.clone());
            Ok((
                "co-op room created".into(),
                Some(serde_json::json!({
                    "invite": invite.to_string(),
                    "status": coop.status_json(),
                })),
            ))
        }
        Command::CoopJoin { invite } => {
            let invite = Invite::parse(invite)?;
            config.coop = CoopConfig {
                mode: CoopMode::Guest,
                relay_url: Some(invite.relay_url().into()),
                room_token: Some(invite.room_token().into()),
                disconnect_grace: config.coop.disconnect_grace,
            };
            vimutti_config::save(config)?;
            coop.reconfigure(config.coop.clone());
            overlay.stop_any().await;
            Ok(("joining co-op room".into(), Some(coop.status_json())))
        }
        Command::CoopLeave => {
            let disconnect_grace = config.coop.disconnect_grace;
            config.coop = CoopConfig {
                disconnect_grace,
                ..CoopConfig::default()
            };
            vimutti_config::save(config)?;
            coop.reconfigure(config.coop.clone());
            let effects = scheduler.reset_after_coop_disconnect(now);
            state_store.save(&scheduler.snapshot())?;
            apply_effects(
                effects,
                overlay,
                notifications,
                event_sounds,
                config.completion.sound,
                scheduler,
                state_store,
            )
            .await;
            Ok(("left co-op room; local schedule reset".into(), None))
        }
        Command::CoopStatus => Ok(("co-op status".into(), Some(coop.status_json()))),
        Command::Reload => {
            let previous_coop = config.coop.clone();
            let prepared: Result<_> = (|| {
                let updated = vimutti_config::load()?;
                let mut candidate = scheduler.clone();
                candidate.replace_config(updated.clone(), now);
                let effects = if updated.coop != previous_coop
                    && previous_coop.mode == CoopMode::Guest
                    && updated.coop.mode != CoopMode::Guest
                {
                    candidate.reset_after_coop_disconnect(now)
                } else {
                    Vec::new()
                };
                // Commit only once validation and persistence succeed.
                // A failed save must not change live rules or overlays.
                state_store.save(&candidate.snapshot())?;
                Ok((updated, candidate, effects))
            })();
            let (updated, candidate, effects) = match prepared {
                Ok(prepared) => prepared,
                Err(error) => {
                    let message = format!(
                        "Changes were not applied; previous settings \
                         remain active. {error}"
                    );
                    *config_reload_error = Some(message.clone());
                    anyhow::bail!(message);
                }
            };
            *scheduler = candidate;
            *config = updated;
            overlay.settings = OverlaySettings::from(&*config);
            *config_reload_error = None;
            if config.coop != previous_coop {
                coop.reconfigure(config.coop.clone());
                if config.coop.mode == CoopMode::Guest {
                    overlay.stop_any().await;
                } else {
                    apply_effects(
                        effects,
                        overlay,
                        notifications,
                        event_sounds,
                        config.completion.sound,
                        scheduler,
                        state_store,
                    )
                    .await;
                }
            }
            let message = if scheduler.has_pending_config() {
                "configuration reloaded; schedules, Enough, or daily \
                 lock changes queued for next local midnight; \
                 restart for logging changes"
            } else {
                "configuration reloaded; restart for logging changes"
            };
            Ok((message.into(), None))
        }
        command => {
            let previous = scheduler.snapshot();
            let effects =
                if origin == CommandOrigin::CoopGuest && matches!(command, Command::ResumeBreak) {
                    scheduler.handle_coop_resume_request(now)
                } else {
                    scheduler.handle_command(command, now)
                }
                .map_err(anyhow::Error::from)?;
            persist_if_changed(state_store, scheduler, &previous)?;
            apply_effects(
                effects,
                overlay,
                notifications,
                event_sounds,
                config.completion.sound,
                scheduler,
                state_store,
            )
            .await;
            Ok((
                command_message(command).into(),
                Some(status_data(scheduler, now, config_reload_error)?),
            ))
        }
    }
}

fn status_data(
    scheduler: &Scheduler,
    now: vimutti_core::ClockSample,
    reload_error: &Option<String>,
) -> Result<serde_json::Value> {
    let mut data = serde_json::to_value(scheduler.status(now))?;
    let configuration = vimutti_core::ConfigurationStatus {
        reload_error: reload_error.clone(),
        pending: scheduler.has_pending_config(),
    };
    data["configuration"] = serde_json::to_value(configuration)?;
    Ok(data)
}

fn tray_state(status: SchedulerStatus) -> TrayState {
    TrayState {
        paused: status.paused,
        active_kind: status
            .active_session
            .is_some()
            .then_some(status.break_kind)
            .flatten(),
        remaining_seconds: status
            .remaining_ms
            .map(|milliseconds| milliseconds.saturating_add(999) / 1_000),
        awaiting_resume: status.awaiting_resume,
        can_postpone: status.can_postpone,
    }
}

fn desktop_event(state: DesktopState) -> SchedulerEvent {
    SchedulerEvent::DesktopState {
        displays_off: state.displays_off.unwrap_or(false),
        locked: state.locked.unwrap_or(false),
    }
}

struct HyprlandShortcutGuard {
    client: Option<HyprlandClient>,
    submap: &'static str,
    blocking: bool,
    previous_submap: Option<String>,
    last_check: Option<Instant>,
}

impl HyprlandShortcutGuard {
    fn new(submap: &'static str) -> Self {
        Self {
            client: HyprlandClient::from_env().ok(),
            submap,
            blocking: false,
            previous_submap: None,
            last_check: None,
        }
    }

    async fn initialize(&mut self, config: &vimutti_core::AppConfig) {
        if !submap_fallback_available(config) {
            return;
        }
        let Some(client) = &self.client else {
            tracing::warn!("Hyprland submap fallback unavailable: IPC is not configured");
            return;
        };
        match client.reset_submap_if_active(self.submap).await {
            Ok(true) => tracing::warn!("reset stale vimutti Hyprland submap"),
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "failed to inspect stale Hyprland submap"),
        }
        if let Err(error) = client.ensure_submap(self.submap).await {
            tracing::warn!(%error, "failed to register vimutti Hyprland submap");
        }
    }

    async fn reconcile(
        &mut self,
        config: &vimutti_core::AppConfig,
        inhibit_shortcuts: bool,
        status: &SchedulerStatus,
    ) {
        let should_block = submap_fallback_available(config)
            && inhibit_shortcuts
            && matches!(
                status.state.as_str(),
                "mini-break" | "long-break" | "rest-break" | "enough"
            );
        if !should_block {
            if self.blocking {
                self.release().await;
            }
            return;
        }

        if self
            .last_check
            .is_some_and(|last_check| last_check.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.last_check = Some(Instant::now());

        let Some(client) = &self.client else {
            return;
        };
        if let Err(error) = client.ensure_submap(self.submap).await {
            tracing::warn!(%error, "failed to register vimutti Hyprland submap");
            return;
        }
        let current = match client.current_submap().await {
            Ok(current) => current,
            Err(error) => {
                tracing::warn!(%error, "failed to query active Hyprland submap");
                return;
            }
        };
        if current == self.submap {
            self.blocking = true;
            return;
        }
        if !self.blocking {
            self.previous_submap = Some(current);
        }
        match client.set_submap(self.submap).await {
            Ok(()) => {
                self.blocking = true;
                tracing::info!("entered vimutti Hyprland submap");
            }
            Err(error) => tracing::warn!(%error, "failed to enter vimutti Hyprland submap"),
        }
    }

    async fn release(&mut self) {
        let Some(client) = &self.client else {
            self.blocking = false;
            self.previous_submap = None;
            return;
        };
        let current = client.current_submap().await.ok();
        if current.as_deref() == Some(self.submap) {
            let target = self
                .previous_submap
                .take()
                .unwrap_or_else(|| "default".into());
            let result = if target == "default" || target == "reset" {
                client.set_submap("reset").await
            } else if client.submap_exists(&target).await.unwrap_or(false) {
                client.set_submap(&target).await
            } else {
                client.set_submap("reset").await
            };
            match result {
                Ok(()) => tracing::info!("left vimutti Hyprland submap"),
                Err(error) => tracing::warn!(%error, "failed to leave vimutti Hyprland submap"),
            }
        }
        self.blocking = false;
        self.previous_submap = None;
        self.last_check = None;
    }
}

fn submap_fallback_available(config: &vimutti_core::AppConfig) -> bool {
    config.hyprland.enabled && config.hyprland.submap_fallback
}

fn persist_if_changed(
    state_store: &StateStore,
    scheduler: &Scheduler,
    previous: &vimutti_scheduler::Snapshot,
) -> Result<()> {
    if &scheduler.snapshot() != previous {
        state_store.save(&scheduler.snapshot())?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn apply_effects(
    effects: Vec<Effect>,
    overlay: &mut OverlaySupervisor,
    notifications: &NotificationClient,
    event_sounds: Option<&EventSoundClient>,
    completion_sound: CompletionSound,
    scheduler: &mut Scheduler,
    state_store: &StateStore,
) {
    let mut pending: VecDeque<_> = effects.into();
    while let Some(effect) = pending.pop_front() {
        match effect {
            Effect::StartEnoughOverlay(spec) => {
                if let Err(error) = overlay.start(OverlayRequest::Enough(spec)).await {
                    tracing::error!(error = %format_args!("{error:#}"), "Enough overlay failed");
                    pending.push_back(Effect::Notify {
                        summary: "Enough overlay unavailable".into(),
                        body: "Retrying; check the user journal.".into(),
                    });
                }
            }
            Effect::RequestPoweroff { session_id } => {
                let result = tokio::time::timeout(
                    Duration::from_secs(10),
                    vimutti_platform_linux::request_poweroff(),
                )
                .await;
                let error = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(_) => Some("Shutdown request timed out".into()),
                };
                if let Some(reason) = error {
                    tracing::error!(%reason, "Enough shutdown failed");
                    let body = reason.clone();
                    if let Ok(now) = LinuxClock.sample() {
                        pending.extend(scheduler.handle_event(
                            SchedulerEvent::PoweroffFailed { session_id, reason },
                            now,
                        ));
                        if let Err(error) = state_store.save(&scheduler.snapshot()) {
                            tracing::error!(%error,
                                "failed to save shutdown failure");
                        }
                    }
                    // Persist and replace the popup before contacting
                    // the optional desktop notification service.
                    pending.push_back(Effect::Notify {
                        summary: "Enough could not shut down the computer".into(),
                        body,
                    });
                }
            }
            Effect::Notify { summary, body } => {
                let notifications = notifications.clone();
                tokio::spawn(async move {
                    if let Err(error) = notifications.notify(&summary, &body).await {
                        tracing::warn!(%error, "desktop notification failed");
                    }
                });
            }
            Effect::PlayCompletionSound => {
                if let Some(event_sounds) = event_sounds
                    && let Err(error) = event_sounds.play_completion(completion_sound)
                {
                    tracing::warn!(%error, "completion sound failed");
                }
            }
            Effect::StartOverlay(spec) => {
                if let Err(error) = overlay.start(OverlayRequest::Break(spec)).await {
                    tracing::error!(error = %format_args!("{error:#}"), "overlay failed to start");
                    let _ = notifications
                        .notify(
                            "Break overlay unavailable",
                            "The break timer is still running. Check vimutti doctor and the user journal.",
                        )
                        .await;
                }
            }
            Effect::StopOverlay { session_id } => overlay.stop(session_id).await,
            Effect::OverlayDegraded { session_id, reason } => {
                tracing::warn!(%session_id, %reason, "overlay degraded");
            }
        }
    }
}

struct OverlaySupervisor {
    active: Option<(OverlayRequest, Child)>,
    retry: Option<(Instant, OverlayRequest)>,
    settings: OverlaySettings,
    command: fn(&OverlayLaunch) -> Result<TokioCommand>,
}

impl Default for OverlaySupervisor {
    fn default() -> Self {
        Self::new(&vimutti_config::defaults())
    }
}

impl OverlaySupervisor {
    fn new(config: &vimutti_core::AppConfig) -> Self {
        Self {
            active: None,
            retry: None,
            settings: OverlaySettings::from(config),
            command: overlay_command,
        }
    }

    async fn start(&mut self, request: OverlayRequest) -> Result<()> {
        self.stop_any().await;
        let result = self.launch(&request).await;
        self.record_launch(request, result.is_ok(), Instant::now());
        result
    }

    async fn launch(&mut self, request: &OverlayRequest) -> Result<()> {
        let launch = OverlayLaunch {
            request: request.clone(),
            settings: self.settings.clone(),
        };
        let child = (self.command)(&launch)?
            .spawn()
            .context("spawn overlay child")?;
        self.active = Some((request.clone(), child));
        Ok(())
    }

    fn record_launch(&mut self, request: OverlayRequest, succeeded: bool, now: Instant) {
        self.retry = if !succeeded && matches!(request, OverlayRequest::Enough(_)) {
            Some((now + Duration::from_secs(5), request))
        } else {
            None
        };
    }

    fn take_due_retry(&mut self, now: Instant) -> Option<OverlayRequest> {
        if self.retry.as_ref().is_some_and(|(due, _)| *due <= now) {
            self.retry.take().map(|(_, request)| request)
        } else {
            None
        }
    }

    async fn retry_pending(&mut self) {
        if let Some(request) = self.take_due_retry(Instant::now()) {
            let result = self.launch(&request).await;
            if let Err(error) = &result {
                tracing::warn!(error = %format_args!("{error:#}"), "Enough overlay retry failed");
            }
            self.record_launch(request, result.is_ok(), Instant::now());
        }
    }

    async fn stop(&mut self, session_id: BreakSessionId) {
        if self
            .active
            .as_ref()
            .is_some_and(|(request, _)| overlay_session_id(request) == session_id)
            || self
                .retry
                .as_ref()
                .is_some_and(|(_, request)| overlay_session_id(request) == session_id)
        {
            self.stop_any().await;
        }
    }

    async fn stop_any(&mut self) {
        self.retry = None;
        if let Some((_, mut child)) = self.active.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }

    async fn poll_exit(&mut self) -> Result<Option<(BreakSessionId, String)>> {
        let Some((_, child)) = self.active.as_mut() else {
            return Ok(None);
        };
        let Some(status) = child.try_wait()? else {
            return Ok(None);
        };
        let (request, _) = self
            .active
            .take()
            .expect("the exited child is still active");
        let session_id = overlay_session_id(&request);
        let reason = format!("overlay exited with {status}");
        if matches!(request, OverlayRequest::Enough(_)) {
            tracing::warn!(%session_id, %reason,
                "Enough overlay exited; retrying in five seconds");
            self.record_launch(request, false, Instant::now());
            return Ok(None);
        }
        Ok(Some((session_id, reason)))
    }
}

fn overlay_command(launch: &OverlayLaunch) -> Result<TokioCommand> {
    let serialized = serde_json::to_string(launch)?;
    let wayland_display = overlay_wayland_display()?;
    let mut command = TokioCommand::new(SELF_EXECUTABLE);
    command
        .arg("overlay")
        .env("VIMUTTI_OVERLAY_SPEC", serialized)
        .env("WAYLAND_DISPLAY", &wayland_display)
        .env("XDG_SESSION_TYPE", "wayland")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    Ok(command)
}

fn overlay_session_id(request: &OverlayRequest) -> BreakSessionId {
    match request {
        OverlayRequest::Break(spec) => spec.session_id,
        OverlayRequest::Enough(spec) => spec.session_id,
    }
}

fn overlay_wayland_display() -> Result<OsString> {
    if let Some(display) = std::env::var_os("WAYLAND_DISPLAY").filter(|value| !value.is_empty()) {
        return Ok(display);
    }

    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .context("WAYLAND_DISPLAY is unset and XDG_RUNTIME_DIR is unavailable")?;
    discover_wayland_display(&runtime_dir)
}

fn discover_wayland_display(runtime_dir: &Path) -> Result<OsString> {
    let mut candidates = fs::read_dir(runtime_dir)
        .with_context(|| {
            format!(
                "inspect Wayland runtime directory {}",
                runtime_dir.display()
            )
        })?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("wayland-"))
                && entry.file_type().is_ok_and(|kind| kind.is_socket())
        })
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    candidates.sort();

    match candidates.as_slice() {
        [display_name] => {
            tracing::info!(display = %display_name.to_string_lossy(), "discovered Wayland display for overlay");
            Ok(display_name.clone())
        }
        [] => anyhow::bail!(
            "WAYLAND_DISPLAY is unset and no Wayland socket exists in {}",
            runtime_dir.display()
        ),
        displays => anyhow::bail!(
            "WAYLAND_DISPLAY is unset and multiple Wayland sockets exist in {}: {}",
            runtime_dir.display(),
            displays
                .iter()
                .map(|display| display.to_string_lossy())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn command_message(command: &Command) -> &'static str {
    match command {
        Command::AcknowledgeEnough { .. } => "power-off timer started",
        Command::ResumeBreak => "break completed",
        Command::Postpone => "break postponed",
        Command::Mini => "mini break started",
        Command::Long => "long break started",
        Command::Rest => "rest break started",
        Command::Status
        | Command::Reload
        | Command::Outputs
        | Command::Doctor
        | Command::CoopHost { .. }
        | Command::CoopJoin { .. }
        | Command::CoopLeave
        | Command::CoopStatus => "ok",
    }
}

pub fn socket_exists(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use std::os::unix::{fs::MetadataExt, net::UnixListener};

    use super::*;

    fn enough_request() -> OverlayRequest {
        OverlayRequest::Enough(vimutti_core::EnoughOverlaySpec {
            session_id: BreakSessionId::new(),
            poweroff_countdown: vimutti_core::DurationMs(180_000),
            deadline_boot_ms: None,
            error: None,
        })
    }

    const REPLACED_EXECUTABLE_TEST: &str = "tests::replaced_executable_child";
    const EXECUTABLE_IDENTITY_TEST: &str = "tests::report_executable_inode";
    const COPIED_EXECUTABLE_ENV: &str = "VIMUTTI_TEST_COPIED_EXECUTABLE";

    #[test]
    fn overlay_launcher_uses_running_build_after_executable_is_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let executable = directory
            .path()
            .canonicalize()
            .unwrap()
            .join("daemon-tests");
        fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let replacement = executable.with_extension("replacement");
        // Copy a runnable replacement with a different inode, as with a rebuild.
        fs::copy(&executable, &replacement).unwrap();

        let output = std::process::Command::new(&executable)
            .args(["--exact", REPLACED_EXECUTABLE_TEST])
            .env(COPIED_EXECUTABLE_ENV, &executable)
            .env("WAYLAND_DISPLAY", "unused-test-display")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        assert!(!replacement.exists(), "the copied test did not run");
    }

    #[tokio::test]
    async fn replaced_executable_child() {
        let Some(executable) = std::env::var_os(COPIED_EXECUTABLE_ENV).map(PathBuf::from) else {
            return;
        };
        assert_eq!(std::env::current_exe().unwrap(), executable);
        let original_inode = fs::metadata("/proc/self/exe").unwrap().ino();
        // Replacing the file from inside the copied test needs no timing or IPC.
        fs::rename(executable.with_extension("replacement"), &executable).unwrap();
        assert_ne!(fs::metadata(&executable).unwrap().ino(), original_inode);

        let mut command = overlay_command(&OverlayLaunch {
            request: enough_request(),
            settings: OverlaySettings::from(&vimutti_config::defaults()),
        })
        .unwrap();
        // Run the production command on the test executable; `overlay` is just a test filter.
        let output = command
            .args(["--exact", EXECUTABLE_IDENTITY_TEST, "--nocapture"])
            .stdout(Stdio::piped())
            .output()
            .await
            .unwrap_or_else(|error| panic!("failed to execute {command:?}: {error}"));
        assert!(output.status.success(), "identity test failed: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let expected = format!("executable inode: {original_inode}");
        assert!(
            stdout.lines().any(|line| line.ends_with(&expected)),
            "expected {expected}, got:\n{stdout}"
        );
    }

    #[test]
    fn report_executable_inode() {
        if std::env::var_os(COPIED_EXECUTABLE_ENV).is_some() {
            let inode = fs::metadata("/proc/self/exe").unwrap().ino();
            println!("executable inode: {inode}");
        }
    }

    fn test_command(_: &OverlayLaunch) -> Result<TokioCommand> {
        let mut command = TokioCommand::new(std::env::current_exe()?);
        // List tests only: no GTK, daemon, or shutdown execution.
        command
            .arg("--list")
            .stdout(Stdio::null())
            .kill_on_drop(true);
        Ok(command)
    }

    fn failed_command(_: &OverlayLaunch) -> Result<TokioCommand> {
        anyhow::bail!("simulated overlay launch failure")
    }

    async fn apply_overlay_effects(
        effects: Vec<Effect>,
        overlay: &mut OverlaySupervisor,
        scheduler: &mut Scheduler,
    ) {
        // Refuse shutdown, notices, or other external actions even if
        // a scheduler regression produces them unexpectedly.
        assert!(effects.iter().all(|effect| matches!(
            effect,
            Effect::StartEnoughOverlay(_) | Effect::StopOverlay { .. }
        )));
        let notifications = NotificationClient::default();
        let store = StateStore::new("unused-state.json");
        apply_effects(
            effects,
            overlay,
            &notifications,
            None,
            CompletionSound::WarmRise,
            scheduler,
            &store,
        )
        .await;
    }

    #[test]
    fn failed_launch_retries_at_bounded_rate_until_success() {
        let mut supervisor = OverlaySupervisor::default();
        let request = enough_request();
        let now = Instant::now();
        supervisor.record_launch(request.clone(), false, now);
        assert!(supervisor.take_due_retry(now).is_none());
        let later = now + Duration::from_secs(5);
        let retry = supervisor.take_due_retry(later).unwrap();
        assert_eq!(retry, request);
        supervisor.record_launch(retry, false, later);
        assert!(supervisor.take_due_retry(later).is_none());
        let later = later + Duration::from_secs(5);
        let retry = supervisor.take_due_retry(later).unwrap();
        supervisor.record_launch(retry, true, later);
        assert!(supervisor.retry.is_none());
    }

    #[tokio::test]
    async fn exited_enough_child_also_uses_retry_backoff() {
        let mut supervisor = OverlaySupervisor::default();
        let request = enough_request();
        // List this test binary's tests, without executing any tests,
        // daemon code, GTK UI, or shutdown integration.
        let mut child = TokioCommand::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        supervisor.record_launch(request.clone(), true, Instant::now());
        assert!(child.wait().await.unwrap().success());
        supervisor.active = Some((request.clone(), child));
        assert!(supervisor.poll_exit().await.unwrap().is_none());
        assert!(supervisor.active.is_none());
        let due = supervisor.retry.as_ref().unwrap().0;
        assert!(
            supervisor
                .take_due_retry(due - Duration::from_millis(1),)
                .is_none()
        );
        assert_eq!(supervisor.take_due_retry(due), Some(request));
    }

    #[tokio::test]
    async fn acknowledgment_replaces_retry_and_midnight_cancels_it() {
        use vimutti_core::{ClockSample, DurationMs};

        let mut config = vimutti_config::defaults();
        config.enough.enabled = true;
        config.enough.limit = DurationMs(1);
        config.enough.poweroff_countdown = DurationMs(200);
        let mut now = ClockSample {
            monotonic_ms: 0,
            boottime_ms: 0,
            wall_unix_ms: 1_700_000_000_000,
        };
        let mut scheduler = Scheduler::new(config, "boot".into(), now, "test".into());
        now.monotonic_ms += 1;
        now.boottime_ms += 1;
        now.wall_unix_ms += 1;
        let effects = scheduler.handle_event(SchedulerEvent::Tick, now);
        let [Effect::StartEnoughOverlay(prompt)] = effects.as_slice() else {
            panic!("expected the Enough prompt");
        };
        let session_id = prompt.session_id;
        let mut supervisor = OverlaySupervisor {
            command: failed_command,
            ..Default::default()
        };
        supervisor
            .start(OverlayRequest::Enough(prompt.clone()))
            .await
            .unwrap_err();
        assert!(supervisor.retry.is_some());

        // Run the scheduler's real acknowledgment effects. A harmless
        // child substitutes only for the external GTK executable.
        supervisor.command = test_command;
        let effects = scheduler
            .handle_command(&Command::AcknowledgeEnough { session_id }, now)
            .unwrap();
        let [Effect::StartEnoughOverlay(popup)] = effects.as_slice() else {
            panic!("expected only the countdown popup, never shutdown");
        };
        assert_eq!(popup.deadline_boot_ms, Some(201));
        let request = OverlayRequest::Enough(popup.clone());
        apply_overlay_effects(effects, &mut supervisor, &mut scheduler).await;
        assert_eq!(supervisor.active.as_ref().unwrap().0, request);
        assert!(supervisor.retry.is_none());

        // A failed replacement must stop the old child and retain the
        // popup, not revert to the same-ID acknowledgment prompt.
        supervisor.command = failed_command;
        supervisor.start(request.clone()).await.unwrap_err();
        assert!(supervisor.active.is_none());
        assert_eq!(supervisor.retry.as_ref().unwrap().1, request);
        apply_overlay_effects(
            vec![Effect::StopOverlay {
                session_id: BreakSessionId::new(),
            }],
            &mut supervisor,
            &mut scheduler,
        )
        .await;
        assert!(supervisor.retry.is_some());

        scheduler.handle_event(SchedulerEvent::SuspendStarted, now);
        now.boottime_ms += 86_400_000;
        now.wall_unix_ms += 86_400_000;
        let effects = scheduler.handle_event(SchedulerEvent::SuspendEnded, now);
        assert_eq!(effects, vec![Effect::StopOverlay { session_id }]);
        apply_overlay_effects(effects, &mut supervisor, &mut scheduler).await;
        assert!(supervisor.active.is_none());
        assert!(
            supervisor
                .take_due_retry(Instant::now() + Duration::from_secs(5),)
                .is_none()
        );
    }

    #[test]
    fn installed_data_directory_follows_the_executable_prefix() {
        assert_eq!(
            installed_data_directory(Path::new("/nix/store/hash-vimutti/bin/vimutti")),
            Some(PathBuf::from("/nix/store/hash-vimutti/share/vimutti"))
        );
    }

    #[test]
    fn discovers_the_only_live_wayland_socket() {
        let runtime_dir = std::env::temp_dir().join(format!(
            "vimutti-wayland-discovery-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir(&runtime_dir).unwrap();
        fs::write(runtime_dir.join("wayland-1.lock"), "ignored").unwrap();
        let listener = UnixListener::bind(runtime_dir.join("wayland-1")).unwrap();

        assert_eq!(
            discover_wayland_display(&runtime_dir).unwrap(),
            OsString::from("wayland-1")
        );

        drop(listener);
        fs::remove_dir_all(runtime_dir).unwrap();
    }
}
