use super::*;
use crate::windows;
use valoclip_core::clips::Clip;
use valoclip_core::update;

const THUMB: (u32, u32) = (400, 225);

impl Editor {
    pub(super) fn go_home(&mut self) {
        self.play(false);
        self.menu = None;
        self.page = Page::Matches;
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = |id: &'static str, page: Page, count: usize| {
            let on = self.page == page;
            div()
                .id(id)
                .h_full()
                .flex()
                .items_center()
                .gap(px(7.))
                .border_b_2()
                .border_color(if on { rgb(TEXT) } else { alpha(TEXT, 0.) })
                .text_size(px(17.))
                .text_color(rgb(if on { TEXT } else { DIM }))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(TEXT)))
                .child(id)
                .child(div().text_size(px(15.)).text_color(rgb(DIM)).child(count.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = page;
                    this.menu = None;
                    cx.notify();
                }))
        };
        let status = cx.global::<Live>().status;
        let text = match () {
            _ if status.recording.is_some_and(|r| r.paused) => "Recording is paused",
            _ if status.recording.is_some() => "Recording now",
            _ if status.linked => "OBS is connected",
            _ if status.fixing => "Close OBS once. It opens again, connected.",
            _ if status.problem == Some(Problem::ObsNotLinked) => "OBS isn't connected",
            _ if status.problem == Some(Problem::ObsMissing) => "OBS isn't installed",
            _ => "OBS isn't open",
        };
        let games = self.sessions.iter().map(|s| s.matches.len()).sum();
        let low = self.free.filter(|f| *f < 50 << 30);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(58.))
            .px(px(20.))
            .gap(px(26.))
            .bg(rgb(PANEL))
            .child(img(crate::logo()).size(px(32.)))
            .child(tab("Matches", Page::Matches, games))
            .child(tab("Clips", Page::Clips, self.clips.len()))
            .child(div().flex_1())
            .children(
                low.map(|f| div().text_color(rgb(0xff7a82)).child(format!("Only {} free for recordings", bytes(f)))),
            )
            .children(cx.global::<Live>().newer.clone().filter(|_| status.recording.is_none()).map(|v| {
                button("update")
                    .bg(rgb(KILL))
                    .text_color(rgb(PANEL))
                    .hover(|s| s.bg(rgb(0xe9f26a)))
                    .child(format!("Update to {v}"))
                    .on_click(|_, _, _| {
                        if let Some(root) = update::installed_root() {
                            let _ = std::process::Command::new(root.join(update::UPDATER)).arg("--restart").spawn();
                        }
                    })
            }))
            .child(div().when(status.recording.is_none(), |d| d.text_color(rgb(DIM))).child(text))
            .child(button("settings").child(icon("gear", 18., TEXT)).on_click(cx.listener(|this, _, _, cx| {
                this.toggle(Menu::Settings);
                cx.notify();
            })))
    }

    pub(super) fn home(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.want_thumbs(cx);
        let page = div().id("page").flex_1().min_h_0().overflow_y_scroll().p(px(20.)).flex().flex_col().gap(px(14.));
        let page = match self.page {
            Page::Clips => self.clip_page(page, cx),
            _ if self.sessions.is_empty() => self.nothing_yet(page, cx),
            _ => self.match_page(page, cx),
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(page)
            .when(self.menu == Some(Menu::Settings), |d| d.child(self.options(cx).top(px(66.)).right(px(20.))))
    }

    fn nothing_yet(&self, page: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let page = page.items_center().justify_center().text_color(rgb(DIM));
        if matches!(self.loading, Loading::Busy) {
            return page.child("Looking for matches in your OBS recordings");
        }
        page.child(div().text_size(px(24.)).text_color(rgb(TEXT)).child("Play a match and it shows up here")).child(
            button("again").child("Check for matches").on_click(cx.listener(|this, _, _, cx| {
                this.load(cx);
                cx.notify();
            })),
        )
    }

    fn match_page(&self, mut page: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut games: Vec<(usize, usize, jiff::Zoned)> = vec![];
        for (n, s) in self.sessions.iter().enumerate() {
            for (g, m) in s.matches.iter().enumerate() {
                games.push((n, g, played(s, m)));
            }
        }
        games.sort_by(|a, b| b.2.cmp(&a.2));
        let Some((n, g, at)) = games.first().cloned() else { return page };
        page = page.child(self.newest(n, g, &at, cx));

        let today = jiff::Zoned::now().date();
        let mut rest = &games[1..];
        while let Some(first) = rest.first() {
            let day = first.2.date();
            let many = rest.iter().take_while(|x| x.2.date() == day).count();
            let title = match today.since(day).map(|s| s.get_days()).unwrap_or(99) {
                0 => "Earlier today".to_string(),
                1 => "Yesterday".into(),
                d if d < 7 => first.2.strftime("%A").to_string(),
                _ => first.2.strftime("%-d %B %Y").to_string(),
            };
            let mut grid = div().flex_none().grid().grid_cols(3).gap(px(16.));
            for (n, g, at) in &rest[..many] {
                grid = grid.child(self.card(*n, *g, at, cx));
            }
            page = page.child(div().flex_none().mt(px(8.)).text_size(px(22.)).child(title)).child(grid);
            rest = &rest[many..];
        }
        let status = match &self.loading {
            Loading::Busy => "Looking for new matches".to_string(),
            Loading::Failed(e) => format!("Check for new matches. Last try: {e}"),
            Loading::Done => "Check for new matches".into(),
        };
        page.child(
            div()
                .id("more")
                .flex_none()
                .py(px(8.))
                .cursor_pointer()
                .text_color(rgb(DIM))
                .hover(|s| s.text_color(rgb(TEXT)))
                .child(status)
                .on_click(cx.listener(|this, _, _, cx| {
                    if !matches!(this.loading, Loading::Busy) {
                        this.load(cx);
                        cx.notify();
                    }
                })),
        )
    }

    fn art(&self, m: &Match, shade: f32) -> gpui::Div {
        let fade = gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(alpha(PANEL, 0.96), 0.),
            gpui::linear_color_stop(alpha(PANEL, shade), 1.),
        );
        div()
            .absolute()
            .size_full()
            .children(self.picture(&m.map).map(|p| img(p).absolute().size_full().object_fit(ObjectFit::Cover)))
            .child(div().absolute().size_full().bg(fade))
    }

    fn newest(&self, n: usize, g: usize, at: &jiff::Zoned, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = &self.sessions[n];
        let m = &s.matches[g];
        let mut best: Vec<Moment> = moments(g, m).into_iter().filter(|o| o.kind == Kind::Kill).collect();
        best.sort_by_key(|o| std::cmp::Reverse(o.who.len()));
        best.truncate(4);
        let mut list = div().flex().flex_col().justify_end().gap(px(6.)).w(px(300.));
        for (i, o) in best.into_iter().enumerate() {
            let w = 44f32.min(150. / o.who.len() as f32);
            let mut row = div()
                .id(("best", i))
                .flex()
                .items_center()
                .h(px(44.))
                .rounded(px(4.))
                .overflow_hidden()
                .cursor_pointer()
                .bg(alpha(PANEL, 0.88))
                .hover(|s| s.bg(rgb(HOVER)));
            for who in &o.who {
                row = row.child(self.face(who, true, w, 44.));
            }
            let start = o.from;
            list = list.child(
                row.child(div().flex_1().min_w_0().truncate().ml(px(12.)).text_size(px(18.)).child(o.title()))
                    .child(div().mr(px(12.)).text_color(rgb(DIM)).child(format!("Round {}", o.round)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open(n, g, Some(At::Moment(start)));
                        cx.notify();
                    })),
            );
        }
        div()
            .flex_none()
            .rounded(px(6.))
            .overflow_hidden()
            .bg(rgb(PANEL))
            .child(
                div()
                    .id("newest")
                    .relative()
                    .h(px(270.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open(n, g, None);
                        cx.notify();
                    }))
                    .child(self.art(m, 0.25))
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .p(px(24.))
                            .flex()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .child(
                                        div()
                                            .child(
                                                div()
                                                    .text_size(px(64.))
                                                    .line_height(px(62.))
                                                    .font_weight(gpui::FontWeight::BOLD)
                                                    .child(outcome(m)),
                                            )
                                            .child(div().mt(px(6.)).text_size(px(18.)).child(format!(
                                                "{}, {} to {}. {} as {}, {}",
                                                m.map.name,
                                                m.score.0,
                                                m.score.1,
                                                m.mode,
                                                m.agent.name,
                                                at.strftime("%H:%M")
                                            ))),
                                    )
                                    .child(
                                        div()
                                            .w(px(520.))
                                            .child(stats(m))
                                            .child(div().mt(px(12.)).h(px(30.)).child(strip_of(m))),
                                    ),
                            )
                            .child(list),
                    ),
            )
            .child(self.files(n, g, 6, cx))
    }

    fn card(&self, n: usize, g: usize, at: &jiff::Zoned, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let m = &self.sessions[n].matches[g];
        let best = m.rounds.iter().max_by_key(|r| r.kills).filter(|r| r.kills >= 3);
        let best = best.map(|r| {
            format!("{} in round {}", if r.kills == 5 { "Ace".into() } else { format!("{}K", r.kills) }, r.number)
        });
        div()
            .rounded(px(6.))
            .overflow_hidden()
            .bg(rgb(PANEL))
            .child(
                div()
                    .id(("card", n * 1000 + g))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0x1a1a1d)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open(n, g, None);
                        cx.notify();
                    }))
                    .child(
                        div().relative().h(px(108.)).child(self.art(m, 0.15)).child(
                            div()
                                .absolute()
                                .size_full()
                                .px(px(18.))
                                .py(px(15.))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(38.))
                                        .line_height(px(40.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(outcome(m)),
                                )
                                .child(format!("{}, {} to {}", m.map.name, m.score.0, m.score.1)),
                        ),
                    )
                    .child(
                        div()
                            .px(px(18.))
                            .py(px(14.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(stats(m))
                            .child(div().h(px(26.)).child(strip_of(m)))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .child(div().text_color(rgb(DIM)).child(format!(
                                        "{} at {}",
                                        m.mode,
                                        at.strftime("%H:%M")
                                    )))
                                    .children(best.map(|b| div().text_color(rgb(KILL)).child(b))),
                            ),
                    ),
            )
            .child(self.files(n, g, 3, cx))
    }

    fn files(&self, n: usize, g: usize, most: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = &self.sessions[n];
        let id = n * 1000 + g;
        let file = s.recording.file.clone();
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let size = self.sizes.get(&file).map(|b| bytes(*b)).unwrap_or_default();
        let mine: Vec<&Clip> = self.clips.iter().filter(|c| c.game == s.matches[g].id).collect();
        let mut row = div().flex().gap(px(8.)).items_center();
        for (i, c) in mine.iter().take(most).enumerate() {
            let (from, to) = (c.from, c.to);
            row = row.child(
                div()
                    .id(("clip-of", id * 100 + i))
                    .relative()
                    .w(px(112.))
                    .h(px(63.))
                    .flex_none()
                    .rounded(px(3.))
                    .overflow_hidden()
                    .bg(rgb(RAISE))
                    .cursor_pointer()
                    .children(self.thumb(c))
                    .child(div().absolute().left(px(6.)).bottom(px(3.)).text_size(px(13.)).child(c.title.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open(n, g, Some(At::Clip(from, to)));
                        cx.notify();
                    })),
            );
        }
        if mine.len() > most {
            row = row.child(div().text_color(rgb(DIM)).child(format!("+{}", mine.len() - most)));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(18.))
            .py(px(12.))
            .border_t_1()
            .border_color(rgb(RAISE))
            .when(!mine.is_empty(), |d| d.child(row))
            .child(
                div()
                    .id(("file", id))
                    .flex()
                    .gap(px(9.))
                    .items_center()
                    .cursor_pointer()
                    .text_color(rgb(DIM))
                    .hover(|s| s.text_color(rgb(TEXT)))
                    .child(icon("folder", 16., DIM))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().flex_none().child(size))
                    .on_click(move |_, _, _| windows::show_in_folder(&file)),
            )
    }

    fn clip_page(&self, page: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        if self.clips.is_empty() {
            return page
                .items_center()
                .justify_center()
                .text_color(rgb(DIM))
                .child(div().text_size(px(24.)).text_color(rgb(TEXT)).child("No clips yet"));
        }
        let mut grid = div().flex_none().grid().grid_cols(4).gap(px(16.));
        for (i, c) in self.clips.iter().enumerate() {
            let (play, show, copy) = (c.file.clone(), c.file.clone(), c.file.clone());
            let name = c.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let size = self.sizes.get(&c.file).map(|b| bytes(*b)).unwrap_or_default();
            let made = c.made.to_zoned(jiff::tz::TimeZone::system()).strftime("%-d %b, %H:%M").to_string();
            let copied = self.copied.as_ref() == Some(&c.file);
            grid = grid.child(
                div()
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(rgb(PANEL))
                    .child(
                        div()
                            .id(("play", i))
                            .relative()
                            .h(px(178.))
                            .bg(rgb(RAISE))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(self.thumb(c))
                            .child(
                                div()
                                    .absolute()
                                    .right(px(8.))
                                    .bottom(px(8.))
                                    .px(px(6.))
                                    .rounded(px(3.))
                                    .bg(alpha(PANEL, 0.8))
                                    .child(clock((c.to - c.from).round())),
                            )
                            .on_click(move |_, _, cx| cx.open_with_system(&play)),
                    )
                    .child(
                        div()
                            .p(px(12.))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(div().truncate().text_size(px(17.)).child(name))
                            .child(div().text_color(rgb(DIM)).child(format!("{made}, {size}")))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .mt(px(8.))
                                    .child(
                                        button(("copy", i))
                                            .flex_1()
                                            .child(if copied { "Copied" } else { "Copy" })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.copy(&copy);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        button(("show", i))
                                            .flex_1()
                                            .child("Show file")
                                            .on_click(move |_, _, _| windows::show_in_folder(&show)),
                                    ),
                            ),
                    ),
            );
        }
        page.child(grid)
    }

    fn thumb(&self, c: &Clip) -> Option<impl IntoElement + use<>> {
        let f = self.thumbs.get(&c.file)?.clone()?;
        Some(img(f).absolute().size_full().object_fit(ObjectFit::Cover))
    }

    fn want_thumbs(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.clips.iter().find(|c| !self.thumbs.contains_key(&c.file)).cloned() else { return };
        if self.reading >= 2 {
            return;
        }
        self.reading += 1;
        self.thumbs.insert(c.file.clone(), None);
        let ffmpeg = bundled("ffmpeg.exe", "ffmpeg/ffmpeg.exe");
        let job = cx.background_executor().spawn(async move {
            let f = strip::picture(&ffmpeg, &c.file, (c.to - c.from) * 0.6, true, THUMB);
            (c.file, f)
        });
        cx.spawn(async move |this, cx| {
            let (file, f) = job.await;
            let _ = this.update(cx, |this, cx| {
                this.reading -= 1;
                this.thumbs.insert(file, f);
                cx.notify();
            });
        })
        .detach();
    }
}

fn played(s: &Session, m: &Match) -> jiff::Zoned {
    (s.recording.start + jiff::SignedDuration::from_secs(m.from as i64)).to_zoned(jiff::tz::TimeZone::system())
}

fn outcome(m: &Match) -> &'static str {
    match m.score {
        (a, b) if a == b => "DRAW",
        _ if m.won => "VICTORY",
        _ => "DEFEAT",
    }
}

fn stats(m: &Match) -> gpui::Div {
    let one = |n: u32, what: &'static str| {
        div()
            .flex()
            .items_baseline()
            .gap(px(6.))
            .child(
                div().text_size(px(38.)).line_height(px(38.)).font_weight(gpui::FontWeight::BOLD).child(n.to_string()),
            )
            .child(div().text_color(rgb(DIM)).child(what))
    };
    div().flex().gap(px(22.)).child(one(m.kda.0, "kills")).child(one(m.kda.1, "deaths")).child(one(m.kda.2, "assists"))
}

fn bytes(b: u64) -> String {
    match b as f64 / 1e6 {
        mb if mb < 1000.0 => format!("{mb:.0} MB"),
        mb => format!("{:.1} GB", mb / 1000.0),
    }
}
