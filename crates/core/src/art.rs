use anyhow::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    pub picture: Option<String>,
}

#[derive(Default)]
pub struct Art {
    agents: HashMap<String, Item>,
    abilities: HashMap<(String, String), Item>,
    weapons: HashMap<String, Item>,
    maps: HashMap<String, Item>,
}

fn dir() -> PathBuf {
    crate::data_dir().join("art")
}

fn fetch(url: &str) -> Result<Vec<u8>> {
    let mut r = ureq::get(url).header("User-Agent", "match-data-client/1.0").call()?;
    Ok(r.body_mut().with_config().limit(32 << 20).read_to_vec()?)
}

fn list(name: &str) -> Result<Vec<Value>> {
    let file = dir().join(format!("{name}.json"));
    let fresh =
        file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 7 * 86400));
    if !fresh && let Ok(b) = fetch(&format!("https://valorant-api.com/v1/{name}")) {
        std::fs::create_dir_all(dir())?;
        std::fs::write(&file, b)?;
    }
    let mut v: Value = serde_json::from_slice(&std::fs::read(file)?)?;
    Ok(serde_json::from_value(v["data"].take())?)
}

fn shrink(png: &[u8]) -> Result<Vec<u8>> {
    let full = image::load_from_memory(png)?;
    let (w, h) = (full.width(), full.height());
    let side = match () {
        _ if w == h => 68,
        _ if w > 1000 => 800,
        _ => 152,
    };
    let mut out = std::io::Cursor::new(vec![]);
    let small = if w.max(h) > side { full.resize(side, side, image::imageops::FilterType::Lanczos3) } else { full };
    small.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

pub fn picture(url: &str) -> Result<PathBuf> {
    let name = url.trim_start_matches("https://").replace(['/', ':', '?'], "_");
    let file = dir().join(format!("small_{name}"));
    if !file.exists() {
        std::fs::create_dir_all(dir())?;
        let part = file.with_extension("part");
        std::fs::write(&part, shrink(&fetch(url)?)?)?;
        std::fs::rename(part, &file)?;
    }
    Ok(file)
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

fn item(v: &Value, key: &str) -> Item {
    Item { name: text(v, "displayName"), picture: v[key].as_str().map(Into::into) }
}

impl Art {
    pub fn load() -> Result<Self> {
        let mut a = Self::default();
        for v in list("agents")? {
            let id = text(&v, "uuid");
            for b in v["abilities"].as_array().into_iter().flatten() {
                let slot = match b["slot"].as_str().unwrap_or_default() {
                    "Grenade" => "GrenadeAbility",
                    s => s,
                };
                a.abilities.insert((id.clone(), slot.into()), item(b, "displayIcon"));
            }
            a.agents.insert(id, item(&v, "displayIcon"));
        }
        for v in list("weapons")? {
            a.weapons.insert(text(&v, "uuid"), item(&v, "killStreamIcon"));
        }
        for v in list("maps")? {
            a.maps.insert(text(&v, "mapUrl"), item(&v, "splash"));
        }
        Ok(a)
    }

    pub fn agent(&self, id: &str) -> Item {
        self.agents.get(&id.to_lowercase()).cloned().unwrap_or_default()
    }

    pub fn map(&self, url: &str) -> Item {
        self.maps.get(url).cloned().unwrap_or_default()
    }

    pub fn level(&self, name: &str) -> Option<Item> {
        self.maps.iter().find(|(url, _)| url.rsplit('/').next() == Some(name)).map(|(_, m)| m.clone())
    }

    pub fn weapon(&self, killer_agent: &str, damage: &Value) -> Item {
        let id = text(damage, "damageItem");
        let kind = text(damage, "damageType");
        self.weapons
            .get(&id.to_lowercase())
            .or_else(|| self.abilities.get(&(killer_agent.to_lowercase(), id)))
            .cloned()
            .unwrap_or(Item {
                name: match kind.as_str() {
                    "Melee" => "Knife".into(),
                    "Bomb" => "Spike".into(),
                    "Fall" => "Fall".into(),
                    _ => String::new(),
                },
                picture: None,
            })
    }
}
