use crate::Live;
use crate::settings::Settings;
use gpui::App;
use std::time::Duration;
use valoclip_core::discord::{self, Activity};

const ID: &str = "1588062186268532810";

pub fn id() -> Option<String> {
    std::env::var("VALOCLIP_DISCORD").ok().or(Some(ID.into())).filter(|id| !id.is_empty())
}

pub fn follow(cx: &mut App) {
    let Some(id) = id() else { return };
    let discord = discord::start(id);
    cx.spawn(async move |cx| {
        let mut last = None;
        loop {
            let now = cx.update(current);
            if now != last {
                let _ = discord.send(now.clone());
                last = now;
            }
            cx.background_executor().timer(Duration::from_secs(4)).await;
        }
    })
    .detach();
}

fn current(cx: &mut App) -> Option<Activity> {
    if !cx.global::<Settings>().discord {
        return None;
    }
    let live = cx.global::<Live>();
    let (status, map, window) = (live.status, live.map.clone(), live.window);
    if let (Some(r), Some(map), true) = (status.recording, map, status.game) {
        return Some(Activity {
            doing: Some(format!("Recording {}", map.name)),
            picture: map.picture,
            since: Some(r.start.as_second()),
        });
    }
    let editing = window.and_then(|w| w.update(cx, |e, _, _| e.doing()).ok());
    match editing {
        Some(Some((doing, picture))) => Some(Activity { doing: Some(doing), picture, since: None }),
        Some(None) => Some(Activity::default()),
        None => status.game.then(Activity::default),
    }
}
