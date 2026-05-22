#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("tray icon error: {0}")]
    Tray(#[from] tray_icon::Error),

    #[error("menu error: {0}")]
    Menu(#[from] muda::Error),

    #[error("notification error: {0}")]
    Notification(String),
}

pub type AppResult<T> = Result<T, AppError>;
