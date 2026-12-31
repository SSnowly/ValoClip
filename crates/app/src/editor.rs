mod home;
mod options;
mod playback;
mod saving;
mod side;
mod timeline;

use crate::player::Player;
use crate::settings::{Corner, Settings};
use crate::ui::*;
use crate::{Live, bundled, export, strip};
use futures::StreamExt;
use gpui::{
    Bounds, Canvas, ClickEvent, Context, CursorStyle, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, RenderImage, ScrollEvent, Window, canvas, div, fill, img, point,
    prelude::*, px, relative, rgb, size,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use valoclip_core::art::{self, Item};
use valoclip_core::clips::{self, Clip};
use valoclip_core::live::{Command, Problem};
use valoclip_core::session::{self, Kind, Mark, Match, Session};

const SHORTEST: f64 = 0.5;
const SPEEDS: [f64; 5] = [0.25, 0.5, 1.0, 1.5, 2.0];

#[derive(Clone)]
struct Moment {
    game: usize,
    round: u32,
    kind: Kind,
    from: f64,
    to: f64,
    who: Vec<Item>,
}

impl Moment {
    fn title(&self) -> String {
        match self.who.len() {
            1 => self.who[0].name.clone(),
            5 => "Ace".into(),
            n => format!("{n}K"),
        }
    }
}

fn moments(game: usize, m: &Match) -> Vec<Moment> {
    let mut out: Vec<Moment> = vec![];
    for k in &m.marks {
        let same = out.iter_mut().find(|o| k.kind == Kind::Kill && o.kind == Kind::Kill && o.round == k.round);
        if let Some(o) = same {
            o.to = k.at;
            o.who.push(k.other.clone());
        } else {
            out.push(Moment { game, round: k.round, kind: k.kind, from: k.at, to: k.at, who: vec![k.other.clone()] });
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Playhead,
    Start,
    End,
    Whole,
    Volume,
}

#[derive(Clone, Copy, PartialEq)]
enum Show {
    Everything,
    Kills,
    Deaths,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Matches,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Matches,
    Clips,
    Match,
}

#[derive(Clone, Copy)]
enum At {
    Moment(f64),
    Clip(f64, f64),
}

enum Loading {
    Busy,
    Done,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Piece {
    Frame(i32, i64),
    Sound(i64),
}

enum Got {
    Waiting,
    Frame(Option<Arc<RenderImage>>),
    Sound(Rc<Vec<f32>>),
}

type Area = Rc<Cell<Bounds<Pixels>>>;

pub struct Editor {
    player: Option<Player>,
    shown: Option<Arc<RenderImage>>,
    page: Page,
    clips: Vec<Clip>,
    thumbs: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    sizes: HashMap<PathBuf, u64>,
    free: Option<u64>,
    copied: Option<PathBuf>,
    sessions: Vec<Session>,
    current: usize,
    game: usize,
    pictures: HashMap<String, PathBuf>,
    loading: Loading,
    settings: Settings,
    clip: Option<(f64, f64)>,
    picked: Option<(usize, f64)>,
    playing: bool,
    muted: bool,
    looping: bool,
    speed: usize,
    show: Show,
    menu: Option<Menu>,
    drag: Option<Drag>,
    mouse: Pixels,
    was_playing: bool,
    target: Option<f64>,
    loaded: bool,
    view: (f64, f64),
    track: Area,
    bar: Area,
    volume: Area,
    pieces: HashMap<Piece, Got>,
    reading: usize,
    opened: u32,
    note: Option<String>,
    saved: Option<PathBuf>,
    exporting: Option<f32>,
    focus: FocusHandle,
}

impl Editor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let settings = cx.global::<Settings>().clone();
        let (player, note) = match Player::new(&bundled("libmpv-2.dll", "mpv/libmpv-2.dll")) {
            Ok((p, mut rx)) => {
                p.volume(settings.volume);
                cx.spawn(async move |this, cx| {
                    while rx.next().await.is_some() {
                        while rx.try_recv().is_ok() {}
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                (Some(p), None)
            }
            Err(e) => (None, Some(format!("Video can't play: {e}"))),
        };
        let mut this = Self {
            player,
            shown: None,
            page: Page::Matches,
            clips: vec![],
            thumbs: HashMap::new(),
            sizes: HashMap::new(),
            free: None,
            copied: None,
            sessions: vec![],
            current: 0,
            game: 0,
            pictures: HashMap::new(),
            loading: Loading::Busy,
            settings,
            clip: None,
            picked: None,
            playing: false,
            muted: false,
            looping: true,
            speed: 2,
            show: Show::Everything,
            menu: None,
            drag: None,
            mouse: px(0.),
            was_playing: false,
            target: None,
            loaded: false,
            view: (0.0, 1.0),
            track: Rc::default(),
            bar: Rc::default(),
            volume: Rc::default(),
            pieces: HashMap::new(),
            reading: 0,
            opened: 0,
            note,
            saved: None,
            exporting: None,
            focus,
        };
        this.load(cx);
        this
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = Loading::Busy;
        let work = cx.background_executor().spawn(async {
            let found = session::load();
            let clips = clips::all();
            let recordings = found.iter().flat_map(|f| &f.0).map(|s| &s.recording.file);
            let files = recordings.chain(clips.iter().map(|c| &c.file));
            let sizes: HashMap<PathBuf, u64> =
                files.filter_map(|f| Some((f.clone(), f.metadata().ok()?.len()))).collect();
            let free = found
                .iter()
                .flat_map(|f| &f.0)
                .next()
                .and_then(|s| crate::windows::free_space(s.recording.file.parent()?));
            (found, clips, sizes, free)
        });
        cx.spawn(async move |this, cx| {
            let (result, clips, sizes, free) = work.await;
            let wanted = this.update(cx, |this, cx| {
                cx.notify();
                (this.clips, this.sizes, this.free) = (clips, sizes, free);
                match result {
                    Ok((sessions, problem)) => {
                        let open = this.session().map(|s| s.recording.file.clone());
                        this.sessions = sessions.into_iter().filter(|s| !s.matches.is_empty()).collect();
                        let same = this.sessions.iter().position(|s| Some(&s.recording.file) == open.as_ref());
                        this.loading = problem.map_or(Loading::Done, Loading::Failed);
                        match same {
                            Some(n) => this.current = n,
                            None if this.page == Page::Match => this.go_home(),
                            None => {}
                        }
                    }
                    Err(e) => this.loading = Loading::Failed(e.to_string()),
                }
                let items = this.sessions.iter().flat_map(|s| &s.matches);
                let items = items.flat_map(|m| m.marks.iter().map(|k| &k.other).chain([&m.map]));
                let mut urls: Vec<String> = items.filter_map(|i| i.picture.clone()).collect();
                urls.sort();
                urls.dedup();
                urls
            });
            for url in wanted.unwrap_or_default() {
                let get = url.clone();
                let file = cx.background_executor().spawn(async move { art::picture(&get) }).await;
                let ok = this.update(cx, |this, cx| {
                    if let Ok(f) = file {
                        this.pictures.insert(url, f);
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn doing(&self) -> Option<(String, Option<String>)> {
        let m = self.session().filter(|_| self.page == Page::Match)?.matches.get(self.game)?;
        Some((format!("Cutting clips from {}", m.map.name), m.map.picture.clone()))
    }

    fn session(&self) -> Option<&Session> {
        self.sessions.get(self.current)
    }

    fn all_moments(&self) -> Vec<Moment> {
        self.session().into_iter().flat_map(|s| s.matches.iter().enumerate()).flat_map(|(n, m)| moments(n, m)).collect()
    }

    fn open(&mut self, n: usize, game: usize, at: Option<At>) {
        self.menu = None;
        self.page = Page::Match;
        self.play(false);
        let Some(s) = self.sessions.get(n) else { return };
        let (file, from) = (s.recording.file.clone(), s.matches[game].from);
        self.current = n;
        self.game = game;
        self.clip = None;
        self.picked = None;
        self.note = None;
        self.saved = None;
        self.pieces.clear();
        self.opened += 1;
        let first = self
            .all_moments()
            .into_iter()
            .find(|m| m.game == game && !matches!(at, Some(At::Moment(t)) if t != m.from));
        let start = first.as_ref().map_or(from, |m| m.from - self.settings.before).max(0.0);
        self.loaded = false;
        if let Some(p) = &self.player {
            p.repeat(None);
            p.open(&file, start);
        }
        self.target = Some(start);
        if let Some(At::Clip(a, b)) = at {
            self.set_clip(Some((a, b)));
            self.look(a - (b - a), b + (b - a));
            self.seek(a);
            return;
        }
        match first {
            Some(m) => self.choose(&m),
            None => self.look(from, from + 60.0),
        }
    }

    fn length(&self) -> f64 {
        let logged =
            self.session().and_then(|s| Some(s.recording.stop?.duration_since(s.recording.start).as_secs_f64()));
        self.player.as_ref().and_then(|p| p.duration()).or(logged).unwrap_or(1.0).max(1.0)
    }

    fn now(&self) -> f64 {
        self.target.or_else(|| self.player.as_ref()?.time()).unwrap_or(0.0)
    }

    fn set_clip(&mut self, clip: Option<(f64, f64)>) {
        self.clip = clip;
        self.saved = None;
        self.note = None;
        self.apply_loop();
    }

    fn choose(&mut self, m: &Moment) {
        let clip = ((m.from - self.settings.before).max(0.0), (m.to + self.settings.after).min(self.length()));
        self.game = m.game;
        self.picked = Some((m.game, m.from));
        self.set_clip(Some(clip));
        let room = (clip.1 - clip.0).max(15.0);
        self.look(clip.0 - room, clip.1 + room);
        self.seek(clip.0);
    }

    fn cut(&mut self, start: bool, at: f64) {
        let whole = self.length();
        let at = at.clamp(0.0, whole);
        let (a, b) = self.clip.unwrap_or(if start { (at, at + 10.0) } else { (at - 10.0, at) });
        let clip = if start {
            let b = if self.drag.is_none() && at >= b { at + 10.0 } else { b };
            (at.min(b - SHORTEST), b)
        } else {
            let a = if self.drag.is_none() && at <= a { at - 10.0 } else { a };
            (a, at.max(a + SHORTEST))
        };
        self.set_clip(Some((clip.0.max(0.0), clip.1.min(whole))));
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Match {
            if e.keystroke.key == "escape" && self.menu.take().is_some() {
                cx.notify();
            }
            return;
        }
        let now = self.now();
        match e.keystroke.key.as_str() {
            "space" => self.play(!self.playing),
            "left" => self.seek(now - 5.0),
            "right" => self.seek(now + 5.0),
            "," => self.frame_step(false),
            "." => self.frame_step(true),
            "up" => self.step(false),
            "down" => self.step(true),
            "i" => self.cut(true, now),
            "o" => self.cut(false, now),
            "e" => self.save(false, cx),
            "m" => self.mute(),
            "l" => self.toggle_loop(),
            "f" => window.toggle_fullscreen(),
            "escape" if self.menu.is_some() => self.menu = None,
            "escape" if window.is_fullscreen() => window.toggle_fullscreen(),
            "escape" => self.go_home(),
            _ => return,
        }
        cx.notify();
    }

    fn picture(&self, item: &Item) -> Option<PathBuf> {
        self.pictures.get(item.picture.as_ref()?).cloned()
    }

    fn toggle(&mut self, menu: Menu) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
    }
}

fn share(area: &Area, x: Pixels) -> f64 {
    let b = area.get();
    (f32::from(x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 1.) as f64
}

fn measure(area: &Area) -> Canvas<()> {
    let area = area.clone();
    canvas(move |b, _, _| area.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

fn popup(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div().id(id).absolute().occlude().p(px(6.)).rounded(px(6.)).bg(rgb(RAISE)).shadow_lg()
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

struct Hint(&'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(9.))
            .py(px(5.))
            .rounded(px(4.))
            .bg(rgb(HOVER))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .font_family(FONT)
            .child(self.0)
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.loaded && self.player.as_ref().is_some_and(|p| p.duration().is_some()) {
            self.loaded = true;
            if let (Some(p), Some(to)) = (&self.player, self.target) {
                p.seek(to, true);
            }
        }
        if let (Some(to), Some(t)) = (self.target, self.player.as_ref().and_then(|p| p.time()))
            && self.drag.is_none()
            && (t - to).abs() < 0.3
        {
            self.target = None;
        }
        if self.drag.is_none() && self.page == Page::Match {
            let (now, (a, b)) = (self.now(), self.view);
            if self.playing && self.target.is_none() && (now > b || now < a) {
                self.look(now - (b - a) * 0.05, now + (b - a) * 0.95);
            }
            let here = self.session().and_then(|s| s.matches.iter().position(|m| now >= m.from && now <= m.to));
            self.game = here.unwrap_or(self.game);
        }
        let root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.drag.is_some() {
                    if e.pressed_button == Some(MouseButton::Left) {
                        this.mouse = e.position.x;
                        this.dragged();
                    } else {
                        this.drop_drag(cx);
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.drag.is_some() {
                        this.drop_drag(cx);
                        cx.notify();
                    }
                }),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACK))
            .text_color(rgb(TEXT))
            .text_size(px(15.))
            .font_family(FONT);
        if self.page != Page::Match || self.sessions.is_empty() {
            return root.child(self.home(cx));
        }
        let full = window.is_fullscreen();
        let screen = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(!full, |d| d.rounded(px(4.)).overflow_hidden())
            .child(self.video(window, cx))
            .child(self.controls(cx));
        if full {
            return root.child(screen);
        }
        root.p(px(12.))
            .gap(px(12.))
            .child(div().flex_1().min_h_0().flex().gap(px(12.)).child(screen).child(self.side(cx)))
            .child(self.timeline(cx))
            .when(self.menu == Some(Menu::Matches), |d| d.child(self.matches(cx)))
            .when(self.menu == Some(Menu::Settings), |d| d.child(self.options(cx).bottom(px(196.)).right(px(240.))))
    }
}
