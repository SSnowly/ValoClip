use crate::settings::{Corner, Settings};
use crate::ui::*;
use crate::{Live, windows};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, ObjectFit, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, canvas, div, img, point, prelude::*, px, rgb, size,
};
use std::path::PathBuf;
use std::time::Duration;
use valoclip_core::art;
use valoclip_core::live::{Card, Command, Problem, Video};
use valoclip_core::session::Match;

const WIDTH: f32 = 400.;
const EDGE: f32 = 24.;

#[derive(Default)]
pub struct Shown {
    window: Option<AnyWindowHandle>,
    number: u32,
}

impl gpui::Global for Shown {}

pub fn close(cx: &mut App) {
    let shown = cx.global_mut::<Shown>();
    shown.number += 1;
    if let Some(w) = shown.window.take() {
        let _ = w.update(cx, |_, window, _| window.remove_window());
    }
}

pub fn show(card: Card, cx: &mut App) {
    if !cx.global::<Settings>().cards {
        return;
    }
    cx.global_mut::<Shown>().number += 1;
    let number = cx.global::<Shown>().number;
    let url = match &card {
        Card::Recording { map, .. } | Card::Over { map } => map.picture.clone(),
        Card::Result { of, .. } => of.map.picture.clone(),
        _ => None,
    };
    let picture = cx.background_executor().spawn(async move { url.and_then(|u| art::picture(&u).ok()) });
    cx.spawn(async move |cx| {
        let picture = picture.await;
        cx.update(|cx| {
            if cx.global::<Shown>().number == number {
                open(card, picture, cx);
            }
        });
    })
    .detach();
}

pub fn example(cx: &mut App) {
    show(Card::Ready { auto: cx.global::<Settings>().auto }, cx);
    let number = cx.global::<Shown>().number;
    let timer = cx.background_executor().timer(Duration::from_secs(3));
    cx.spawn(async move |cx| {
        timer.await;
        cx.update(|cx| {
            if cx.global::<Shown>().number == number {
                close(cx);
            }
        });
    })
    .detach();
}

fn open(card: Card, picture: Option<PathBuf>, cx: &mut App) {
    let old = cx.global_mut::<Shown>().window.take();
    let set = cx.global::<Settings>().clone();
    let height = match card {
        Card::Ready { .. } | Card::Problem { .. } | Card::Recording { already: None, .. } => 76.,
        Card::Recording { .. } | Card::Over { .. } => 104.,
        Card::Result { .. } => 214.,
    };
    let screen = cx.primary_display().map(|d| d.bounds()).unwrap_or_default();
    let x = match set.corner {
        Corner::TopLeft | Corner::BottomLeft => screen.left() + px(EDGE),
        _ => screen.right() - px(EDGE + WIDTH),
    };
    let y = match set.corner {
        Corner::TopLeft | Corner::TopRight => screen.top() + px(EDGE),
        _ => screen.bottom() - px(EDGE + 56. + height),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(x, y), size(px(WIDTH), px(height))))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let clickable = matches!(card, Card::Problem { playing: false, .. });
    let task = cx.open_window(options, move |window, cx| {
        windows::float(window, clickable, set.hide_cards);
        cx.new(|_| View { card, picture })
    });
    let number = cx.global::<Shown>().number;
    cx.spawn(async move |cx| {
        let new = task.await;
        cx.update(|cx| {
            if let Some(w) = old {
                let _ = w.update(cx, |_, window, _| window.remove_window());
            }
            if let Ok(w) = new {
                if cx.global::<Shown>().number == number {
                    cx.global_mut::<Shown>().window = Some(w.into());
                } else {
                    let _ = w.update(cx, |_, window, _| window.remove_window());
                }
            }
        });
    })
    .detach();
}

struct View {
    card: Card,
    picture: Option<PathBuf>,
}

impl View {
    fn banner(&self, big: String, small: Option<String>, corner: gpui::Div) -> gpui::Div {
        let bottom = px(if matches!(self.card, Card::Result { .. }) { 0. } else { 6. });
        let shade = gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(alpha(PANEL, 0.96), 0.),
            gpui::linear_color_stop(alpha(PANEL, 0.12), 1.),
        );
        div()
            .relative()
            .flex_none()
            .h(px(if small.is_some() { 104. } else { 76. }))
            .w_full()
            .children(self.picture.clone().map(|p| {
                img(p).absolute().size_full().object_fit(ObjectFit::Cover).rounded_t(px(6.)).rounded_b(bottom)
            }))
            .child(div().absolute().size_full().rounded_t(px(6.)).rounded_b(bottom).bg(shade))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .px(px(18.))
                    .py(px(14.))
                    .flex()
                    .flex_col()
                    .when_else(small.is_some(), |d| d.justify_between(), |d| d.justify_center())
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(38.))
                                    .line_height(px(40.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(big),
                            )
                            .child(corner),
                    )
                    .children(small.map(|s| div().text_color(rgb(0xd0d0d5)).child(s))),
            )
    }
}

fn recording() -> gpui::Div {
    div()
        .relative()
        .h(px(29.))
        .pl(px(11.))
        .pr(px(20.))
        .flex()
        .items_center()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(arrow())
        .child(div().child("Recording"))
}

