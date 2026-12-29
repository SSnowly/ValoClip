#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod system;

use anyhow::{Context as _, Result, bail};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{
    App, Bounds, Context, ObjectFit, Rgba, Window, WindowBounds, WindowControlArea, WindowOptions, div, img,
    prelude::*, px, relative, rgb, size,
};
use std::path::Path;
use std::sync::Arc;
use valoclip_core::update;

const PANEL: u32 = 0x1d1e21;
const RAISE: u32 = 0x33343a;
const TEXT: u32 = 0xf2f2f4;
const DIM: u32 = 0xa3a3ac;
const KILL: u32 = 0xdce650;

#[derive(Clone, PartialEq)]
enum Step {
    Working(&'static str),
    Loading(&'static str, f32),
    Failed(String),
    Remove,
    Removed,
    Done,
}

fn run(background: bool, restart: bool, tell: &dyn Fn(Step)) -> Result<()> {
    let root = update::root();
    let app = root.join(update::APP);
    let start = || -> Result<()> {
        let mut c = std::process::Command::new(&app);
        c.current_dir(&root).args(background.then_some("--background"));
        c.spawn().context("ValoClip didn't start")?;
        Ok(())
    };
    if restart {
        tell(Step::Working("Closing ValoClip"));
        if !system::close_app() {
            bail!("ValoClip is still open. Quit it from the tray and try again.");
        }
    } else if system::app_is_running() {
        return start();
    }
    tell(Step::Working("Checking for updates"));
    update::tidy(&root);
    let old = update::installed(&root);
    let result = (|| -> Result<()> {
        let new = update::latest().context("Can't reach GitHub. Check your internet and try again.")?;
        let need = update::needed(&root, &new);
        if !need.is_empty() {
            let what = if old.is_some() { "Updating" } else { "Installing" };
            tell(Step::Loading(what, 0.));
            let mut last = 0.;
            update::download(&root, &need, |p| {
                if p - last >= 0.004 {
                    last = p;
                    tell(Step::Loading(what, p));
                }
            })?;
            tell(Step::Working("Almost done"));
        }
        if old.as_ref() != Some(&new) {
            update::replace(&root, &need, &new)?;
            system::register(&root, &new.version, old.is_none())?;
        }
        Ok(())
    })();
    if let Err(e) = result
        && !(old.is_some() && app.exists())
    {
        return Err(e);
    }
    tell(Step::Working("Starting"));
    start()
}

fn uninstall(root: &Path) -> Result<()> {
    if system::app_is_running() && !system::close_app() {
        bail!("ValoClip is still open. Quit it from the tray and try again.");
    }
    update::remove(root)?;
    system::unregister(root);
    Ok(())
}

fn hand_over() -> Result<bool> {
    let me = std::env::current_exe()?;
    if me.parent() != Some(update::root().as_path()) {
        return Ok(false);
    }
    let copy = std::env::temp_dir().join("ValoClip-Remove.exe");
    std::fs::copy(&me, &copy)?;
    std::process::Command::new(copy).current_dir(std::env::temp_dir()).arg("--uninstall").spawn()?;
    Ok(true)
}

struct Small {
    step: Step,
    logo: Arc<gpui::Image>,
    removing: bool,
    restart: bool,
}

impl Small {
    fn begin(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = unbounded();
        let (removing, restart) = (self.removing, self.restart);
        std::thread::spawn(move || {
            let tell = |s: Step| drop(tx.unbounded_send(s));
            let result = if removing {
                uninstall(&update::root()).map(|_| Step::Removed)
            } else {
                run(false, restart, &tell).map(|_| Step::Done)
            };
            finish(&tx, result);
        });
        self.follow(rx, cx);
    }

    fn follow(&mut self, mut rx: UnboundedReceiver<Step>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(s) = rx.next().await {
                let _ = this.update(cx, |this, cx| {
                    if s == Step::Done {
                        cx.quit();
                    }
                    this.step = s;
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn finish(tx: &UnboundedSender<Step>, result: Result<Step>) {
    let _ = tx.unbounded_send(result.unwrap_or_else(|e| Step::Failed(e.to_string())));
}

fn button(id: &'static str, strong: bool) -> gpui::Stateful<gpui::Div> {
    let (back, over, text) = if strong { (KILL, 0xe9f26a, 0x121214) } else { (RAISE, 0x43444b, TEXT) };
    div()
        .id(id)
        .flex_1()
        .h(px(38.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(rgb(back))
        .text_color(rgb(text))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(over)))
        .child(id)
}

impl Render for Small {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let quit = |name, strong| button(name, strong).on_click(|_, _, cx| cx.quit());
        let go = |name, step: Step| {
            button(name, true).on_click(cx.listener(move |this, _, _, cx| {
                this.step = step.clone();
                this.begin(cx);
                cx.notify();
            }))
        };
        let bar = |p: f32| {
            let back = Rgba { a: 0.14, ..rgb(TEXT) };
            div()
                .w_full()
                .h(px(6.))
                .rounded(px(3.))
                .overflow_hidden()
                .bg(back)
                .child(div().h_full().w(relative(p)).bg(rgb(KILL)))
        };
        let row = || div().flex().gap(px(8.)).w_full();
        let (title, note, below) = match &self.step {
            Step::Working(t) => (t.to_string(), None, div().h(px(38.))),
            Step::Loading(t, p) => (
                t.to_string(),
                None,
                div()
                    .h(px(38.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .items_center()
                    .child(bar(*p))
                    .child(div().text_color(rgb(DIM)).child(format!("{:.0}%", p * 100.))),
            ),
            Step::Failed(e) => (
                "That didn't work".into(),
                Some(e.clone()),
                row().child(quit("Close", false)).child(go("Try again", Step::Working("Trying again"))),
            ),
            Step::Remove => (
                "Remove ValoClip?".into(),
                Some("Your recordings and clips stay.".into()),
                row().child(quit("Keep it", false)).child(go("Remove", Step::Working("Removing"))),
            ),
            Step::Removed => ("ValoClip is removed".into(), None, row().child(quit("Close", false))),
            Step::Done => ("Starting".into(), None, div().h(px(38.))),
        };
        div()
            .size_full()
            .relative()
            .bg(rgb(PANEL))
            .text_color(rgb(TEXT))
            .font_family("Bahnschrift")
            .text_size(px(15.))
            .child(div().absolute().top_0().left_0().right_0().h(px(240.)).window_control_area(WindowControlArea::Drag))
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .px(px(28.))
                    .pt(px(46.))
                    .pb(px(28.))
                    .child(img(self.logo.clone()).size(px(120.)).object_fit(ObjectFit::Contain))
                    .child(div().mt(px(26.)).text_size(px(21.)).child(title))
                    .children(note.map(|n| div().mt(px(6.)).text_center().text_color(rgb(DIM)).child(n)))
                    .child(div().flex_1())
                    .child(below),
            )
    }
}

fn main() {
    let has = |a: &str| std::env::args().any(|b| b == a);
    let (removing, restart) = (has("--uninstall"), has("--restart"));
    if removing && hand_over().unwrap_or(false) {
        return;
    }
    if has("--background") {
        let _ = run(true, false, &|_| {});
        return;
    }
    if !removing && !restart && system::app_is_running() && run(false, false, &|_| {}).is_ok() {
        return;
    }
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(320.), px(370.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            window.set_window_title("ValoClip");
            cx.new(|cx| {
                let png = include_bytes!("../../../brand/logo-256.png").to_vec();
                let logo = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png));
                let mut s = Small {
                    step: if removing { Step::Remove } else { Step::Working("Checking for updates") },
                    logo,
                    removing,
                    restart,
                };
                if !removing {
                    s.begin(cx);
                }
                s
            })
        })
        .detach();
    });
}
