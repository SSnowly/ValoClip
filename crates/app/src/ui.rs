use gpui::{
    AssetSource, Bounds, Div, Rgba, SharedString, Stateful, Svg, canvas, div, fill, point, prelude::*, px, rgb, size,
    svg,
};
use std::borrow::Cow;
use valoclip_core::session::{Kind, Match};

pub const BACK: u32 = 0x1d1e21;
pub const PANEL: u32 = 0x121214;
pub const RAISE: u32 = 0x2c2d32;
pub const HOVER: u32 = 0x3a3b41;
pub const TEXT: u32 = 0xf2f2f4;
pub const DIM: u32 = 0xa3a3ac;
pub const KILL: u32 = 0xdce650;
pub const DEATH: u32 = 0xef4450;
pub const GREEN: u32 = 0x3d8f79;
pub const RED: u32 = 0xc23f49;
pub const FONT: &str = "Bahnschrift";

pub fn alpha(c: u32, a: f32) -> Rgba {
    Rgba { a, ..rgb(c) }
}

pub struct Assets;

macro_rules! icons {
    ($($name:literal: $path:literal),* $(,)?) => {
        impl AssetSource for Assets {
            fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
                Ok(match path {
                    $($name => Some(Cow::Borrowed(concat!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d=""#, $path, r#""/></svg>"#
                    ).as_bytes())),)*
                    _ => None,
                })
            }
            fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
                Ok(vec![])
            }
        }
    };
}

icons! {
    "play": "M7 4L20 12L7 20Z",
    "pause": "M6 4H10V20H6ZM14 4H18V20H14Z",
    "prev": "M5 4H8V20H5ZM20 4V20L9 12Z",
    "next": "M16 4H19V20H16ZM4 4L15 12L4 20Z",
    "down": "M5 8L12 15L19 8L21 10L12 19L3 10Z",
    "back": "M15 4L17 6L11 12L17 18L15 20L7 12Z",
    "forward": "M9 4L7 6L13 12L7 18L9 20L17 12Z",
    "back5": "M12 4V0L6 5L12 10V6A7 7 0 1 1 5 13H3A9 9 0 1 0 12 4Z",
    "forward5": "M12 4V0L18 5L12 10V6A7 7 0 1 0 19 13H21A9 9 0 1 1 12 4Z",
    "loop": "M17 1L22 5.500L17 10V6.500H7V11H5V4.500H17ZM7 23L2 18.500L7 14V17.500H17V13H19V19.500H7Z",
    "full": "M3 3H10V5H5V10H3ZM14 3H21V10H19V5H14ZM19 14H21V21H14V19H19ZM3 14H5V19H10V21H3Z",
    "gear": "M4 6H12V8H4ZM16 6H20V8H16ZM12 4H15V10H12ZM4 16H8V18H4ZM12 16H20V18H12ZM8 14H11V20H8Z",
    "close": "M5 7L7 5L12 10L17 5L19 7L14 12L19 17L17 19L12 14L7 19L5 17L10 12Z",
    "folder": "M3 5H10L12 8H21V19H3ZM5 10V17H19V10Z",
    "home": "M12 3L22 12H19V21H14V15H10V21H5V12H2Z",
    "save-as": "M11 3H13V12L16.500 8.500L18 10L12 16L6 10L7.500 8.500L11 12ZM4 18H20V20.500H4Z",
    "sound": "M3 9H7L12 4V20L7 15H3ZM15 8Q18 12 15 16L16.500 17.500Q21 12 16.500 6.500Z",
    "muted": "M3 9H7L12 4V20L7 15H3ZM15 9.400L16.400 8L18.500 10.100L20.600 8L22 9.400L19.900 11.500L22 13.600L20.600 15L18.500 12.900L16.400 15L15 13.600L17.100 11.500Z",
}

pub fn icon(name: &'static str, size: f32, color: u32) -> Svg {
    svg().path(name).size(px(size)).flex_none().text_color(rgb(color))
}

pub fn button(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(34.))
        .px(px(11.))
        .rounded(px(5.))
        .bg(rgb(RAISE))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)))
}

pub fn clock(t: f64) -> String {
    let s = t.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub fn strip_of(of: &Match) -> Div {
    let length = (of.to - of.from).max(1.);
    let rounds: Vec<f64> = of.rounds.iter().map(|r| (r.start - of.from) / length).collect();
    let marks: Vec<(f64, bool)> = of.marks.iter().map(|m| ((m.at - of.from) / length, m.kind == Kind::Kill)).collect();
    let marked = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let at = |t: f64| b.left() + b.size.width * t as f32;
            for r in &rounds {
                window.paint_quad(fill(Bounds::new(point(at(*r), b.top()), size(px(2.), b.size.height)), rgb(PANEL)));
            }
            for (t, kill) in &marks {
                let top = if *kill { px(0.) } else { b.size.height * 0.5 };
                let bar = Bounds::new(point(at(*t), b.top() + top), size(px(4.), b.size.height - top));
                window.paint_quad(fill(bar, rgb(if *kill { KILL } else { DEATH })));
            }
        },
    )
    .size_full();
    div().size_full().rounded(px(3.)).bg(rgb(0x232327)).overflow_hidden().child(marked)
}
