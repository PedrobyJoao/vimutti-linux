use super::*;
use hyprbreathe_core::OverlaySpec;
use hyprbreathe_core::{AppConfig, Request};
use hyprbreathe_core::{BreakKind, DurationMs, EnoughOverlaySpec};
use tokio::sync::oneshot;

#[test]
fn rejected_reload_keeps_settings_and_reports_until_success() {
    let directory = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "reload_tests::reload_child", "--nocapture"])
        .env("HYPRBREATHE_TEST_RELOAD", "1")
        .env("HYPRBREATHE_INSTANCE", "")
        .env("WAYLAND_DISPLAY", "unused-test-display")
        .env("XDG_CONFIG_HOME", directory.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

struct Daemon {
    config: AppConfig,
    scheduler: Scheduler,
    overlay: OverlaySupervisor,
    coop: CoopRuntime,
    store: StateStore,
    reload_error: Option<String>,
}

impl Daemon {
    async fn request(&mut self, command: Command) -> Response {
        let (respond_to, _) = oneshot::channel();
        let incoming = IncomingRequest {
            request: Request {
                version: IPC_VERSION,
                request_id: uuid::Uuid::new_v4(),
                command,
            },
            respond_to,
        };
        handle_request(
            &incoming,
            &LinuxClock,
            &self.store,
            &mut self.scheduler,
            &mut self.config,
            &mut self.reload_error,
            &mut self.overlay,
            &NotificationClient::default(),
            None,
            &mut self.coop,
            DesktopState::default(),
            false,
        )
        .await
    }

    async fn check_launches(&mut self, accepted: &AppConfig) {
        let requests = [
            OverlayRequest::Break(OverlaySpec {
                session_id: BreakSessionId::new(),
                kind: BreakKind::Mini,
                duration: DurationMs(15_000),
                strict_remaining: DurationMs(0),
                can_postpone: false,
                manual_resume: false,
                allow_postpone_during_lockout: false,
                inhibit_shortcuts: true,
                message: None,
                socket_path: "unused".into(),
            }),
            OverlayRequest::Enough(EnoughOverlaySpec {
                session_id: BreakSessionId::new(),
                poweroff_countdown: DurationMs(180_000),
                deadline_boot_ms: None,
                error: None,
            }),
        ];
        let path = hyprbreathe_config::config_path().with_file_name("launch.json");
        for request in requests {
            self.overlay.start(request.clone()).await.unwrap();
            let encoded = fs::read_to_string(&path).unwrap();
            let launch: OverlayLaunch = serde_json::from_str(&encoded).unwrap();
            assert_eq!(launch.request, request);
            assert_eq!(launch.settings, OverlaySettings::from(accepted));
            assert!(!encoded.contains("room_token"));
            self.overlay.stop_any().await;
        }
    }
}

fn capture_launch(launch: &OverlayLaunch) -> Result<TokioCommand> {
    // Inspect the real command's payload, but never spawn GTK.
    let command = overlay_command(launch)?;
    let encoded = command
        .as_std()
        .get_envs()
        .find_map(|(key, value)| {
            (key == "HYPRBREATHE_OVERLAY_SPEC")
                .then_some(value)
                .flatten()
        })
        .unwrap();
    let path = hyprbreathe_config::config_path().with_file_name("launch.json");
    fs::write(path, encoded.as_encoded_bytes())?;
    let mut harmless = TokioCommand::new(std::env::current_exe()?);
    harmless
        .arg("--list")
        .stdout(Stdio::null())
        .kill_on_drop(true);
    Ok(harmless)
}

#[tokio::test]
async fn reload_child() {
    if std::env::var_os("HYPRBREATHE_TEST_RELOAD").is_none() {
        return;
    }
    let path = hyprbreathe_config::config_path();
    let mut config = hyprbreathe_config::defaults();
    config.daily_config_lock.enabled = true;
    config.display.dim_color = "#112233".into();
    config.hyprland.enabled = false;
    hyprbreathe_config::save_to(&path, &config).unwrap();
    let now = LinuxClock.sample().unwrap();
    let scheduler = Scheduler::new(config.clone(), "boot".into(), now, "unused".into());
    let (sender, _receiver) = mpsc::channel(1);
    let mut daemon = Daemon {
        config: config.clone(),
        scheduler,
        overlay: OverlaySupervisor {
            command: capture_launch,
            ..OverlaySupervisor::new(&config)
        },
        coop: CoopRuntime::new(CoopConfig::default(), sender),
        store: StateStore::new(path.with_file_name("state.json")),
        reload_error: None,
    };
    fs::write(&path, "invalid TOML [").unwrap();
    let response = daemon.request(Command::Reload).await;
    assert!(!response.ok);
    assert!(response.message.contains("Changes were not applied"));
    assert!(response.message.contains("previous settings remain"));
    assert!(response.message.contains("failed to parse"));
    assert_eq!(daemon.config, config);
    daemon.check_launches(&config).await;
    assert_eq!(daemon.overlay.settings, OverlaySettings::from(&config),);
    let status = daemon.request(Command::Status).await;
    let data = status.data.unwrap();
    assert_eq!(data["configuration"]["reload_error"], response.message,);
    assert_eq!(data["configuration"]["pending"], false);

    let mut requested = config.clone();
    requested.schedule.mini.interval = hyprbreathe_core::DurationMs(1_500_000);
    requested.display.dim_color = "#223344".into();
    hyprbreathe_config::save_to(&path, &requested).unwrap();
    // Fail persistence deterministically: config.toml is a file,
    // so it cannot also be the state directory.
    daemon.store = StateStore::new(path.join("blocked.json"));
    let previous = daemon.scheduler.snapshot();
    let response = daemon.request(Command::Reload).await;
    assert!(!response.ok);
    assert!(response.message.contains("Changes were not applied"));
    assert_eq!(daemon.config, config);
    assert_eq!(daemon.scheduler.snapshot(), previous);
    daemon.check_launches(&config).await;
    assert_eq!(daemon.overlay.settings, OverlaySettings::from(&config),);
    let status = daemon.request(Command::Status).await;
    let data = status.data.unwrap();
    assert_eq!(data["configuration"]["reload_error"], response.message);

    daemon.store = StateStore::new(path.with_file_name("state.json"));
    let response = daemon.request(Command::Reload).await;
    assert!(response.ok, "{}", response.message);
    assert!(response.message.contains("queued for next local midnight"));
    assert_eq!(daemon.config, requested);
    assert_eq!(daemon.overlay.settings.display.dim_color, "#223344");
    daemon.check_launches(&requested).await;
    let status = daemon.request(Command::Status).await;
    let data = status.data.unwrap();
    assert!(data["configuration"]["reload_error"].is_null());
    assert_eq!(data["configuration"]["pending"], true);
}
