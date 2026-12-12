use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde_json::Value;
use tokio::time::{Duration, Instant, sleep};
use tracing_subscriber::EnvFilter;
use vimutti_core::{BreakSessionId, Command, OverlayRequest, Response};

#[derive(Debug, Parser)]
#[command(name = "vimutti", version, about = "Wayland-native break reminder")]
struct Arguments {
    #[command(subcommand)]
    command: CliCommand,
}

#[derive(Debug, Subcommand)]
enum CliCommand {
    /// Run the long-lived scheduler daemon.
    Daemon,
    /// Show scheduler status.
    Status {
        #[arg(long, conflicts_with = "ui")]
        json: bool,
        /// Open the live graphical status window.
        #[arg(long)]
        ui: bool,
    },
    #[command(hide = true)]
    ResumeBreak,
    #[command(hide = true)]
    AcknowledgeEnough { session_id: String },
    /// Start a mini break immediately.
    Mini,
    /// Start a long break immediately.
    Long,
    /// Start a rest break immediately.
    Rest,
    /// Reload and validate the configuration.
    Reload,
    /// List outputs and stable identifiers.
    Outputs {
        #[arg(long)]
        json: bool,
    },
    /// Report protocols and desktop integrations.
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Host, join, or inspect a synchronized co-op room.
    Coop {
        #[command(subcommand)]
        command: CoopCommand,
    },
    /// Open the graphical configuration window.
    Settings,
    #[command(hide = true)]
    Overlay,
    /// Print the default TOML configuration.
    ExampleConfig,
}

#[derive(Debug, Subcommand)]
enum CoopCommand {
    /// Create a room and print a secret invite.
    Host {
        /// Public ws:// or wss:// relay endpoint.
        #[arg(long)]
        relay: String,
    },
    /// Join a room using the invite printed by its host.
    Join { invite: String },
    /// Disconnect and return to a fresh local schedule.
    Leave,
    /// Show relay connection and room state.
    Status {
        #[arg(long)]
        json: bool,
    },
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    init_logging(matches!(arguments.command, CliCommand::Overlay));
    match execute(arguments).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("vimutti: {error:#}");
            ExitCode::from(2)
        }
    }
}

async fn execute(arguments: Arguments) -> Result<()> {
    match arguments.command {
        CliCommand::Daemon => vimutti_daemon::run().await,
        CliCommand::Overlay => run_overlay(),
        CliCommand::ExampleConfig => {
            print!("{}", vimutti_config::example_toml());
            Ok(())
        }
        CliCommand::Status { ui: true, .. } => {
            let result = vimutti_settings::run_status();
            result.map_err(anyhow::Error::msg)
        }
        CliCommand::Status { json, .. } => {
            let command = Command::Status;
            send(command, json).await
        }
        CliCommand::ResumeBreak => send(Command::ResumeBreak, false).await,
        CliCommand::AcknowledgeEnough { session_id } => {
            let session_id = serde_json::from_value::<BreakSessionId>(Value::String(session_id))
                .context("invalid Enough session ID")?;
            send(Command::AcknowledgeEnough { session_id }, false).await
        }
        CliCommand::Mini => send(Command::Mini, false).await,
        CliCommand::Long => send(Command::Long, false).await,
        CliCommand::Rest => send(Command::Rest, false).await,
        CliCommand::Reload => send(Command::Reload, false).await,
        CliCommand::Outputs { json } => send(Command::Outputs, json).await,
        CliCommand::Doctor { json } => send(Command::Doctor, json).await,
        CliCommand::Coop { command } => match command {
            CoopCommand::Host { relay } => host_coop_room(relay).await,
            CoopCommand::Join { invite } => join_coop_room(invite).await,
            CoopCommand::Leave => send(Command::CoopLeave, false).await,
            CoopCommand::Status { json } => send(Command::CoopStatus, json).await,
        },
        CliCommand::Settings => vimutti_settings::run().map_err(anyhow::Error::msg),
    }
}

