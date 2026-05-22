mod app;
mod aws;
mod error;
mod events;
mod macos;
mod worker;

use anyhow::Result;
use app::App;
use events::{UiCommand, WorkerEvent};
use tokio::sync::mpsc;

fn main() -> Result<()> {
    let (worker_cmd_tx, worker_cmd_rx) = mpsc::channel::<UiCommand>(64);
    let (worker_evt_tx, worker_evt_rx) = mpsc::channel::<WorkerEvent>(64);

    let app = App::new(worker_cmd_tx);

    let app_for_worker = app.clone();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    runtime.spawn(async move {
        if let Err(err) = worker::run(app_for_worker, worker_cmd_rx, worker_evt_tx).await {
            eprintln!("worker exited: {err:#}");
        }
    });

    macos::run_menu_bar(app, worker_evt_rx)?;

    Ok(())
}
