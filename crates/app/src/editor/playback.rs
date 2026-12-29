use super::*;

impl Editor {
    pub(super) fn seek(&mut self, to: f64) {
        let to = to.clamp(0.0, self.length());
        self.target = Some(to);
        if let Some(p) = &self.player {
            p.seek(to, true);
        }
        let (a, b) = self.view;
        if self.drag.is_none() && (to < a || to > b) {
            let half = (b - a) / 2.0;
            self.look(to - half, to + half);
        }
    }

    pub(super) fn play(&mut self, on: bool) {
        self.playing = on;
        if let Some(p) = &self.player {
            p.pause(!on);
        }
    }

    pub(super) fn apply_loop(&self) {
        if let Some(p) = &self.player {
            p.repeat(self.clip.filter(|_| self.looping));
        }
    }

    pub(super) fn step(&mut self, forward: bool) {
        let here = self.picked.map_or(self.now(), |p| p.1);
        let mut all = self.all_moments().into_iter();
        let next = if forward { all.find(|m| m.from > here + 0.01) } else { all.rfind(|m| m.from < here - 0.01) };
        if let Some(m) = next {
            self.choose(&m);
        }
    }

    pub(super) fn frame_step(&mut self, forward: bool) {
        self.playing = false;
        self.target = None;
        if let Some(p) = &self.player {
            p.frame_step(forward);
        }
    }

    pub(super) fn mute(&mut self) {
        self.muted = !self.muted;
        if let Some(p) = &self.player {
            p.mute(self.muted);
        }
    }

    pub(super) fn toggle_loop(&mut self) {
        self.looping = !self.looping;
        self.apply_loop();
    }

    pub(super) fn video(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if let Some(p) = &self.player {
            let new = p.frame();
            if new != self.shown
                && let Some(old) = std::mem::replace(&mut self.shown, new)
            {
                let _ = window.drop_image(old);
            }
        }
        let (scale, me) = (window.scale_factor(), cx.entity().downgrade());
        div()
            .id("video")
            .relative()
            .flex_1()
            .min_h_0()
            .bg(rgb(0x000000))
            .overflow_hidden()
            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                if e.click_count() == 2 {
                    window.toggle_fullscreen();
                }
                this.play(!this.playing);
                cx.notify();
            }))
            .child(
                canvas(
                    move |b, _, cx| {
                        let _ = me.update(cx, |this, _| {
                            if let Some(p) = &this.player {
                                p.resize(
                                    (f32::from(b.size.width) * scale) as u32,
                                    (f32::from(b.size.height) * scale) as u32,
                                );
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(self.shown.clone().map(|f| img(f).absolute().size_full().object_fit(ObjectFit::Contain)))
    }

    pub(super) fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let now = self.now();
        let count = |kind| {
            let all = self.session().into_iter().flat_map(|s| &s.matches).flat_map(|m| &m.marks);
            all.filter(|k| k.kind == kind && k.at <= now + 0.05).count()
        };
        let act = |id: &'static str, name: &'static str, on: bool, f: fn(&mut Self)| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(38.))
                .rounded(px(4.))
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(HOVER)))
                .hover(|s| s.bg(rgb(RAISE)))
                .child(icon(name, 19., TEXT))
                .on_click(cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                    f(this);
                    cx.notify();
                }))
        };
        let gap = || div().w(px(12.)).flex_none();
        let volume = if self.muted { 0.0 } else { self.settings.volume } as f32;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(50.))
            .px(px(8.))
            .bg(rgb(PANEL))
            .child(act("prev", "prev", false, |t| t.step(false)))
            .child(act("play", if self.playing { "pause" } else { "play" }, false, |t| t.play(!t.playing)))
            .child(act("next", "next", false, |t| t.step(true)))
            .child(gap())
            .child(act("back5", "back5", false, |t| t.seek(t.now() - 5.0)))
            .child(act("back", "back", false, |t| t.frame_step(false)))
            .child(act("forward", "forward", false, |t| t.frame_step(true)))
            .child(act("forward5", "forward5", false, |t| t.seek(t.now() + 5.0)))
            .child(gap())
            .child(div().flex_none().text_size(px(19.)).child(format!("{}.{}", clock(now), (now * 10.0) as u64 % 10)))
            .child(div().flex_none().ml(px(6.)).text_color(rgb(DIM)).child(format!("/ {}", clock(self.length()))))
            .child(div().flex_1().min_w_0().truncate().ml(px(18.)).text_color(rgb(DIM)).child(format!(
                "{}, {} so far",
                plural(count(Kind::Kill), "kill"),
                plural(count(Kind::Death), "death")
            )))
            .child(
                div()
                    .id("speed")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(38.))
                    .w(px(56.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(RAISE)))
                    .text_size(px(17.))
                    .child(format!("{}x", SPEEDS[self.speed]))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.speed = (this.speed + 1) % SPEEDS.len();
                        if let Some(p) = &this.player {
                            p.speed(SPEEDS[this.speed]);
                        }
                        cx.notify();
                    })),
            )
            .child(act("loop", "loop", self.looping, Self::toggle_loop))
            .child(gap())
            .child(act("mute", if self.muted { "muted" } else { "sound" }, false, Self::mute))
            .child(
                div()
                    .id("volume")
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(px(86.))
                    .h(px(38.))
                    .mr(px(10.))
                    .cursor_pointer()
                    .child(measure(&self.volume))
                    .child(div().w_full().h(px(4.)).rounded(px(2.)).bg(rgb(0x46474e)))
                    .child(div().absolute().left_0().w(relative(volume)).h(px(4.)).rounded(px(2.)).bg(rgb(TEXT)))
                    .child(
                        div().absolute().left(relative(volume)).ml(px(-7.)).size(px(14.)).rounded(px(7.)).bg(rgb(TEXT)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, _, cx| this.grab(Drag::Volume, e.position.x, cx)),
                    ),
            )
            .child(act("settings", "gear", self.menu == Some(Menu::Settings), |t| t.toggle(Menu::Settings)))
            .child(act("full", "full", false, |_| {}).on_click(|_, window, _| window.toggle_fullscreen()))
    }
}