async fn send(command: Command, json: bool) -> Result<()> {
    let response = request(command).await?;
    print_response(response, json)
}

async fn request(command: Command) -> Result<Response> {
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        vimutti_ipc::request(vimutti_config::socket_path(), command),
    )
    .await
    .context("daemon response timed out")??;
    if !response.ok {
        bail!(response.message);
    }
    Ok(response)
}

fn print_response(response: Response, json: bool) -> Result<()> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&response.data.unwrap_or(serde_json::Value::Null))?
        );
    } else if let Some(data) = response.data {
        println!("{}", response.message);
        println!("{}", serde_json::to_string_pretty(&data)?);
    } else {
        println!("{}", response.message);
    }
    Ok(())
}

async fn host_coop_room(relay_url: String) -> Result<()> {
    let response = request(Command::CoopHost { relay_url }).await?;
    let invite = response
        .data
        .as_ref()
        .and_then(|data| data.get("invite"))
        .and_then(Value::as_str)
        .context("daemon did not return a co-op invite")?
        .to_owned();
    let status = wait_for_coop(CoopReadiness::Host).await?;
    println!("co-op room created");
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "invite": invite,
            "status": status,
        }))?
    );
    Ok(())
}

async fn join_coop_room(invite: String) -> Result<()> {
    request(Command::CoopJoin { invite }).await?;
    let status = wait_for_coop(CoopReadiness::Guest).await?;
    println!("joined co-op room");
    println!("{}", serde_json::to_string_pretty(&status)?);
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum CoopReadiness {
    Host,
    Guest,
}

async fn wait_for_coop(expected: CoopReadiness) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let failed_status = loop {
        sleep(Duration::from_millis(100)).await;
        let response = request(Command::CoopStatus).await?;
        let status = response.data.unwrap_or(Value::Null);
        if coop_is_ready(&status, expected) {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            break status;
        }
    };
    let detail = failed_status
        .get("last_error")
        .and_then(Value::as_str)
        .map(|error| format!(": {error}"))
        .unwrap_or_default();
    bail!(
        "co-op connection did not become ready within 5 seconds{detail}; the daemon will keep retrying"
    )
}

