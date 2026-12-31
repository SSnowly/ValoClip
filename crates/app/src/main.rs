#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cards;
mod editor;
mod export;
mod player;
mod presence;
mod settings;
mod strip;
mod ui;
mod windows;

use editor::Editor;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui::{App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, prelude::*, px, size};
use settings::Settings;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use valoclip_core::art::Item;
use valoclip_core::live::{self, Card, Command, Event, Setup, Status};
use valoclip_core::update;

pub struct Live {
    commands: Sender<Command>,
    pub status: Status,
    window: Option<WindowHandle<Editor>>,
    pub newer: Option<String>,
    map: Option<Item>,
}

impl gpui::Global for Live {}

impl Live {
    pub fn tell(&self, c: Command) {
        let _ = self.commands.send(c);
    }
}

enum Wake {
    Live(Event),
    Open,
    Quit,
}

pub fn bundled(name: &str, dev: &str) -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(name)));
    beside
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor").join(dev))
}

pub fn logo() -> Arc<gpui::Image> {
    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, include_bytes!("../../../brand/logo-256.png").to_vec()))
}

fn open(cx: &mut App) {
    if let Some(w) = cx.global::<Live>().window
        && w.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let bounds = Bounds::centered(None, size(px(1360.), px(840.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(980.), px(620.))),
        titlebar: Some(TitlebarOptions { title: Some("ValoClip V2".into()), ..Default::default() }),
        inactive_frame_interval: None,
        ..Default::default()
    };
    let task = cx.open_window(options, |window, cx| cx.new(|cx| Editor::new(window, cx)));
    cx.spawn(async move |cx| {
        if let Ok(w) = task.await {
            cx.update(|cx| cx.global_mut::<Live>().window = Some(w));
        }
    })
    .detach();
}

fn watch_for_updates(cx: &mut App) {
    let Some(root) = update::installed_root() else { return };
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(3 * 3600)).await;
            let root = root.clone();
            let newer = cx.background_executor().spawn(async move { update::newer(&root) }).await;
            cx.update(|cx| {
                cx.global_mut::<Live>().newer = newer;
                if let Some(w) = cx.global::<Live>().window {
                    let _ = w.update(cx, |_, _, cx| cx.notify());
                }
            });
        }
    })
    .detach();
}

fn main() {
    let (tx, mut rx) = unbounded();
    let (wake, stop) = (tx.clone(), tx.clone());
    if !windows::first(move || drop(wake.unbounded_send(Wake::Open)), move || drop(stop.unbounded_send(Wake::Quit))) {
        return;
    }
    let background = std::env::args().any(|a| a == "--background");
    let app = gpui_platform::application().with_assets(ui::Assets).with_quit_mode(QuitMode::Explicit);
    app.run(move |cx: &mut App| {
        let settings = Settings::load();
        cx.set_global(settings.clone());
        if settings.autostart && update::installed_root().is_some() {
            windows::autostart(true);
        }
        cx.set_global(cards::Shown::default());
        let mut setup = Setup::new(settings.auto);
        if let (Ok(log), Ok(obs)) = (std::env::var("VALOCLIP_TEST_LOG"), std::env::var("VALOCLIP_TEST_OBS")) {
            setup = Setup { auto: settings.auto, log: log.into(), obs_settings: obs.into(), pretend_running: true };
        }
        let events = tx.clone();
        let commands = live::watch(setup, move |e| drop(events.unbounded_send(Wake::Live(e))));
        cx.set_global(Live { commands, status: Status::default(), window: None, newer: None, map: None });
        presence::follow(cx);
        watch_for_updates(cx);

        let menu = Menu::new();
        let (show, quit) = (MenuItem::new("Open ValoClip", true, None), MenuItem::new("Quit", true, None));
        let _ = menu.append_items(&[&show, &quit]);
        let clicks = tx.clone();
        let quit_id = quit.id().clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let _ = clicks.unbounded_send(if e.id == quit_id { Wake::Quit } else { Wake::Open });
        })));
        let clicks = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let _ = clicks.unbounded_send(Wake::Open);
            }
        }));
        let tray =
            TrayIconBuilder::new().with_tooltip("ValoClip V2").with_menu(Box::new(menu)).with_menu_on_left_click(false);
        let tray = match tray_icon::Icon::from_resource(1, Some((32, 32))) {
            Ok(i) => tray.with_icon(i),
            Err(_) => tray,
        }
        .build();

        cx.spawn(async move |cx| {
            let _tray = tray;
            while let Some(w) = rx.next().await {
                cx.update(|cx| match w {
                    Wake::Open => open(cx),
                    Wake::Quit => cx.quit(),
                    Wake::Live(Event::Card(Some(c))) => {
                        match &c {
                            Card::Recording { map, .. } => cx.global_mut::<Live>().map = Some(map.clone()),
                            Card::Ready { .. } | Card::Over { .. } | Card::Result { .. } => {
                                cx.global_mut::<Live>().map = None
                            }
                            Card::Problem { .. } => {}
                        }
                        cards::show(c, cx)
                    }
                    Wake::Live(Event::Card(None)) => cards::close(cx),
                    Wake::Live(Event::Status(s)) => {
                        cx.global_mut::<Live>().status = s;
                        if let Some(w) = cx.global::<Live>().window {
                            let _ = w.update(cx, |_, _, cx| cx.notify());
                        }
                    }
                    Wake::Live(Event::Changed) => {
                        if let Some(w) = cx.global::<Live>().window {
                            let _ = w.update(cx, |e, _, cx| e.load(cx));
                        }
                    }
                });
            }
        })
        .detach();
        if !background {
            open(cx);
        }
    });
}
