use gpui::App;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub before: f64,
    pub after: f64,
    pub volume: f64,
    pub auto: bool,
    pub cards: bool,
    pub hide_cards: bool,
    pub corner: Corner,
    pub autostart: bool,
    pub discord: bool,
    pub clip_folder: Option<PathBuf>,
}

impl gpui::Global for Settings {}

impl Default for Settings {
    fn default() -> Self {
        Self {
            before: 6.0,
            after: 3.0,
            volume: 1.0,
            auto: true,
            cards: true,
            hide_cards: true,
            corner: Corner::BottomLeft,
            autostart: false,
            discord: true,
            clip_folder: None,
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        valoclip_core::data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn folder(&self) -> PathBuf {
        self.clip_folder.clone().unwrap_or_else(|| crate::windows::documents().join("ValoClip"))
    }

    pub fn save(&self, cx: &mut App) {
        let old = cx.global::<Self>().clone();
        cx.set_global(self.clone());
        let _ = std::fs::create_dir_all(valoclip_core::data_dir());
        let _ = std::fs::write(Self::file(), serde_json::to_vec_pretty(self).unwrap_or_default());
        if old.auto != self.auto {
            cx.global::<crate::Live>().tell(valoclip_core::live::Command::Auto(self.auto));
        }
        if old.autostart != self.autostart {
            crate::windows::autostart(self.autostart);
        }
        if !self.cards {
            crate::cards::close(cx);
        }
    }
}
