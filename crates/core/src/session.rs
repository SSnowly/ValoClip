use crate::{
    art::{Art, Item},
    gamelog::{self, GameLog},
    obs::{self, Recording},
    riot::Riot,
};
use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use std::collections::HashMap;

const ROUND_END_DELAY: f64 = 7.0;
const ROUND_START_DELAY: f64 = 0.24;
const SPIKE_TIMER: f64 = 45.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Kill,
    Death,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: f64,
    pub recorded: bool,
    pub kind: Kind,
    pub round: u32,
    pub streak: u32,
    pub mine: Item,
    pub other: Item,
    pub other_name: String,
    pub weapon: Item,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub number: u32,
    pub start: f64,
    pub won: bool,
    pub kills: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub id: String,
    pub map: Item,
    pub mode: String,
    pub agent: Item,
    pub score: (u32, u32),
    pub won: bool,
    pub kda: (u32, u32, u32),
    pub from: f64,
    pub to: f64,
    pub rounds: Vec<Round>,
    pub marks: Vec<Mark>,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub recording: Recording,
    pub matches: Vec<Match>,
}

fn secs(d: SignedDuration) -> f64 {
    d.as_secs_f64()
}

fn ms(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0) / 1000.0
}

fn middle(mut all: Vec<f64>) -> Option<f64> {
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

fn offset_from_starts(details: &Value) -> Option<f64> {
    let zero = Timestamp::from_millisecond(details["matchInfo"]["gameStartMillis"].as_i64()?).ok()?;
    let starts = round_starts(details);
    let kills = details["kills"].as_array()?;
    let found = round_ends(details)
        .iter()
        .filter_map(|(end, n)| {
            let start = starts.iter().rfind(|t| *t < end)?;
            let k = kills.iter().find(|k| k["round"].as_u64() == Some(*n as u64))?;
            let began = ms(&k["gameTime"]) - ms(&k["roundTime"]);
            Some(secs(start.duration_since(zero)) - began - ROUND_START_DELAY)
        })
        .collect();
    middle(found)
}

fn offset_from_ends(details: &Value) -> Option<f64> {
    let ends = round_ends(details);
    let start = Timestamp::from_millisecond(details["matchInfo"]["gameStartMillis"].as_i64()?).ok()?;
    let limit = ms(&details["matchInfo"]["gameLengthMillis"]) + 130.0;
    let mut end_of: HashMap<u32, f64> = HashMap::new();
    for (t, n) in &ends {
        let s = secs(t.duration_since(start));
        if s > 0.0 && s < limit {
            end_of.entry(*n).or_insert(s);
        }
    }
    let kills = details["kills"].as_array()?;
    let found: Vec<f64> = details["roundResults"]
        .as_array()?
        .iter()
        .filter_map(|r| {
            let n = r["roundNum"].as_u64()? as u32;
            let end = end_of.get(&n)?;
            let mut of_round = kills.iter().filter(|k| k["round"] == r["roundNum"]).peekable();
            let first = of_round.peek()?;
            let began = ms(&first["gameTime"]) - ms(&first["roundTime"]);
            let decided = match r["roundResultCode"].as_str()? {
                "Elimination" => of_round.map(|k| ms(&k["gameTime"])).fold(0.0, f64::max),
                "Defuse" => began + ms(&r["defuseRoundTime"]),
                "Detonate" => began + ms(&r["plantRoundTime"]) + SPIKE_TIMER,
                _ => return None,
            };
            Some(end - decided - ROUND_END_DELAY)
        })
        .collect();
    middle(found)
}

pub fn clock_offset(details: &Value) -> Option<f64> {
    offset_from_starts(details).or_else(|| offset_from_ends(details))
}

pub fn place(d: &Value, me: &str, rec: &Recording, art: &Art) -> Option<Match> {
    let info = &d["matchInfo"];
    let start = Timestamp::from_millisecond(info["gameStartMillis"].as_i64()?).ok()?;
    let zero = secs(start.duration_since(rec.start)) + clock_offset(d)?;

    let players: HashMap<&str, &Value> =
        d["players"].as_array()?.iter().filter_map(|p| Some((p["subject"].as_str()?, p))).collect();
    let agent_id = |who: &str| players.get(who).and_then(|p| p["characterId"].as_str()).unwrap_or_default().to_owned();
    let my = players.get(me)?;
    let team = &my["teamId"];
    let stat = |k: &str| my["stats"][k].as_u64().unwrap_or(0) as u32;

    let mut kills: Vec<&Value> = d["kills"].as_array()?.iter().collect();
    kills.sort_by_key(|k| k["gameTime"].as_i64());

    let mut marks: Vec<Mark> = vec![];
    for k in &kills {
        let (killer, victim) = (k["killer"].as_str().unwrap_or_default(), k["victim"].as_str().unwrap_or_default());
        let kind = match () {
            _ if victim == me => Kind::Death,
            _ if killer == me => Kind::Kill,
            _ => continue,
        };
        let (at, recorded) = rec.position(zero + ms(&k["gameTime"]));
        let other = if kind == Kind::Kill { victim } else { killer };
        let round = k["round"].as_u64().unwrap_or(0) as u32 + 1;
        let before = marks.iter().filter(|m| m.round == round && m.kind == Kind::Kill).count() as u32;
        let agent = art.agent(&agent_id(other));
        let name = players.get(other).and_then(|p| p["gameName"].as_str()).filter(|n| !n.is_empty());
        marks.push(Mark {
            at,
            recorded,
            kind,
            round,
            streak: before + (kind == Kind::Kill) as u32,
            mine: art.agent(&agent_id(me)),
            other_name: name.unwrap_or(&agent.name).to_owned(),
            other: agent,
            weapon: art.weapon(&agent_id(killer), &k["finishingDamage"]),
        });
    }

    let rounds = d["roundResults"]
        .as_array()?
        .iter()
        .filter_map(|r| {
            let k = kills.iter().find(|k| k["round"] == r["roundNum"])?;
            let number = r["roundNum"].as_u64()? as u32 + 1;
            Some(Round {
                number,
                start: rec.position(zero + ms(&k["gameTime"]) - ms(&k["roundTime"])).0,
                won: r["winningTeam"] == *team,
                kills: marks.iter().filter(|m| m.round == number && m.kind == Kind::Kill).count() as u32,
            })
        })
        .collect();

    let teams = d["teams"].as_array()?;
    let won_rounds = |mine: bool| {
        teams.iter().find(|t| (t["teamId"] == *team) == mine).and_then(|t| t["roundsWon"].as_u64()).unwrap_or(0) as u32
    };
    Some(Match {
        id: info["matchId"].as_str().unwrap_or_default().into(),
        map: art.map(info["mapId"].as_str().unwrap_or_default()),
        mode: mode(info["queueID"].as_str().unwrap_or_default()),
        agent: art.agent(&agent_id(me)),
        score: (won_rounds(true), won_rounds(false)),
        won: teams.iter().any(|t| t["teamId"] == *team && t["won"] == true),
        kda: (stat("kills"), stat("deaths"), stat("assists")),
        from: rec.position(zero).0,
        to: rec.position(zero + ms(&info["gameLengthMillis"])).0,
        rounds,
        marks,
    })
}

fn mode(queue: &str) -> String {
    match queue {
        "" => "Custom game".into(),
        "ggteam" => "Escalation".into(),
        "hurm" => "Team Deathmatch".into(),
        "spikerush" => "Spike Rush".into(),
        q => q[..1].to_uppercase() + &q[1..],
    }
}

fn saved(id: &str) -> std::path::PathBuf {
    crate::data_dir().join("matches").join(format!("{id}.json"))
}

fn ended_in(r: &Recording, fetched: Timestamp) -> bool {
    fetched > r.start && r.stop.is_none_or(|s| fetched < s + SignedDuration::from_mins(5))
}

pub fn sync(recs: &[Recording], log: &GameLog) -> Result<usize> {
    let riot = Riot::connect(log)?;
    let mut new = 0;
    for (_, id) in log.matches.iter().filter(|(t, _)| recs.iter().any(|r| ended_in(r, *t))) {
        if !saved(id).exists() {
            download(&riot, id, log)?;
            new += 1;
        }
    }
    for h in riot.history()? {
        let start = Timestamp::from_millisecond(h.game_start_time)?;
        let during = recs
            .iter()
            .any(|r| start < r.stop.unwrap_or(Timestamp::MAX) && start + SignedDuration::from_hours(2) > r.start);
        if !during || saved(&h.id).exists() {
            continue;
        }
        download(&riot, &h.id, log)?;
        new += 1;
    }
    Ok(new)
}

fn add_times(d: &mut Value, log: &GameLog) -> Result<()> {
    let start = Timestamp::from_millisecond(d["matchInfo"]["gameStartMillis"].as_i64().unwrap_or(0))?;
    let len = SignedDuration::from_millis(d["matchInfo"]["gameLengthMillis"].as_i64().unwrap_or(0));
    let ends: Vec<_> = log
        .round_ends
        .iter()
        .filter(|(t, _)| *t > start && *t < start + len + SignedDuration::from_secs(130))
        .collect();
    d["roundEnds"] = serde_json::to_value(ends.iter().map(|(t, n)| (t.to_string(), n)).collect::<Vec<_>>())?;
    let starts: Vec<_> = log
        .round_starts
        .iter()
        .filter(|t| **t > start && **t < start + len + SignedDuration::from_secs(130))
        .map(|t| t.to_string())
        .collect();
    d["roundStarts"] = serde_json::to_value(starts)?;
    Ok(())
}

fn add_missing_times(log: &GameLog) -> Result<()> {
    for f in std::fs::read_dir(saved("x").parent().unwrap()).into_iter().flatten().flatten() {
        let Ok(mut d) = serde_json::from_slice::<Value>(&std::fs::read(f.path())?) else { continue };
        if !round_starts(&d).is_empty() {
            continue;
        }
        add_times(&mut d, log)?;
        if !round_starts(&d).is_empty() && !round_ends(&d).is_empty() {
            std::fs::write(f.path(), serde_json::to_vec(&d)?)?;
        }
    }
    Ok(())
}

fn download(riot: &Riot, id: &str, log: &GameLog) -> Result<Value> {
    let mut d = riot.details(id)?;
    if !d["players"].as_array().is_some_and(|p| p.iter().any(|p| p["subject"] == *riot.me)) {
        return Ok(d);
    }
    d["me"] = riot.me.clone().into();
    add_times(&mut d, log)?;
    std::fs::create_dir_all(saved("x").parent().unwrap())?;
    std::fs::write(saved(id), serde_json::to_vec(&d)?)?;
    Ok(d)
}

fn round_ends(d: &Value) -> Vec<(Timestamp, u32)> {
    let all: Vec<(String, u32)> = serde_json::from_value(d["roundEnds"].clone()).unwrap_or_default();
    all.into_iter().filter_map(|(t, n)| Some((t.parse().ok()?, n))).collect()
}

fn round_starts(d: &Value) -> Vec<Timestamp> {
    let all: Vec<String> = serde_json::from_value(d["roundStarts"].clone()).unwrap_or_default();
    all.into_iter().filter_map(|t| t.parse().ok()).collect()
}

pub fn finished(during: Timestamp, art: &Art) -> Result<Option<Match>> {
    let log = gamelog::read_all();
    let riot = Riot::connect(&log)?;
    let recent = |start: i64| (-60_000..600_000).contains(&(during.as_millisecond() - start));
    let read = |id: &str| match std::fs::read(saved(id)) {
        Ok(b) => Ok(serde_json::from_slice(&b)?),
        Err(_) => download(&riot, id, &log),
    };
    let began = |d: &Value| d["matchInfo"]["gameStartMillis"].as_i64().unwrap_or(0);
    let mut found = None;
    for (_, id) in log.matches.iter().filter(|(t, _)| *t > during) {
        let d = read(id)?;
        if recent(began(&d)) {
            found = Some(d);
            break;
        }
    }
    if found.is_none()
        && let Some(h) = riot.history()?.iter().find(|h| recent(h.game_start_time))
    {
        found = Some(read(&h.id)?);
    }
    let Some(d) = found else { return Ok(None) };
    let start = Timestamp::from_millisecond(began(&d))?;
    let whole = Recording { file: Default::default(), start, stop: None, pauses: vec![] };
    Ok(place(&d, &riot.me, &whole, art))
}

pub fn sessions(recs: Vec<Recording>, art: &Art) -> Vec<Session> {
    let matches: Vec<Value> = std::fs::read_dir(saved("x").parent().unwrap())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok())
        .collect();
    recs.into_iter()
        .map(|recording| {
            let length = recording.length().unwrap_or(f64::MAX);
            let mut placed: Vec<Match> = matches
                .iter()
                .filter_map(|d| place(d, d["me"].as_str()?, &recording, art))
                .filter(|m| m.to > 0.0 && m.from < length)
                .collect();
            for m in &mut placed {
                m.marks.retain(|k| k.recorded && k.at >= 0.0 && k.at <= length);
            }
            placed.sort_by(|a, b| a.from.total_cmp(&b.from));
            Session { recording, matches: placed }
        })
        .collect()
}

pub fn load() -> Result<(Vec<Session>, Option<String>)> {
    let recs = obs::recordings();
    let log = gamelog::read_all();
    let problem = add_missing_times(&log).and_then(|_| sync(&recs, &log)).err().map(|e| e.to_string());
    Ok((sessions(recs, &Art::load()?), problem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_starts_work_for_any_round_end_delay() {
        let mut d = serde_json::json!({
            "matchInfo": { "gameStartMillis": 1_767_000_000_000i64, "gameLengthMillis": 60_000 },
            "kills": [{ "round": 0, "gameTime": 30_000, "roundTime": 10_000 }],
            "roundResults": [{ "roundNum": 0, "roundResultCode": "Elimination" }],
        });
        let at = |s: f64| Timestamp::from_millisecond(1_767_000_000_000 + (s * 1000.0) as i64).unwrap().to_string();
        d["roundEnds"] = serde_json::json!([[at(63.18), 0]]);
        d["roundStarts"] = serde_json::json!([at(48.24), at(70.0)]);
        assert!((clock_offset(&d).unwrap() - 28.0).abs() < 0.01);
        d["roundStarts"] = serde_json::json!([]);
        assert!((clock_offset(&d).unwrap() - 26.18).abs() < 0.01);
    }
}
