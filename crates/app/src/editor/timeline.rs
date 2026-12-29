use super::*;

const GRIP: f32 = 12.;
const TRACK: f32 = 102.;

impl Editor {
    pub(super) fn look(&mut self, a: f64, b: f64) {
        let whole = self.length();
        let span = (b - a).clamp(4f64.min(whole), whole);
        let a = a.clamp(0.0, whole - span);
        self.view = (a, a + span);
    }

    pub(super) fn x_of(&self, t: f64) -> f32 {
        let w = f32::from(self.track.get().size.width);
        ((t - self.view.0) / (self.view.1 - self.view.0)) as f32 * w
    }

    pub(super) fn time_at(&self, x: Pixels) -> f64 {
        self.view.0 + share(&self.track, x) * (self.view.1 - self.view.0)
    }

    pub(super) fn grab(&mut self, what: Drag, x: Pixels, cx: &mut Context<Self>) {
        self.drag = Some(what);
        self.mouse = x;
        self.menu = None;
        if what != Drag::Volume {
            self.was_playing = self.playing;
            self.play(false);
        }
        self.dragged();
        cx.notify();
        if matches!(what, Drag::Start | Drag::End) {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(33)).await;
                    let go_on = this.update(cx, |this, cx| {
                        if !matches!(this.drag, Some(Drag::Start | Drag::End)) {
                            return false;
                        }
                        let b = this.track.get();
                        let (left, right) = (f32::from(this.mouse - b.left()), f32::from(b.right() - this.mouse));
                        let (from, to) = this.view;
                        let grow = (to - from) * 0.02;
                        if left < 24. && from > 0.0 {
                            this.look((from - grow).max(0.0), to);
                        } else if right < 24. && to < this.length() {
                            this.look(from, (to + grow).min(this.length()));
                        } else {
                            return true;
                        }
                        this.dragged();
                        cx.notify();
                        true
                    });
                    if !go_on.unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    pub(super) fn dragged(&mut self) {
        let at = self.time_at(self.mouse);
        match self.drag {
            Some(Drag::Playhead) => self.seek(at),
            Some(Drag::Start) => {
                self.cut(true, at);
                self.seek(self.clip.map_or(at, |c| c.0));
            }
            Some(Drag::End) => {
                self.cut(false, at);
                self.seek(self.clip.map_or(at, |c| c.1));
            }
            Some(Drag::Whole) => {
                let at = share(&self.bar, self.mouse) * self.length();
                let half = (self.view.1 - self.view.0) / 2.0;
                self.look(at - half, at + half);
                self.seek(at);
            }
            Some(Drag::Volume) => {
                self.settings.volume = share(&self.volume, self.mouse);
                self.muted = false;
                if let Some(p) = &self.player {
                    p.mute(false);
                    p.volume(self.settings.volume);
                }
            }
            None => {}
        }
    }

    pub(super) fn drop_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag == Some(Drag::Volume) {
            self.settings.save(cx);
        }
        match self.drag.take() {
            Some(Drag::Volume) => {}
            Some(Drag::Start | Drag::End) => {
                if let Some((x, y)) = self.clip {
                    let (a, b) = self.view;
                    let room = (b - a) * 0.08;
                    self.look(if x < a + room { x - room } else { a }, if y > b - room { y + room } else { b });
                    self.seek(x);
                }
                self.play(self.was_playing);
            }
            Some(_) => self.play(self.was_playing),
            None => {}
        }
    }

