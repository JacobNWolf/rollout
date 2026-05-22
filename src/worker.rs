use std::sync::Arc;

use tokio::sync::{Mutex, mpsc};
use tokio::time::{self, Duration};

use crate::app::App;
use crate::aws::{AwsSession, load_session};
use crate::events::{
    AppStatus, DeploymentEvent, DeploymentStatus, ErrorSource, MonitoringErrorReport,
    ServiceInventory, UiCommand, WorkerEvent,
};

const POLL_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Default)]
struct WorkerState {
    session: Option<AwsSession>,
}

pub async fn run(
    app: App,
    mut cmd_rx: mpsc::Receiver<UiCommand>,
    evt_tx: mpsc::Sender<WorkerEvent>,
) -> anyhow::Result<()> {
    let state = Arc::new(Mutex::new(WorkerState::default()));
    let mut interval = time::interval(POLL_INTERVAL);
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else {
                    break;
                };

                if matches!(cmd, UiCommand::Quit) {
                    break;
                }

                handle_command(&app, &state, &evt_tx, cmd).await;
            }
            _ = interval.tick() => {
                // ECS polling will run here once aws-sdk-ecs is wired up.
                let _ = app.is_paused();
            }
        }
    }

    Ok(())
}

async fn handle_command(
    _app: &App,
    state: &Arc<Mutex<WorkerState>>,
    evt_tx: &mpsc::Sender<WorkerEvent>,
    cmd: UiCommand,
) {
    match cmd {
        UiCommand::SignIn => sign_in(state, evt_tx, "default").await,
        UiCommand::SignOut => sign_out(state, evt_tx).await,
        UiCommand::RefreshNow => poll_deployments(state, evt_tx).await,
        UiCommand::PauseMonitoring => {
            let _ = evt_tx
                .send(WorkerEvent::StatusChanged(AppStatus::Paused))
                .await;
        }
        UiCommand::ResumeMonitoring => {
            let _ = evt_tx
                .send(WorkerEvent::StatusChanged(AppStatus::Monitoring))
                .await;
        }
        UiCommand::SelectProfile { profile_name } => {
            sign_in(state, evt_tx, &profile_name).await;
        }
        UiCommand::ToggleWatch { service, enabled } => {
            println!("[rollout] watch {} = {enabled}", service.display_name());
        }
        UiCommand::Quit => {}
    }
}

async fn sign_out(state: &Arc<Mutex<WorkerState>>, evt_tx: &mpsc::Sender<WorkerEvent>) {
    {
        let mut worker = state.lock().await;
        worker.session = None;
    }

    let _ = evt_tx.send(WorkerEvent::SignedOut).await;
    let _ = evt_tx
        .send(WorkerEvent::StatusChanged(AppStatus::Idle))
        .await;

    println!("[rollout] signed out");
}

async fn sign_in(
    state: &Arc<Mutex<WorkerState>>,
    evt_tx: &mpsc::Sender<WorkerEvent>,
    profile_name: &str,
) {
    let _ = evt_tx
        .send(WorkerEvent::StatusChanged(AppStatus::SigningIn))
        .await;

    let session = match load_session(profile_name).await {
        Ok(session) => session,
        Err(err) => {
            emit_error(evt_tx, ErrorSource::Auth, err.to_string(), true).await;
            let _ = evt_tx
                .send(WorkerEvent::StatusChanged(AppStatus::Error))
                .await;
            return;
        }
    };

    let account = session.summary.clone();
    let _ = evt_tx.send(WorkerEvent::SignedIn(account.clone())).await;

    {
        let mut worker = state.lock().await;
        worker.session = Some(session);
    }

    let _ = evt_tx
        .send(WorkerEvent::StatusChanged(AppStatus::Discovering))
        .await;

    // ECS discovery comes next; inventory starts empty after a real sign-in.
    println!(
        "[rollout] signed in as {} ({}) in {}",
        account.role_name, account.account_id, account.region
    );

    let inventory = ServiceInventory {
        account,
        services: vec![],
    };

    let _ = evt_tx.send(WorkerEvent::InventoryUpdated(inventory)).await;
    let _ = evt_tx
        .send(WorkerEvent::StatusChanged(AppStatus::Monitoring))
        .await;
}

async fn poll_deployments(state: &Arc<Mutex<WorkerState>>, evt_tx: &mpsc::Sender<WorkerEvent>) {
    let session = state.lock().await.session.clone();
    let Some(session) = session else {
        emit_error(
            evt_tx,
            ErrorSource::Auth,
            "Sign in before refreshing deployments.".to_string(),
            false,
        )
        .await;
        return;
    };

    // Placeholder until aws-sdk-ecs polling is implemented.
    let account_id = session.summary.account_id.clone();
    let region = session.summary.region.clone();
    let demo = DeploymentEvent {
        service: crate::events::ServiceId {
            account_id: account_id.clone(),
            region: region.clone(),
            cluster_arn: format!("arn:aws:ecs:{region}:{account_id}:cluster/demo"),
            service_arn: format!("arn:aws:ecs:{region}:{account_id}:service/demo/api"),
        },
        deployment_id: format!(
            "demo-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        ),
        status: DeploymentStatus::Completed,
        reason: Some("ECS polling not implemented yet — identity verified via STS.".into()),
        observed_at: std::time::SystemTime::now(),
    };

    let _ = evt_tx
        .send(WorkerEvent::DeploymentChanged(demo.into()))
        .await;
}

async fn emit_error(
    evt_tx: &mpsc::Sender<WorkerEvent>,
    source: ErrorSource,
    message: impl Into<String>,
    retryable: bool,
) {
    let _ = evt_tx
        .send(WorkerEvent::MonitoringError(MonitoringErrorReport {
            message: message.into(),
            source,
            retryable,
        }))
        .await;
}