fn coop_is_ready(status: &Value, expected: CoopReadiness) -> bool {
    let connected = status
        .get("connected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let host_present = status
        .get("host_present")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let role_ready = match expected {
        CoopReadiness::Host => true,
        CoopReadiness::Guest => status
            .get("following_host")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    connected && host_present && role_ready
}

fn run_overlay() -> Result<()> {
    let encoded =
        std::env::var("VIMUTTI_OVERLAY_SPEC").context("VIMUTTI_OVERLAY_SPEC is unavailable")?;
    let launch: vimutti_core::OverlayLaunch =
        serde_json::from_str(&encoded).context("invalid overlay specification")?;
    match launch.request {
        OverlayRequest::Break(spec) => vimutti_wayland_overlay::run(spec, launch.settings),
        OverlayRequest::Enough(spec) => vimutti_wayland_overlay::run_enough(spec, launch.settings),
    }
    .map_err(anyhow::Error::msg)
}

fn init_logging(overlay: bool) {
    // Overlay startup must not depend on the current config file,
    // including logging setup before decoding the launch request.
    let logging = if overlay {
        None
    } else {
        vimutti_config::load().ok().map(|config| config.logging)
    };
    let level = logging
        .as_ref()
        .map(|logging| logging.level.as_str())
        .unwrap_or("info");
    let format = logging
        .as_ref()
        .map(|logging| logging.format.as_str())
        .unwrap_or("compact");
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("vimutti={level},warn")));
    if overlay {
        // The daemon starts overlays with stdout discarded and stderr
        // inherited, so overlay diagnostics must go to stderr.
        let builder = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .with_writer(std::io::stderr);
        if format == "json" {
            builder.json().init();
        } else {
            builder.compact().init();
        }
    } else {
        let builder = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false);
        if format == "json" {
            builder.json().init();
        } else {
            builder.compact().init();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_uses_accepted_settings_after_invalid_edit() {
        use std::{fs, process::Command as ProcessCommand};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("vimutti");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("config.toml"), "invalid TOML [").unwrap();
        let mut config = vimutti_config::defaults();
        config.coop.room_token = Some("must-not-reach-overlay".into());
        let session = "00000000-0000-0000-0000-000000000001";
        let requests = [
            serde_json::json!({
                "overlay": "break",
                "spec": {
                    "session_id": session,
                    "kind": "mini", "duration": "15s",
                    "postpone_remaining": "5s",
                    "can_postpone": false, "manual_resume": false,
                    "message": null, "socket_path": "unused",
                },
            }),
            serde_json::json!({
                "overlay": "enough",
                "spec": {
                    "session_id": session,
                    "poweroff_countdown": "3m",
                    "deadline_boot_ms": null, "error": null,
                },
            }),
        ];
        for mut request in requests {
            let settings = vimutti_core::OverlaySettings::from(&config);
            request["settings"] = serde_json::to_value(settings).unwrap();
            let encoded = request.to_string();
            assert!(!encoded.contains("must-not-reach-overlay"));
            let executable = std::env::current_exe().unwrap();
            let output = ProcessCommand::new(executable)
                .args(["--exact", "tests::overlay_config_child"])
                .arg("--nocapture")
                .env("VIMUTTI_TEST_OVERLAY", "1")
                .env("VIMUTTI_OVERLAY_SPEC", encoded)
                .env("VIMUTTI_INSTANCE", "")
                .env("XDG_CONFIG_HOME", directory.path())
                // Stop before GTK or any real break can run.
                .env("XDG_SESSION_TYPE", "x11")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            );
        }
    }

    #[test]
    fn overlay_config_child() {
        if std::env::var_os("VIMUTTI_TEST_OVERLAY").is_none() {
            return;
        }
        init_logging(true);
        let error = run_overlay().unwrap_err();
        assert!(
            error.to_string().contains("requires a Wayland session"),
            "{error:#}",
        );
    }

    #[test]
    fn status_ui_is_opt_in_and_conflicts_with_json() {
        let args = ["vimutti", "status"];
        let cli = Arguments::try_parse_from(args).unwrap();
        assert!(matches!(
            cli.command,
            CliCommand::Status {
                json: false,
                ui: false
            }
        ));
        let args = ["vimutti", "status", "--ui"];
        let cli = Arguments::try_parse_from(args).unwrap();
        assert!(matches!(
            cli.command,
            CliCommand::Status {
                json: false,
                ui: true
            }
        ));
        let args = ["vimutti", "status", "--ui", "--json"];
        assert!(Arguments::try_parse_from(args).is_err());
    }

    #[test]
    fn skip_is_not_a_cli_command() {
        let arguments = ["vimutti", "skip"];
        let error = Arguments::try_parse_from(arguments).unwrap_err();
        let expected = clap::error::ErrorKind::InvalidSubcommand;
        assert_eq!(error.kind(), expected);
    }

    #[test]
    fn postpone_is_not_a_cli_command() {
        let arguments = ["vimutti", "postpone"];
        let error = Arguments::try_parse_from(arguments).unwrap_err();
        let expected = clap::error::ErrorKind::InvalidSubcommand;
        assert_eq!(error.kind(), expected);
    }

    #[test]
    fn coop_join_waits_for_the_first_host_snapshot() {
        let connecting = serde_json::json!({
            "connected": true,
            "host_present": true,
            "following_host": false,
        });
        let following = serde_json::json!({
            "connected": true,
            "host_present": true,
            "following_host": true,
        });

        assert!(!coop_is_ready(&connecting, CoopReadiness::Guest));
        assert!(coop_is_ready(&following, CoopReadiness::Guest));
        assert!(coop_is_ready(&connecting, CoopReadiness::Host));
    }
}
