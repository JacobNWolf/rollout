use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::events::{AccountSummary, AppStatus, DeploymentNotification, UiCommand, WorkerEvent};

#[derive(Debug, Default)]
struct AppState {
    status: AppStatus,
    paused: bool,
    profile_name: Option<String>,
    account: Option<AccountSummary>,
    last_notification: Option<DeploymentNotification>,
    last_error: Option<String>,
}

#[derive(Clone)]
pub struct App {
    inner: Arc<Mutex<AppState>>,
    worker_cmd_tx: mpsc::Sender<UiCommand>,
}

impl App {
    pub fn new(worker_cmd_tx: mpsc::Sender<UiCommand>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(AppState::default())),
            worker_cmd_tx,
        }
    }

    pub fn send_command(&self, cmd: UiCommand) {
        if let Err(err) = self.worker_cmd_tx.try_send(cmd.clone()) {
            eprintln!("failed to send UI command to worker: {err}");
            return;
        }

        if matches!(cmd, UiCommand::PauseMonitoring) {
            if let Ok(mut state) = self.inner.lock() {
                state.paused = true;
                state.status = AppStatus::Paused;
            }
        }

        if matches!(cmd, UiCommand::ResumeMonitoring) {
            if let Ok(mut state) = self.inner.lock() {
                state.paused = false;
                state.status = AppStatus::Monitoring;
            }
        }

        if let UiCommand::SelectProfile { profile_name } = cmd {
            if let Ok(mut state) = self.inner.lock() {
                state.profile_name = Some(profile_name);
            }
        }
    }

    pub fn handle_worker_event(&self, event: WorkerEvent) {
        match event {
            WorkerEvent::SignedIn(summary) => {
                if let Ok(mut state) = self.inner.lock() {
                    state.profile_name = Some(summary.profile_name.clone());
                    state.account = Some(summary);
                    state.status = AppStatus::Monitoring;
                    state.last_error = None;
                }
            }
            WorkerEvent::SignedOut => {
                if let Ok(mut state) = self.inner.lock() {
                    state.profile_name = None;
                    state.account = None;
                    state.status = AppStatus::Idle;
                    state.paused = false;
                }
            }
            WorkerEvent::InventoryUpdated(_) => {
                if let Ok(mut state) = self.inner.lock() {
                    if state.status != AppStatus::Paused {
                        state.status = AppStatus::Monitoring;
                    }
                }
            }
            WorkerEvent::DeploymentChanged(notification) => {
                println!("[rollout] {} — {}", notification.title, notification.body);
                if let Ok(mut state) = self.inner.lock() {
                    state.last_notification = Some(notification);
                }
            }
            WorkerEvent::MonitoringError(report) => {
                eprintln!("[rollout] {:?}: {}", report.source, report.message);
                if let Ok(mut state) = self.inner.lock() {
                    state.last_error = Some(report.message);
                    state.status = AppStatus::Error;
                }
            }
            WorkerEvent::StatusChanged(status) => {
                if let Ok(mut state) = self.inner.lock() {
                    state.status = status;
                }
            }
            WorkerEvent::RelayConnected { install_id } => {
                println!("[rollout] relay connected: {install_id}");
            }
            WorkerEvent::RelayDisconnected { reason } => {
                eprintln!("[rollout] relay disconnected: {reason}");
            }
        }
    }

    pub fn is_signed_in(&self) -> bool {
        self.inner
            .lock()
            .map(|state| state.account.is_some())
            .unwrap_or(false)
    }

    pub fn status_label(&self) -> String {
        let state = self.inner.lock().ok();
        let Some(state) = state else {
            return "Rollout".into();
        };

        let status = match state.status {
            AppStatus::Idle => "Idle",
            AppStatus::SigningIn => "Signing in…",
            AppStatus::Discovering => "Discovering…",
            AppStatus::Monitoring => "Monitoring",
            AppStatus::Paused => "Paused",
            AppStatus::Error => "Error",
        };

        let mut label = if let Some(account) = &state.account {
            format!(
                "Rollout — {status} — {} ({})",
                account.account_id, account.profile_name
            )
        } else {
            format!("Rollout — {status}")
        };

        if let Some(err) = &state.last_error {
            label.push_str(&format!(" — {err}"));
        }

        label
    }

    pub fn is_paused(&self) -> bool {
        self.inner.lock().map(|state| state.paused).unwrap_or(false)
    }
}
