use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Clip {
    pub file: PathBuf,
    pub recording: PathBuf,
    pub game: String,
    pub map: String,
    pub title: String,
    pub from: f64,
    pub to: f64,
    pub made: Timestamp,
}

fn list() -> PathBuf {
    crate::data_dir().join("clips.json")
}

fn read() -> Vec<Clip> {
    std::fs::read(list()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn all() -> Vec<Clip> {
    let mut all = read();
    all.retain(|c| c.file.exists());
    all.sort_by_key(|c| std::cmp::Reverse(c.made));
    all
}

pub fn add(c: Clip) -> anyhow::Result<()> {
    let mut all = read();
    all.retain(|o| o.file != c.file);
    all.push(c);
    std::fs::create_dir_all(crate::data_dir())?;
    let part = list().with_extension("part");
    std::fs::write(&part, serde_json::to_vec_pretty(&all)?)?;
    std::fs::rename(part, list())?;
    Ok(())
}
