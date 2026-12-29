use jiff::{Timestamp, civil, tz::TimeZone};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Recording {
    pub file: PathBuf,
    pub start: Timestamp,
    pub stop: Option<Timestamp>,
    pub pauses: Vec<(Timestamp, Option<Timestamp>)>,
}

impl Recording {
    pub fn position(&self, since_start: f64) -> (f64, bool) {
        let mut cut = 0.0;
        for (from, to) in &self.pauses {
            let from = from.duration_since(self.start).as_secs_f64();
            if since_start < from {
                break;
            }
            match to.map(|t| t.duration_since(self.start).as_secs_f64()) {
                Some(to) if since_start >= to => cut += to - from,
                _ => return (from - cut, false),
            }
        }
        (since_start - cut, true)
    }

    pub fn length(&self) -> Option<f64> {
        Some(self.position(self.stop?.duration_since(self.start).as_secs_f64()).0)
    }
}

pub fn recordings() -> Vec<Recording> {
    let dir = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join(r"obs-studio\logs");
    let mut all = vec![];
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if let (Some(day), Ok(bytes)) = (day(&name), std::fs::read(f.path())) {
            all.extend(parse(&String::from_utf8_lossy(&bytes), day, &TimeZone::system()));
        }
    }
    all.retain(|r| r.file.exists());
    all.sort_by_key(|r| std::cmp::Reverse(r.start));
    all
}

fn day(name: &str) -> Option<civil::DateTime> {
    let (d, t) = name.strip_suffix(".txt")?.split_once(' ')?;
    format!("{d}T{}", t.replace('-', ":")).parse().ok()
}

pub fn parse(text: &str, opened: civil::DateTime, tz: &TimeZone) -> Vec<Recording> {
    let mut out: Vec<Recording> = vec![];
    let (mut date, mut last) = (opened.date(), opened.time());
    for line in text.lines() {
        let Some(clock) = line.get(..12).and_then(|c| c.parse::<civil::Time>().ok()) else { continue };
        if clock.hour() + 12 < last.hour() {
            date = date.tomorrow().unwrap_or(date);
        }
        last = clock;
        let now = || date.to_datetime(clock).to_zoned(tz.clone()).ok().map(|z| z.timestamp());
        if let Some((_, rest)) = line.split_once("] Writing ")
            && let Some(file) = rest.split('\'').nth(1)
        {
            if let Some(start) = now() {
                out.push(Recording { file: file.into(), start, stop: None, pauses: vec![] });
            }
        } else if line.contains("==== Recording Stop") {
            if let Some(r) = out.last_mut() {
                r.stop = now();
            }
        } else if line.contains(": output ")
            && let Some(r) = out.last_mut().filter(|r| r.stop.is_none())
            && let Some(t) = now()
        {
            if line.ends_with(" paused") {
                r.pauses.push((t, None));
            } else if line.ends_with(" unpaused")
                && let Some(p) = r.pauses.last_mut()
            {
                p.1 = Some(t);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_are_not_in_the_video() {
        let log = "17:39:27.699: ==== Recording Start ====\n\
                   17:39:27.699: [mp4 output: 'simple_file_output'] Writing Hybrid MP4/MOV file 'C:/v/a.mp4'...\n\
                   17:39:30.616: output simple_file_output paused\n\
                   17:39:33.617: output simple_file_output unpaused\n\
                   17:39:36.619: ==== Recording Stop ====";
        let r = &parse(log, day("2026-12-29 17-39-25.txt").unwrap(), &TimeZone::UTC)[0];
        assert!((r.length().unwrap() - 5.919).abs() < 0.001);
        assert_eq!(r.position(2.0), (2.0, true));
        assert!(!r.position(4.0).1);
        assert!((r.position(7.0).0 - 3.999).abs() < 0.001);
    }

    #[test]
    fn recording_across_midnight() {
        let log = "23:50:00.100: ==== Recording Start ====\n\
                   23:50:00.100: [mp4 output: 'simple_file_output'] Writing Hybrid MP4/MOV file 'C:/v/a.mp4'...\n\
                   00:10:00.200: ==== Recording Stop ====";
        let r = parse(log, day("2026-12-28 23-40-00.txt").unwrap(), &TimeZone::UTC);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].start, "2026-12-28T23:50:00.1Z".parse().unwrap());
        assert_eq!(r[0].stop, Some("2026-12-29T00:10:00.2Z".parse().unwrap()));
    }
}
