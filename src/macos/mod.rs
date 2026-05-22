mod menu_bar;

use anyhow::Result;
use tokio::sync::mpsc;

use crate::app::App;
use crate::events::WorkerEvent;

pub fn run_menu_bar(app: App, worker_evt_rx: mpsc::Receiver<WorkerEvent>) -> Result<()> {
    menu_bar::run(app, worker_evt_rx)
}
