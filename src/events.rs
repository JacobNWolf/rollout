use std::time::SystemTime;

#[derive(Debug, Clone)]
pub enum UiCommand {
    SignIn,
    SignOut,
    RefreshNow,
    PauseMonitoring,
    ResumeMonitoring,
    SelectProfile { profile_name: String },
    ToggleWatch { service: ServiceId, enabled: bool },
    Quit,
}

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    SignedIn(AccountSummary),
    SignedOut,

    InventoryUpdated(ServiceInventory),

    DeploymentChanged(DeploymentNotification),

    MonitoringError(MonitoringErrorReport),

    StatusChanged(AppStatus),

    RelayConnected { install_id: String },
    RelayDisconnected { reason: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AppStatus {
    #[default]
    Idle,
    SigningIn,
    Discovering,
    Monitoring,
    Paused,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSummary {
    pub account_id: String,
    pub account_alias: Option<String>,
    pub role_name: String,
    pub region: String,
    pub profile_name: String,
}

#[derive(Debug, Clone)]
pub struct ServiceInventory {
    pub account: AccountSummary,
    pub services: Vec<ServiceId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ServiceId {
    pub account_id: String,
    pub region: String,
    pub cluster_arn: String,
    pub service_arn: String,
}

impl ServiceId {
    pub fn display_name(&self) -> &str {
        self.service_arn
            .rsplit('/')
            .next()
            .unwrap_or(&self.service_arn)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeploymentStatus {
    InProgress,
    Completed,
    Failed,
    Stopped,
}

#[derive(Debug, Clone)]
pub struct DeploymentEvent {
    pub service: ServiceId,
    pub deployment_id: String,
    pub status: DeploymentStatus,
    pub reason: Option<String>,
    pub observed_at: SystemTime,
}

#[derive(Debug, Clone)]
pub struct DeploymentNotification {
    pub dedupe_key: String,
    pub title: String,
    pub body: String,
    pub service: ServiceId,
    pub status: DeploymentStatus,
}

impl From<DeploymentEvent> for DeploymentNotification {
    fn from(evt: DeploymentEvent) -> Self {
        let name = evt.service.display_name().to_owned();
        let (title, body) = match evt.status {
            DeploymentStatus::Completed => (
                format!("Deploy completed: {name}"),
                evt.reason
                    .unwrap_or_else(|| "Service deployment succeeded.".into()),
            ),
            DeploymentStatus::Failed => (
                format!("Deploy failed: {name}"),
                evt.reason
                    .unwrap_or_else(|| "Service deployment failed.".into()),
            ),
            DeploymentStatus::InProgress => (
                format!("Deploy started: {name}"),
                "Deployment in progress.".into(),
            ),
            DeploymentStatus::Stopped => (
                format!("Deploy stopped: {name}"),
                evt.reason.unwrap_or_default(),
            ),
        };

        Self {
            dedupe_key: format!(
                "{}/{}/{}/{}",
                evt.service.account_id,
                evt.service.region,
                evt.service.service_arn,
                evt.deployment_id,
            ),
            title,
            body,
            service: evt.service,
            status: evt.status,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MonitoringErrorReport {
    pub message: String,
    pub source: ErrorSource,
    pub retryable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorSource {
    Auth,
    Ecs,
    EventBridge,
    Relay,
    Notifications,
}
