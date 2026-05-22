use anyhow::{Result, anyhow};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tokio::sync::mpsc;
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app::App;
use crate::error::AppError;
use crate::events::{UiCommand, WorkerEvent};

#[derive(Debug, Clone)]
enum UserEvent {
    Tray(tray_icon::TrayIconEvent),
    Menu(muda::MenuEvent),
    Worker(WorkerEvent),
}

struct MenuItems {
    status: MenuItem,
    auth: MenuItem,
    refresh: MenuItem,
    pause: MenuItem,
    resume: MenuItem,
}

impl MenuItems {
    fn build_menu(&self) -> Result<Menu, AppError> {
        let menu = Menu::new();
        let separator = PredefinedMenuItem::separator();
        let quit = MenuItem::with_id("quit", "Quit", true, None);

        menu.append_items(&[
            &self.auth,
            &self.refresh,
            &self.pause,
            &self.resume,
            &separator,
            &quit,
        ])?;

        Ok(menu)
    }

    fn sync(&self, app: &App) {
        self.status.set_text(app.status_label());

        if app.is_signed_in() {
            self.auth.set_text("Sign Out");
            self.auth.set_enabled(true);
            self.refresh.set_enabled(true);
            self.pause.set_enabled(!app.is_paused());
            self.resume.set_enabled(app.is_paused());
        } else {
            self.auth.set_text("Sign In");
            self.auth.set_enabled(true);
            self.refresh.set_enabled(false);
            self.pause.set_enabled(false);
            self.resume.set_enabled(false);
        }
    }
}

pub fn run(app: App, mut worker_evt_rx: mpsc::Receiver<WorkerEvent>) -> Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    TrayIconEvent::set_event_handler(Some({
        let proxy = proxy.clone();
        move |event| {
            let _ = proxy.send_event(UserEvent::Tray(event));
        }
    }));

    MenuEvent::set_event_handler(Some({
        let proxy = proxy.clone();
        move |event| {
            let _ = proxy.send_event(UserEvent::Menu(event));
        }
    }));

    let items = MenuItems {
        status: MenuItem::with_id("status", "Rollout — Idle", false, None),
        auth: MenuItem::with_id("auth", "Sign In", true, None),
        refresh: MenuItem::with_id("refresh", "Refresh Now", true, None),
        pause: MenuItem::with_id("pause", "Pause Monitoring", true, None),
        resume: MenuItem::with_id("resume", "Resume Monitoring", true, None),
    };

    let tray_menu = items.build_menu()?;
    tray_menu.insert_items(&[&items.status], 0)?;
    items.sync(&app);

    let icon = tray_icon::Icon::from_rgba(
        vec![
            0x3b, 0x82, 0xf6, 0xff, 0x3b, 0x82, 0xf6, 0xff, 0x3b, 0x82, 0xf6, 0xff, 0x3b, 0x82,
            0xf6, 0xff,
        ],
        2,
        2,
    )
    .map_err(|err| anyhow!("invalid tray icon: {err}"))?;

    let worker_proxy = proxy.clone();
    std::thread::spawn(move || {
        while let Some(event) = worker_evt_rx.blocking_recv() {
            let _ = worker_proxy.send_event(UserEvent::Worker(event));
        }
    });

    let mut tray_icon: Option<TrayIcon> = None;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        if let tao::event::Event::NewEvents(tao::event::StartCause::Init) = &event {
            if tray_icon.is_none() {
                match TrayIconBuilder::new()
                    .with_menu(Box::new(tray_menu.clone()))
                    .with_tooltip("Rollout")
                    .with_icon(icon.clone())
                    .build()
                {
                    Ok(icon) => tray_icon = Some(icon),
                    Err(err) => {
                        eprintln!("failed to create tray icon: {err}");
                        *control_flow = ControlFlow::Exit;
                    }
                }
                items.sync(&app);
            }
        }

        if let tao::event::Event::UserEvent(user_event) = event {
            match user_event {
                UserEvent::Worker(worker_event) => {
                    app.handle_worker_event(worker_event);
                    items.sync(&app);
                }
                UserEvent::Menu(menu_event) => {
                    if menu_event.id() == items.status.id() {
                        return;
                    }

                    let Some(cmd) = ui_command_from_menu(menu_event.id().as_ref(), &app) else {
                        return;
                    };

                    if matches!(cmd, UiCommand::Quit) {
                        app.send_command(UiCommand::Quit);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }

                    let sync_after = matches!(
                        cmd,
                        UiCommand::PauseMonitoring | UiCommand::ResumeMonitoring
                    );
                    app.send_command(cmd);

                    if sync_after {
                        items.sync(&app);
                    }
                }
                UserEvent::Tray(_) => {}
            }
        }
    });

    #[allow(unreachable_code)]
    Ok(())
}

fn ui_command_from_menu(id: &str, app: &App) -> Option<UiCommand> {
    match id {
        "auth" if app.is_signed_in() => Some(UiCommand::SignOut),
        "auth" => Some(UiCommand::SignIn),
        "refresh" if app.is_signed_in() => Some(UiCommand::RefreshNow),
        "pause" if app.is_signed_in() => Some(UiCommand::PauseMonitoring),
        "resume" if app.is_signed_in() => Some(UiCommand::ResumeMonitoring),
        "quit" => Some(UiCommand::Quit),
        _ => None,
    }
}
