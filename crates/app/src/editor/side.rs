use super::*;

impl Editor {
    pub(super) fn face(&self, who: &Item, kill: bool, w: f32, h: f32) -> gpui::Div {
        div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .bg(rgb(if kill { GREEN } else { RED }))
            .children(self.picture(who).map(|p| img(p).absolute().top_0().left(px((w - h) / 2.)).size(px(h))))
    }

    pub(super) fn side(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = div().w(px(212.)).flex_none().flex().flex_col().gap(px(4.));
        let Some(m) = self.session().and_then(|s| s.matches.get(self.game)) else { return side };
        let tile = div()
            .id("match")
            .relative()
            .flex_none()
            .h(px(76.))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(rgb(PANEL))
            .cursor_pointer()
            .children(self.picture(&m.map).map(|p| img(p).absolute().size_full().object_fit(ObjectFit::Cover)))
            .child(div().absolute().size_full().bg(alpha(PANEL, 0.66)))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(22.))
                                    .line_height(px(24.))
                                    .child(format!("{} {} : {}", m.map.name, m.score.0, m.score.1)),
                            )
                            .child(icon("down", 13., TEXT)),
                    )
                    .child(
                        div()
                            .line_height(px(18.))
                            .child(format!("{} / {} / {} as {}", m.kda.0, m.kda.1, m.kda.2, m.agent.name)),
                    ),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle(Menu::Matches);
                cx.notify();
            }));
        let tab = |id: &'static str, what: Show| {
            div()
                .id(id)
                .py(px(6.))
                .cursor_pointer()
                .text_color(rgb(if self.show == what { TEXT } else { DIM }))
                .hover(|s| s.text_color(rgb(TEXT)))
                .child(id)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show = what;
                    cx.notify();
                }))
        };
        let tabs = div()
            .flex()
            .flex_none()
            .gap(px(16.))
            .child(tab("Everything", Show::Everything))
            .child(tab("Kills", Show::Kills))
            .child(tab("Deaths", Show::Deaths));

        let mut list = div().id("moments").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(4.));
        for (n, o) in moments(self.game, m).into_iter().enumerate() {
            let kill = o.kind == Kind::Kill;
            if (self.show == Show::Kills && !kill) || (self.show == Show::Deaths && kill) {
                continue;
            }
            let on = self.picked == Some((o.game, o.from));
            let w = 40f32.min(88. / o.who.len() as f32);
            let mut row = div()
                .id(("moment", n))
                .flex()
                .flex_none()
                .items_center()
                .h(px(40.))
                .rounded(px(4.))
                .overflow_hidden()
                .cursor_pointer();
            row = if on {
                row.bg(rgb(TEXT)).text_color(rgb(PANEL))
            } else {
                row.bg(rgb(PANEL)).hover(|s| s.bg(rgb(RAISE)))
            };
            for who in &o.who {
                row = row.child(self.face(who, kill, w, 40.));
            }
            let quiet = !on && !kill;
            list = list.child(
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .ml(px(11.))
                        .text_size(px(17.))
                        .when(quiet, |d| d.text_color(rgb(DIM)))
                        .child(o.title()),
                )
                .child(div().flex_none().mr(px(11.)).when(!on, |d| d.text_color(rgb(DIM))).child(clock(o.from)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choose(&o);
                    cx.notify();
                })),
            );
        }

        let label = match (self.exporting, self.clip) {
            (Some(p), _) => format!("Saving {:.0}%", p * 100.),
            (_, Some((a, b))) if b - a >= 59.5 => format!("Save {} clip", clock((b - a).round())),
            (_, Some((a, b))) => format!("Save {:.0} s clip", b - a),
            _ => "Start a clip here".into(),
        };
        let folder = self.settings.folder();
        let place = folder.file_name().map_or(folder.display().to_string(), |n| n.to_string_lossy().into_owned());
        let home = button("home")
            .justify_start()
            .gap(px(9.))
            .bg(rgb(PANEL))
            .child(icon("home", 16., DIM))
            .child("All matches")
            .on_click(cx.listener(|this, _, _, cx| {
                this.go_home();
                cx.notify();
            }));
        side.child(home)
            .child(tile)
            .child(tabs)
            .child(list)
            .children(self.note.clone().map(|n| div().flex_none().text_color(rgb(0xff7a82)).child(n)))
            .children(self.saved.clone().map(|f| {
                let copied = self.copied.as_ref() == Some(&f);
                let show = f.clone();
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.))
                    .child(button("copy").flex_1().px_0().child(if copied { "Copied" } else { "Copy clip" }).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.copy(&f);
                            cx.notify();
                        }),
                    ))
                    .child(
                        button("show")
                            .flex_1()
                            .px_0()
                            .child("Show file")
                            .on_click(move |_, _, _| crate::windows::show_in_folder(&show)),
                    )
            }))
            .child(
                div()
                    .id("folder")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .cursor_pointer()
                    .text_color(rgb(DIM))
                    .hover(|s| s.text_color(rgb(TEXT)))
                    .child(icon("folder", 15., DIM))
                    .child(div().flex_1().min_w_0().truncate().child(format!("Saves to {place}")))
                    .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(3.))
                    .h(px(50.))
                    .text_color(rgb(PANEL))
                    .child(
                        div()
                            .id("save")
                            .relative()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_l(px(4.))
                            .overflow_hidden()
                            .bg(rgb(KILL))
                            .text_size(px(18.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0xe9f26a)))
                            .children(self.exporting.map(|p| {
                                div().absolute().right_0().top_0().bottom_0().w(relative(1. - p)).bg(rgb(0x8f9548))
                            }))
                            .child(div().relative().child(label))
                            .on_click(cx.listener(|this, _, _, cx| this.save(false, cx))),
                    )
                    .child(
                        div()
                            .id("save-as")
                            .w(px(44.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_r(px(4.))
                            .bg(rgb(KILL))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0xe9f26a)))
                            .tooltip(|_, cx| cx.new(|_| Hint("Save as")).into())
                            .child(icon("save-as", 20., PANEL))
                            .on_click(cx.listener(|this, _, _, cx| this.save(true, cx))),
                    ),
            )
    }

    pub(super) fn matches(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut menu = popup("matches").top(px(130.)).right(px(12.)).w(px(320.)).max_h(px(480.)).overflow_y_scroll();
        for (n, s) in self.sessions.iter().enumerate() {
            for (g, m) in s.matches.iter().enumerate() {
                let start = s.recording.start + jiff::SignedDuration::from_secs(m.from as i64);
                let when = start.to_zoned(jiff::tz::TimeZone::system()).strftime("%A %-d %B, %H:%M").to_string();
                let here = n == self.current && g == self.game;
                menu = menu.child(
                    div()
                        .id(("match", n * 1000 + g))
                        .flex()
                        .justify_between()
                        .p(px(10.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .when(here, |d| d.bg(rgb(HOVER)))
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(
                            div()
                                .child(format!("{} {} : {}", m.map.name, m.score.0, m.score.1))
                                .child(div().text_color(rgb(DIM)).child(when)),
                        )
                        .child(div().flex_none().child(plural(m.kda.0 as usize, "kill")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open(n, g, None);
                            cx.notify();
                        })),
                );
            }
        }
        let status = match &self.loading {
            Loading::Busy => "Looking for new matches".to_string(),
            Loading::Failed(e) => format!("Check for new matches. Last try: {e}"),
            Loading::Done => "Check for new matches".into(),
        };
        menu.child(
            div()
                .id("refresh")
                .p(px(10.))
                .rounded(px(4.))
                .cursor_pointer()
                .text_color(rgb(DIM))
                .hover(|s| s.bg(rgb(HOVER)))
                .child(status)
                .on_click(cx.listener(|this, _, _, cx| {
                    if !matches!(this.loading, Loading::Busy) {
                        this.load(cx);
                        cx.notify();
                    }
                })),
        )
    }
}