fn best(of: &Match) -> Option<String> {
    let r = of.rounds.iter().max_by_key(|r| r.kills).filter(|r| r.kills >= 3)?;
    Some(if r.kills == 5 { "Ace".into() } else { format!("{}K", r.kills) })
}

fn arrow() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |b, _, window, _| {
            let (tip, middle) = (px(9.), b.top() + b.size.height / 2.);
            let mut p = gpui::PathBuilder::fill();
            p.move_to(b.origin);
            p.line_to(point(b.right() - tip, b.top()));
            p.line_to(point(b.right(), middle));
            p.line_to(point(b.right() - tip, b.bottom()));
            p.line_to(point(b.left(), b.bottom()));
            p.close();
            if let Ok(p) = p.build() {
                window.paint_path(p, rgb(DEATH));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn result(of: &Match) -> gpui::Div {
    let number = |n: u32, what: &'static str| {
        div()
            .flex()
            .items_baseline()
            .gap(px(6.))
            .child(
                div().text_size(px(40.)).line_height(px(40.)).font_weight(gpui::FontWeight::BOLD).child(n.to_string()),
            )
            .child(div().text_color(rgb(DIM)).child(what))
    };
    let (k, d, a) = of.kda;
    div()
        .flex()
        .flex_col()
        .px(px(18.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(20.))
                .h(px(66.))
                .pt(px(14.))
                .child(number(k, "kills"))
                .child(number(d, "deaths"))
                .child(number(a, "assists"))
                .child(div().flex_1())
                .child(div().text_color(rgb(DIM)).child("KDA"))
                .child(
                    div()
                        .relative()
                        .top(px(-2.))
                        .ml(px(-13.))
                        .text_size(px(21.))
                        .line_height(px(21.))
                        .child(format!("{:.1}", (k + a) as f32 / d.max(1) as f32)),
                ),
        )
        .child(div().h(px(26.)).child(strip_of(of)))
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let card = div()
            .size_full()
            .overflow_hidden()
            .rounded(px(6.))
            .bg(rgb(PANEL))
            .text_color(rgb(TEXT))
            .text_size(px(15.))
            .font_family(FONT);
        let words = |title: &'static str, text: &'static str| {
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .child(div().text_color(rgb(DIM)).child(text))
        };
        let row = || div().size_full().flex().items_center().gap(px(14.)).px(px(18.));
        match &self.card {
            Card::Ready { .. } => card.child(
                row()
                    .child(img(crate::logo()).size(px(38.)))
                    .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Ready to record")),
            ),
            Card::Problem { what, playing, fixing } => {
                let (text, fix) = match what {
                    _ if *fixing => ("Close OBS once. It opens again, connected.", None),
                    Problem::ObsMissing => ("OBS isn't installed", None),
                    Problem::ObsClosed => ("OBS isn't open", Some("Open OBS")),
                    Problem::ObsNotLinked => ("ValoClip isn't connected to OBS", Some("Connect")),
                    Problem::ObsSilent => ("OBS doesn't answer. Restart it.", None),
                    Problem::DidNotStart | Problem::NobodyRecords => ("OBS isn't recording this match", Some("Record")),
                };
                let title = if *playing { "Not recording" } else { "Not ready to record" };
                card.child(
                    row()
                        .border_l_4()
                        .border_color(rgb(DEATH))
                        .pl(px(14.))
                        .pr(px(10.))
                        .gap(px(6.))
                        .child(words(title, text))
                        .children(fix.filter(|_| !playing).map(|f| {
                            button("fix")
                                .bg(rgb(TEXT))
                                .text_color(rgb(PANEL))
                                .hover(|s| s.bg(rgb(0xffffff)))
                                .child(f)
                                .on_click(|_, _, cx| cx.global::<Live>().tell(Command::Fix))
                        }))
                        .when(!playing, |d| {
                            d.child(
                                button("close")
                                    .px(px(8.))
                                    .bg(rgb(PANEL))
                                    .child(icon("close", 14., DIM))
                                    .on_click(|_, _, cx| cx.global::<Live>().tell(Command::Dismiss)),
                            )
                        }),
                )
            }
            Card::Recording { map, already } => {
                let text = already.map(|t| format!("{} into your recording", clock(t)));
                card.child(self.banner(map.name.to_uppercase(), text, recording()))
            }
            Card::Over { map } => card.child(self.banner("MATCH OVER".into(), Some(map.name.clone()), div())),
            Card::Result { of, video } => {
                let end = match of.score {
                    (a, b) if a == b => "DRAW",
                    _ if of.won => "VICTORY",
                    _ => "DEFEAT",
                };
                let text = format!("{}, {} to {}", of.map.name, of.score.0, of.score.1);
                let state = match video {
                    Video::None => Some("Not recorded"),
                    Video::Saving => Some("Saving"),
                    Video::Saved | Video::StillRunning => None,
                };
                let corner = match (state, best(of)) {
                    (Some(s), _) => div().child(s),
                    (None, Some(b)) => div().text_size(px(26.)).text_color(rgb(KILL)).child(b),
                    _ => div(),
                };
                card.child(self.banner(end.into(), Some(text), corner)).child(result(of))
            }
        }
    }
}
