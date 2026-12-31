use jiff::Timestamp;
use std::path::PathBuf;

#[derive(Default, Debug)]
pub struct GameLog {
    pub round_ends: Vec<(Timestamp, u32)>,
    pub round_starts: Vec<Timestamp>,
    pub matches: Vec<(Timestamp, String)>,
    pub shard: Option<String>,
    pub version: Option<String>,
}

pub fn dir() -> PathBuf {
    crate::local_app_data().join(r"VALORANT\Saved\Logs")
}

pub fn read_all() -> GameLog {
    let mut files: Vec<_> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().starts_with("ShooterGame"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    files.sort();
    let mut log = GameLog::default();
    for (_, path) in files {
        if let Ok(bytes) = std::fs::read(path) {
            parse(&String::from_utf8_lossy(&bytes), &mut log);
        }
    }
    log.round_ends.sort();
    log.round_ends.dedup();
    log.round_starts.sort();
    log.round_starts.dedup();
    log.matches.sort();
    log.matches.dedup();
    log
}

pub fn parse(text: &str, log: &mut GameLog) {
    for line in text.lines() {
        if line.contains("Response Code: [200]")
            && let Some((_, id)) = line.split_once(".a.pvp.net/match-details/v1/matches/")
            && let Some(id) = id.get(..36).filter(|i| i.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
            && let Some(t) = time(line)
        {
            log.matches.push((t, id.into()));
        }
        if let Some((_, n)) = line.split_once("AShooterGameState::OnRoundEnded for round '") {
            let n = n.split('\'').next().and_then(|n| n.parse().ok());
            if let (Some(t), Some(n)) = (time(line), n) {
                log.round_ends.push((t, n));
            }
        } else if line.contains("Gameplay started at local time ") {
            if !line.contains("(server time 0.000000)")
                && let Some(t) = time(line)
            {
                log.round_starts.push(t);
            }
        } else if let Some((_, v)) = line.split_once("CI server version: ") {
            log.version = v.split_whitespace().next().map(Into::into);
        } else if let Some((_, s)) = line.split_once("https://pd.")
            && let Some((shard, _)) = s.split_once(".a.pvp.net")
        {
            log.shard = Some(shard.into());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Place {
    #[default]
    Menu,
    AgentSelect,
    Loading,
    Playing(String),
}

pub struct Follower {
    file: PathBuf,
    read: u64,
    rest: Vec<u8>,
    level: String,
    pub place: Place,
    pub since: Option<Timestamp>,
}

impl Follower {
    pub fn new(file: PathBuf) -> Self {
        Self { file, read: 0, rest: vec![], level: String::new(), place: Place::Menu, since: None }
    }

    pub fn poll(&mut self) -> Vec<(Timestamp, Place)> {
        use std::io::{Read, Seek, SeekFrom};
        let Ok(mut f) = std::fs::File::open(&self.file) else { return vec![] };
        if f.metadata().map_or(0, |m| m.len()) < self.read {
            *self = Self::new(std::mem::take(&mut self.file));
        }
        if f.seek(SeekFrom::Start(self.read)).is_err() {
            return vec![];
        }
        self.read += f.read_to_end(&mut self.rest).unwrap_or(0) as u64;
        let Some(end) = self.rest.iter().rposition(|b| *b == b'\n') else { return vec![] };
        let done: Vec<u8> = self.rest.drain(..=end).collect();
        let mut out = vec![];
        for line in String::from_utf8_lossy(&done).lines() {
            if let Some((_, l)) = line.split_once("LogMapLoadModel: Update: [Map Name: ") {
                self.level = l.split(" |").next().unwrap_or_default().into();
            } else if let Some((_, state)) = line.split_once("Broadcasting state changed to ")
                && let Some(t) = time(line)
            {
                let place = match state.trim() {
                    "MainMenu" | "TransitionToMainMenu" => Place::Menu,
                    "Pregame" | "TransitionToPregame" => Place::AgentSelect,
                    "TransitionToInGame" => Place::Loading,
                    "InGame" => Place::Playing(self.level.clone()),
                    _ => continue,
                };
                if place != self.place || self.since.is_none() {
                    self.place = place.clone();
                    self.since = Some(t);
                    out.push((t, place));
                }
            }
        }
        out
    }
}

fn time(line: &str) -> Option<Timestamp> {
    let s = line.trim_start_matches('\u{feff}').strip_prefix('[')?.split(']').next()?;
    let (date, clock) = s.split_once('-')?;
    let (hms, ms) = clock.split_once(':')?;
    format!("{}T{}.{ms}Z", date.replace('.', "-"), hms.replace('.', ":")).parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_game() {
        use std::io::Write;
        let file = std::env::temp_dir().join("valoclip-follow.log");
        std::fs::write(&file, "[2026.12.29-15.31.21:451][5]LogGameFlowStateManager: [PlatformTime: 1] Broadcasting state changed to MainMenu\n").unwrap();
        let mut f = Follower::new(file.clone());
        assert_eq!(f.poll().len(), 1);
        let mut w = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        w.write_all(
            b"[2026.12.29-15.37.42:739][5]X: Broadcasting state changed to TransitionToInGame\n\
            [2026.12.29-15.38.16:771][5]LogMapLoadModel: Update: [Map Name: Foxtrot | Changed: FALSE]\n\
            [2026.12.29-15.38.16:771][5]X: Broadcasting state ch",
        )
        .unwrap();
        assert_eq!(f.poll().last().unwrap().1, Place::Loading);
        w.write_all(b"anged to InGame\n").unwrap();
        assert_eq!(f.poll().last().unwrap().1, Place::Playing("Foxtrot".into()));
        assert_eq!(f.poll(), vec![]);
        std::fs::write(&file, "x\n").unwrap();
        f.poll();
        assert_eq!(f.place, Place::Menu);
    }

    #[test]
    fn reads_finished_match_ids() {
        let mut l = GameLog::default();
        let line = |code: u32| {
            format!(
                "[2026.12.30-04.00.17:940][ 68]LogPlatformCommon: Platform HTTP Query End. QueryName: [MatchDetails_FetchMatchDetails], URL [GET https://pd.eu.a.pvp.net/match-details/v1/matches/01234567-89ab-cdef-0123-456789abcdef], @trace_id:b7 Response Code: [{code}], Seconds Since Query [0.8]\n"
            )
        };
        parse(&(line(404) + &line(200)), &mut l);
        let at = "2026-12-30T04:00:17.940Z".parse().unwrap();
        assert_eq!(l.matches, vec![(at, "01234567-89ab-cdef-0123-456789abcdef".to_string())]);
        assert_eq!(l.shard.as_deref(), Some("eu"));
    }

    #[test]
    fn reads_round_ends_and_region() {
        let mut l = GameLog::default();
        parse(
            "[2026.12.28-21.42.15:458][697]LogShooterGameState: Warning: AShooterGameState::OnRoundEnded for round '0'\n\
             [2026.12.28-21.42.15:484][697]LogShooterGameState: Warning: Gameplay started at local time 0.000000 (server time 0.000000)\n\
             [2026.12.28-21.42.45:578][425]LogShooterGameState: Warning: Gameplay started at local time 30.179688 (server time 30.292188)\n\
             [2026.12.28-21.37.09:565][  0]LogX: CI server version: release-13.11-shipping-8-6022148\n\
             [2026.12.28-21.37.09:565][  0]LogX: GET https://pd.eu.a.pvp.net/x",
            &mut l,
        );
        assert_eq!(l.round_ends, vec![("2026-12-28T21:42:15.458Z".parse().unwrap(), 0)]);
        assert_eq!(l.round_starts, vec!["2026-12-28T21:42:45.578Z".parse().unwrap()]);
        assert_eq!(l.shard.as_deref(), Some("eu"));
        assert_eq!(l.version.as_deref(), Some("release-13.11-shipping-8-6022148"));
    }
}
