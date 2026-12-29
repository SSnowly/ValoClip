use crate::art::{Art, Item};
use crate::gamelog::{self, Follower, Place};
use crate::obslink::{self, Link, Running};
use crate::programs;
use crate::session::{self, Match};
use jiff::Timestamp;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

const AFTER_MATCH: Duration = Duration::from_secs(6);
const CARD: Duration = Duration::from_secs(4);
const RESULT: Duration = Duration::from_secs(9);
const WARNING_IN_GAME: Duration = Duration::from_secs(10);
const OVER: Duration = Duration::from_secs(25);
const SETTLE: Duration = Duration::from_secs(20);
const RESULT_WAIT: Duration = Duration::from_secs(150);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    ObsMissing,
    ObsClosed,
    ObsNotLinked,
    ObsSilent,
    DidNotStart,
    NobodyRecords,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Video {
    None,
    Saving,
    Saved,
    StillRunning,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    Ready { auto: bool },
    Problem { what: Problem, playing: bool, fixing: bool },
    Recording { map: Item, already: Option<f64> },
    Over { map: Item },
    Result { of: Box<Match>, video: Video },
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Status {
    pub game: bool,
    pub linked: bool,
    pub recording: Option<Running>,
    pub problem: Option<Problem>,
    pub fixing: bool,
}

#[derive(Debug)]
pub enum Event {
    Card(Option<Card>),
    Status(Status),
    Changed,
}

#[derive(Debug)]
pub enum Command {
    Auto(bool),
    Fix,
    Dismiss,
}

pub struct Setup {
    pub auto: bool,
    pub log: PathBuf,
    pub obs_settings: PathBuf,
    pub pretend_running: bool,
}

impl Setup {
    pub fn new(auto: bool) -> Self {
        Self {
            auto,
            log: gamelog::dir().join("ShooterGame.log"),
            obs_settings: obslink::settings_file(),
            pretend_running: false,
        }
    }
}

struct Watch {
    setup: Setup,
    out: Box<dyn Fn(Event) + Send>,
    log: Follower,
    link: Option<Link>,
    next_try: Instant,
    game: bool,
    obs_open: bool,
    obs_since: Instant,
    launched: Option<Instant>,
    recorded: bool,
    mine: bool,
    asked: Option<Instant>,
    gave_up: bool,
    stop_at: Option<Instant>,
    fixing: bool,
    match_since: Option<Timestamp>,
    map: Item,
    announced: bool,
    card: Option<(Card, Option<Instant>)>,
    dismissed: Option<Problem>,
    status: Status,
    art: Option<Art>,
    results: (Sender<Match>, Receiver<Match>),
}

pub fn watch(setup: Setup, out: impl Fn(Event) + Send + 'static) -> Sender<Command> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("watch".into())
        .spawn(move || {
            let now = Instant::now();
            let mut w = Watch {
                log: Follower::new(setup.log.clone()),
                setup,
                out: Box::new(out),
                link: None,
                next_try: now,
                game: false,
                obs_open: false,
                obs_since: now,
                launched: None,
                recorded: false,
                mine: false,
                asked: None,
                gave_up: false,
                stop_at: None,
                fixing: false,
                match_since: None,
                map: Item::default(),
                announced: false,
                card: None,
                dismissed: None,
                status: Status::default(),
                art: None,
                results: channel(),
            };
            let mut n = 0u32;
            loop {
                loop {
                    match rx.try_recv() {
                        Ok(c) => w.command(c),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return,
                    }
                }
                w.tick(n.is_multiple_of(4));
                n = n.wrapping_add(1);
                std::thread::sleep(Duration::from_millis(500));
            }
        })
        .expect("a thread");
    tx
}

fn mine_file() -> PathBuf {
    crate::data_dir().join("recording.txt")
}

impl Watch {
    fn command(&mut self, c: Command) {
        match c {
            Command::Auto(on) => {
                self.setup.auto = on;
                self.dismissed = None;
                if matches!(self.card, Some((Card::Problem { .. } | Card::Ready { .. }, _))) {
                    self.hide();
                }
            }
            Command::Dismiss => {
                if let Some((Card::Problem { what, .. }, _)) = &self.card {
                    self.dismissed = Some(*what);
                }
                self.hide();
            }
            Command::Fix => {
                self.gave_up = false;
                self.fixing = true;
            }
        }
    }

    fn show(&mut self, card: Card, how_long: Option<Duration>) {
        if self.card.as_ref().is_some_and(|c| c.0 == card) {
            return;
        }
        self.card = Some((card.clone(), how_long.map(|d| Instant::now() + d)));
        (self.out)(Event::Card(Some(card)));
    }

    fn hide(&mut self) {
        if self.card.take().is_some() {
            (self.out)(Event::Card(None));
        }
    }

    fn recording(&self) -> Option<Running> {
        self.link.as_ref().and_then(|l| l.recording)
    }

    fn tick(&mut self, look: bool) {
        if look {
            self.look_at_programs();
        }
        self.talk_to_obs();
        if self.game {
            for (at, place) in self.log.poll() {
                self.moved(at, place);
            }
        }
        self.fix();
        self.record();
        self.warn();
        if let Ok(m) = self.results.1.try_recv() {
            let video = match self.recording() {
                _ if !self.recorded => Video::None,
                None => Video::Saved,
                Some(_) if self.mine => Video::Saving,
                Some(_) => Video::StillRunning,
            };
            self.show(Card::Result { of: Box::new(m), video }, Some(RESULT));
            (self.out)(Event::Changed);
        }
        if self.recording().is_none()
            && let Some((Card::Result { of, video: Video::Saving }, until)) = self.card.clone()
        {
            let left = until.map(|t| t.saturating_duration_since(Instant::now()));
            self.show(Card::Result { of, video: Video::Saved }, left);
        }
        if self.card.as_ref().is_some_and(|c| c.1.is_some_and(|t| t <= Instant::now())) {
            self.hide();
        }
        let status = Status {
            game: self.game,
            linked: self.link.is_some(),
            recording: self.recording(),
            problem: self.problem(),
            fixing: self.fixing,
        };
        if (Status { recording: self.status.recording, ..status }) != self.status
            || status.recording.is_some() != self.status.recording.is_some()
        {
            let ended = self.status.recording.is_some() && status.recording.is_none();
            (self.out)(Event::Status(status));
            if ended {
                (self.out)(Event::Changed);
            }
        }
        self.status = status;
    }

    fn look_at_programs(&mut self) {
        let (game, open) = if self.setup.pretend_running {
            (true, true)
        } else {
            let all = programs::running();
            let has = |name: &str| all.iter().any(|p| p.eq_ignore_ascii_case(name));
            (has(programs::VALORANT), has(programs::OBS))
        };
        if open != self.obs_open {
            self.obs_open = open;
            self.obs_since = Instant::now();
            self.next_try = Instant::now();
        }
        if game && !self.game {
            self.log = Follower::new(self.setup.log.clone());
            let old = self.log.poll();
            self.dismissed = None;
            self.game = true;
            if let (Some((at, place)), true) = (old.last(), self.log_is_current())
                && *place != Place::Menu
            {
                self.moved(*at, place.clone());
            }
            if self.setup.auto && !self.obs_open && obslink::is_on(&self.setup.obs_settings) {
                self.open_obs(true);
            }
        } else if !game && self.game {
            self.game = false;
            self.leave_match();
            if matches!(self.card, Some((Card::Problem { .. }, _))) {
                self.hide();
            }
        }
    }

    fn open_obs(&mut self, hidden: bool) {
        if self.launched.is_none_or(|t| t.elapsed() > SETTLE) && programs::start_obs(hidden).is_ok() {
            self.launched = Some(Instant::now());
        }
    }

    fn log_is_current(&self) -> bool {
        let written = std::fs::metadata(&self.setup.log).and_then(|m| m.modified());
        written.is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 300))
    }

    fn talk_to_obs(&mut self) {
        if let Some(l) = &mut self.link {
            if l.refresh().is_err() {
                self.link = None;
                self.next_try = Instant::now() + Duration::from_secs(2);
            }
        } else if self.obs_open && self.next_try <= Instant::now() && obslink::is_on(&self.setup.obs_settings) {
            self.next_try = Instant::now() + Duration::from_secs(2);
            if let Ok(l) = Link::open(&self.setup.obs_settings) {
                let saved: Option<Timestamp> = std::fs::read_to_string(mine_file()).ok().and_then(|t| t.parse().ok());
                if let (Some(r), Some(t)) = (l.recording, saved) {
                    self.mine = !r.paused && r.start.duration_since(t).as_secs_f64().abs() < 5.0;
                }
                self.link = Some(l);
                self.gave_up = false;
                self.announced = false;
                if self.game && self.match_since.is_none() && self.problem().is_none() {
                    self.show(Card::Ready { auto: self.setup.auto }, Some(CARD));
                }
            }
        }
        if self.recording().is_none() && self.mine && self.asked.is_none() {
            self.mine = false;
            let _ = std::fs::remove_file(mine_file());
        }
    }

    fn moved(&mut self, at: Timestamp, place: Place) {
        match place {
            Place::Loading | Place::Playing(_) => {
                self.stop_at = None;
                if let Place::Playing(level) = &place {
                    self.art = self.art.take().or_else(|| Art::load().ok());
                    self.map = self
                        .art
                        .as_ref()
                        .and_then(|a| a.level(level))
                        .unwrap_or(Item { name: level.clone(), picture: None });
                    if level == "Range" || level.starts_with("Poveglia") {
                        self.map = Item::default();
                        self.leave_match();
                        return;
                    }
                }
                if self.match_since.is_none() {
                    self.match_since = Some(at);
                    self.announced = false;
                    self.gave_up = false;
                    self.recorded = false;
                    self.asked = None;
                    self.dismissed = None;
                }
                if matches!(place, Place::Playing(_)) {
                    self.match_since = Some(at);
                }
            }
            Place::Menu | Place::AgentSelect => self.leave_match(),
        }
    }

    fn leave_match(&mut self) {
        let Some(since) = self.match_since.take() else { return };
        if self.mine || self.asked.is_some() {
            self.stop_at = Some(Instant::now() + AFTER_MATCH);
        }
        let map = std::mem::take(&mut self.map);
        if map.name.is_empty() || map.picture.is_none() {
            return;
        }
        self.show(Card::Over { map }, Some(OVER));
        let tx = self.results.0.clone();
        std::thread::spawn(move || {
            let began = Instant::now();
            let Ok(art) = Art::load() else { return };
            while began.elapsed() < RESULT_WAIT {
                std::thread::sleep(Duration::from_secs(4));
                if let Ok(Some(m)) = session::finished(since, &art) {
                    let _ = tx.send(m);
                    return;
                }
            }
        });
    }

    fn record(&mut self) {
        let now = Instant::now();
        let recording = self.recording();
        if let Some(r) = recording {
            if self.asked.take().is_some() {
                self.mine = true;
                self.gave_up = false;
                let _ = std::fs::create_dir_all(crate::data_dir());
                let _ = std::fs::write(mine_file(), r.start.to_string());
            }
            if self.match_since.is_some() && !self.announced && !self.map.name.is_empty() {
                self.announced = true;
                self.recorded = true;
                self.show(
                    Card::Recording { map: self.map.clone(), already: (!self.mine).then_some(r.length) },
                    Some(CARD),
                );
            }
        }
        if self.announced
            && recording.is_none()
            && self.link.is_some()
            && self.match_since.is_some()
            && self.asked.is_none()
        {
            self.gave_up = true;
        }
        let auto = self.setup.auto && self.match_since.is_some() && !self.map.name.is_empty() && !self.gave_up;
        if let Some(l) = &mut self.link {
            if self.stop_at.is_some_and(|t| t <= now) {
                self.stop_at = None;
                self.asked = None;
                if self.mine && recording.is_some() {
                    let _ = l.stop();
                }
            }
            if auto && recording.is_none() {
                match self.asked {
                    None => {
                        let _ = l.start();
                        self.asked = Some(now);
                    }
                    Some(t) if t.elapsed() > Duration::from_secs(5) => {
                        self.asked = None;
                        self.gave_up = true;
                    }
                    Some(_) => {}
                }
            }
        }
    }

    fn problem(&self) -> Option<Problem> {
        if self.recording().is_some() {
            return None;
        }
        if self.link.is_none() {
            return match () {
                _ if !self.obs_open && self.launched.is_some_and(|t| t.elapsed() < SETTLE) => None,
                _ if !self.obs_open && programs::obs().is_none() => Some(Problem::ObsMissing),
                _ if !self.obs_open => Some(Problem::ObsClosed),
                _ if !obslink::is_on(&self.setup.obs_settings) => Some(Problem::ObsNotLinked),
                _ if self.obs_since.elapsed() < SETTLE => None,
                _ => Some(Problem::ObsSilent),
            };
        }
        match self.match_since {
            Some(_) if self.gave_up => Some(Problem::DidNotStart),
            Some(_) if !self.setup.auto => Some(Problem::NobodyRecords),
            _ => None,
        }
    }

    fn warn(&mut self) {
        if !self.game {
            return;
        }
        let playing = self.match_since.is_some();
        match self.problem() {
            Some(what) if self.dismissed != Some(what) => {
                let busy = matches!(self.card, Some((Card::Over { .. } | Card::Result { .. }, _)));
                if !busy {
                    self.show(Card::Problem { what, playing, fixing: self.fixing }, playing.then_some(WARNING_IN_GAME));
                    if playing {
                        self.dismissed = Some(what);
                    }
                }
            }
            Some(_) => {}
            None => {
                if matches!(self.card, Some((Card::Problem { .. }, _))) {
                    self.hide();
                }
            }
        }
    }

    fn fix(&mut self) {
        if !self.fixing {
            return;
        }
        if !self.obs_open {
            if !obslink::is_on(&self.setup.obs_settings) {
                let _ = obslink::turn_on(&self.setup.obs_settings);
            }
            self.open_obs(false);
            self.fixing = false;
            return;
        }
        match self.problem() {
            Some(Problem::ObsNotLinked) => {}
            Some(Problem::NobodyRecords | Problem::DidNotStart) => {
                if let Some(l) = &mut self.link {
                    let _ = l.start();
                    self.asked = Some(Instant::now());
                }
                self.fixing = false;
            }
            _ => self.fixing = false,
        }
    }
}