    pub(super) fn read(&mut self, wanted: Vec<Piece>, cx: &mut Context<Self>) {
        for piece in wanted {
            if self.reading >= 3 {
                return;
            }
            if self.pieces.contains_key(&piece) {
                continue;
            }
            let Some(s) = self.session() else { return };
            let (video, opened) = (s.recording.file.clone(), self.opened);
            let ffmpeg = bundled("ffmpeg.exe", "ffmpeg/ffmpeg.exe");
            self.pieces.insert(piece, Got::Waiting);
            self.reading += 1;
            let job = cx.background_executor().spawn(async move {
                match piece {
                    Piece::Frame(zoom, n) => {
                        let every = 2f64.powi(zoom);
                        (strip::picture(&ffmpeg, &video, (n as f64 + 0.5) * every, every < 8.0, strip::SMALL), vec![])
                    }
                    Piece::Sound(n) => (None, strip::sound(&ffmpeg, &video, n as f64 * strip::TILE)),
                }
            });
            cx.spawn(async move |this, cx| {
                let (frame, sound) = job.await;
                let _ = this.update(cx, |this, cx| {
                    this.reading -= 1;
                    if this.opened == opened {
                        let got = if matches!(piece, Piece::Frame(..)) {
                            Got::Frame(frame)
                        } else {
                            Got::Sound(sound.into())
                        };
                        this.pieces.insert(piece, got);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn timeline(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (a, b) = self.view;
        let span = b - a;
        let width = f32::from(self.track.get().size.width).max(400.) as f64;
        let at = move |t: f64| relative(((t - a) / span) as f32);
        let wide = move |t: f64| relative((t / span) as f32);

        let mut wanted = vec![];
        let mut levels: Vec<(f64, Rc<Vec<f32>>)> = vec![];
        if span <= 300.0 {
            for n in (a / strip::TILE) as i64..=(b / strip::TILE) as i64 {
                match self.pieces.get(&Piece::Sound(n)) {
                    Some(Got::Sound(l)) if !l.is_empty() => levels.push((n as f64 * strip::TILE, l.clone())),
                    Some(_) => {}
                    None => wanted.push(Piece::Sound(n)),
                }
            }
        }
        let film = if levels.is_empty() { TRACK } else { 66. };

        let mut track = div().relative().w_full().h(px(TRACK)).rounded(px(4.)).bg(rgb(PANEL)).overflow_hidden();
        let zoom = (110.0 * span / width).log2().ceil() as i32;
        let every = 2f64.powi(zoom);
        let last = ((b / every) as i64).min(((self.length() - 0.1) / every - 0.5) as i64);
        for n in (a / every) as i64..=last {
            let piece = Piece::Frame(zoom, n);
            if !self.pieces.contains_key(&piece) {
                wanted.push(piece);
            }
            let middle = (n as f64 + 0.5) * every;
            let near = [0, -1, 1, -2, 2, -3, 3, -4].into_iter().find_map(|d| {
                match self.pieces.get(&Piece::Frame(zoom + d, (middle / 2f64.powi(zoom + d)) as i64)) {
                    Some(Got::Frame(Some(f))) => Some(f.clone()),
                    _ => None,
                }
            });
            if let Some(f) = near {
                let slot =
                    div().absolute().top_0().h(px(film)).left(at(n as f64 * every)).w(wide(every)).overflow_hidden();
                track = track.child(slot.child(img(f).size_full().object_fit(ObjectFit::Cover)));
            }
        }
        self.read(wanted, cx);

        if !levels.is_empty() {
            let clip = self.clip;
            let draw = move |area: Bounds<Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
                let (w, mid) = (f32::from(area.size.width), area.top() + area.size.height / 2.);
                for i in 0..(w / 3.) as usize {
                    let time = |i: usize| a + i as f64 * 3. / w as f64 * span;
                    let (from, to) = (time(i), time(i + 1));
                    let Some((start, l)) = levels.iter().find(|(s, _)| from >= *s && from < s + strip::TILE) else {
                        continue;
                    };
                    let first = ((from - start) * strip::RATE as f64) as usize;
                    let end = (((to - start) * strip::RATE as f64) as usize).max(first + 1).min(l.len());
                    let loud = l.get(first..end).unwrap_or_default().iter().fold(0f32, |m, v| m.max(*v));
                    let h = px((loud.powf(0.7) * f32::from(area.size.height)).max(2.));
                    let inside = clip.is_some_and(|(x, y)| from >= x && from <= y);
                    let bar = Bounds::new(point(area.left() + px(i as f32 * 3.), mid - h / 2.), size(px(2.), h));
                    window.paint_quad(fill(bar, rgb(if inside { TEXT } else { 0x7d7e87 })));
                }
            };
            track = track.child(canvas(|_, _, _| (), draw).absolute().left_0().w_full().bottom_0().h(px(TRACK - film)));
        }

        let mut grips = vec![];
        if let Some((x, y)) = self.clip {
            let shade = || div().absolute().top_0().bottom_0().bg(alpha(PANEL, 0.66));
            let grip = |left: f32| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .ml(px(left))
                    .w(px(GRIP))
                    .bg(rgb(KILL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .child(div().w(px(2.)).h(px(22.)).bg(rgb(PANEL)))
            };
            let edge = || div().absolute().left(at(x)).w(wide(y - x)).h(px(3.)).bg(rgb(KILL));
            if x > a {
                track = track.child(shade().left_0().w(wide(x - a)));
            }
            if y < b {
                track = track.child(shade().right_0().w(wide(b - y)));
            }
            track = track.child(edge().top_0()).child(edge().bottom_0());
            grips.push(grip(-GRIP).left(at(x)).rounded_l(px(4.)));
            grips.push(grip(0.).left(at(y)).rounded_r(px(4.)));
        }

        let marks: Vec<Mark> =
            self.session().into_iter().flat_map(|s| &s.matches).flat_map(|m| m.marks.clone()).collect();
        let mut free = [f32::MIN; 2];
        for k in marks.iter().filter(|k| k.at >= a - 1.0 && k.at <= b) {
            let (kill, x) = (k.kind == Kind::Kill, self.x_of(k.at));
            track = track.child(
                div().absolute().top_0().bottom_0().left(at(k.at)).ml(px(-1.)).w(px(2.)).bg(rgb(if kill {
                    KILL
                } else {
                    DEATH
                })),
            );
            if let Some(row) = free.iter().position(|f| x >= *f) {
                free[row] = x + 31.;
                track = track.child(
                    self.face(&k.other, kill, 29., 29.).absolute().top(px(4. + row as f32 * 30.)).left(at(k.at)),
                );
            }
        }

        track = track.children(grips);

        let now = self.now();
        let whole = self.length();
        let on_bar = move |t: f64| relative((t / whole) as f32);
        let mut bar = div().relative().size_full().rounded(px(3.)).overflow_hidden().bg(rgb(PANEL));
        for m in self.session().into_iter().flat_map(|s| &s.matches) {
            for (n, r) in m.rounds.iter().enumerate() {
                let end = m.rounds.get(n + 1).map_or(m.to, |r| r.start);
                bar = bar.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(on_bar(r.start))
                        .w(on_bar(end - r.start))
                        .pr(px(1.))
                        .child(div().size_full().bg(rgb(if r.won { 0x2b5c50 } else { 0x36373d }))),
                );
            }
        }
        for k in &marks {
            let kill = k.kind == Kind::Kill;
            bar = bar.child(
                div()
                    .absolute()
                    .bottom_0()
                    .top(px(if kill { 0. } else { 9. }))
                    .left(on_bar(k.at))
                    .w(px(3.))
                    .bg(rgb(if kill { KILL } else { DEATH })),
            );
        }

        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .id("timeline")
                    .relative()
                    .cursor_pointer()
                    .child(measure(&self.track))
                    .child(track)
                    .when(now >= a && now <= b, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-5.))
                                .bottom(px(-3.))
                                .left(at(now))
                                .ml(px(-1.))
                                .w(px(3.))
                                .bg(rgb(0xffffff)),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, _, cx| {
                            let x = f32::from(e.position.x - this.track.get().left());
                            let near =
                                |t: f64, from: f32, to: f32| (this.x_of(t) + from..this.x_of(t) + to).contains(&x);
                            let what = match this.clip {
                                Some((_, b)) if near(b, -3., GRIP + 4.) => Drag::End,
                                Some((a, _)) if near(a, -GRIP - 4., 3.) => Drag::Start,
                                _ => Drag::Playhead,
                            };
                            this.grab(what, e.position.x, cx);
                        }),
                    )
                    .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                        let d = e.delta.pixel_delta(px(40.));
                        let (a, b) = this.view;
                        if e.modifiers.shift {
                            let by = -f32::from(d.x + d.y) as f64 / 600.0 * (b - a);
                            this.look(a + by, b + by);
                        } else {
                            let (at, k) = (this.time_at(e.position.x), (-f32::from(d.y) as f64 / 250.0).exp());
                            this.look(at - (at - a) * k, at + (b - at) * k);
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("whole")
                    .relative()
                    .h(px(18.))
                    .cursor_pointer()
                    .child(measure(&self.bar))
                    .child(bar)
                    .child(
                        div()
                            .absolute()
                            .top(px(-3.))
                            .bottom(px(-3.))
                            .left(on_bar(a))
                            .w(on_bar(span))
                            .min_w(px(8.))
                            .rounded(px(4.))
                            .border_2()
                            .border_color(rgb(0xffffff)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, _, cx| this.grab(Drag::Whole, e.position.x, cx)),
                    ),
            )
    }
}
