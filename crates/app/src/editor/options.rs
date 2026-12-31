use super::*;

impl Editor {
    pub(super) fn options(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let seconds = |label: &'static str, value: f64, change: fn(&mut Settings, f64)| {
            let button = |id: usize, sign: &'static str, by: f64| {
                button((label, id)).h(px(30.)).w(px(30.)).px_0().bg(rgb(HOVER)).child(sign).on_click(cx.listener(
                    move |this, _, _, cx| {
                        change(&mut this.settings, by);
                        this.settings.save(cx);
                        let on = this.all_moments().into_iter().find(|m| this.picked == Some((m.game, m.from)));
                        if let Some(m) = on {
                            this.choose(&m);
                        }
                        cx.notify();
                    },
                ))
            };
            line(label)
                .child(button(0, "−", -1.0))
                .child(div().w(px(44.)).text_center().child(format!("{value:.0} s")))
                .child(button(1, "+", 1.0))
        };
        let switch = |label: &'static str, on: bool, flip: fn(&mut Settings)| {
            line(label)
                .id(label)
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .w(px(40.))
                        .h(px(22.))
                        .p(px(3.))
                        .rounded(px(11.))
                        .bg(rgb(if on { KILL } else { 0x55565e }))
                        .when(on, |d| d.justify_end())
                        .child(div().size(px(16.)).rounded(px(8.)).bg(rgb(if on { PANEL } else { TEXT }))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    flip(&mut this.settings);
                    this.settings.save(cx);
                    cx.notify();
                }))
        };
        let title = |t: &'static str| div().mt(px(8.)).text_color(rgb(DIM)).child(t);
        let set = self.settings.clone();
        let status = cx.global::<Live>().status;
        let (obs, fix) = match () {
            _ if status.recording.is_some_and(|r| r.paused) => ("Recording is paused", None),
            _ if status.recording.is_some() => ("Recording now", None),
            _ if status.linked => ("Connected", None),
            _ if status.fixing => ("Close OBS once. It opens again, connected.", None),
            _ => match status.problem {
                Some(Problem::ObsMissing) => ("OBS isn't installed", None),
                Some(Problem::ObsNotLinked) => ("Not connected", Some("Connect")),
                Some(Problem::ObsClosed) => ("Not open", Some("Open OBS")),
                Some(_) => ("OBS doesn't answer. Restart it.", None),
                None => ("Connecting", None),
            },
        };
        let corners = [
            ("Top left", Corner::TopLeft),
            ("Top right", Corner::TopRight),
            ("Bottom left", Corner::BottomLeft),
            ("Bottom right", Corner::BottomRight),
        ];
        popup("options")
            .w(px(350.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(title("OBS").mt_0())
            .child(line(obs).children(fix.map(|text| {
                button("fix")
                    .h(px(30.))
                    .bg(rgb(TEXT))
                    .text_color(rgb(PANEL))
                    .hover(|s| s.bg(rgb(0xffffff)))
                    .child(text)
                    .on_click(|_, _, cx| cx.global::<Live>().tell(Command::Fix))
            })))
            .child(switch("Record my matches automatically", set.auto, |s| s.auto = !s.auto))
            .child(title("Cards over the game"))
            .child(switch("Show them", set.cards, |s| s.cards = !s.cards))
            .when(set.cards, |d| {
                d.child(switch("Hide from recordings and streams", set.hide_cards, |s| s.hide_cards = !s.hide_cards))
                    .child(
                        line("Where").child(
                            button("corner")
                                .h(px(30.))
                                .bg(rgb(HOVER))
                                .child(corners.iter().find(|c| c.1 == set.corner).unwrap().0)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let n = corners.iter().position(|c| c.1 == this.settings.corner).unwrap_or(0);
                                    this.settings.corner = corners[(n + 1) % 4].1;
                                    this.settings.save(cx);
                                    crate::cards::example(cx);
                                    cx.notify();
                                })),
                        ),
                    )
            })
            .child(title("New clips"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_h(px(30.))
                    .child(div().flex_1().min_w_0().truncate().child(set.folder().display().to_string()))
                    .child(
                        button("clip-folder")
                            .h(px(30.))
                            .bg(rgb(HOVER))
                            .child("Change")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx))),
                    ),
            )
            .child(seconds("Start before the kill", set.before, |s, by| s.before = (s.before + by).clamp(0.0, 120.0)))
            .child(seconds("End after the kill", set.after, |s, by| s.after = (s.after + by).clamp(1.0, 120.0)))
            .child(title(concat!("ValoClip ", env!("CARGO_PKG_VERSION"))))
            .child(switch("Start with Windows", set.autostart, |s| s.autostart = !s.autostart))
            .when(crate::presence::id().is_some(), |d| {
                d.child(switch("Show on Discord", set.discord, |s| s.discord = !s.discord))
            })
    }
}

fn line(label: &'static str) -> gpui::Div {
    div().flex().items_center().gap(px(6.)).min_h(px(30.)).child(div().flex_1().min_w_0().child(label))
}
