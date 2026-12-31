use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

const RETRY: Duration = Duration::from_secs(15);
const PIPE: &str = r"\\.\pipe\discord-ipc-";
const LOGO: &str = "https://raw.githubusercontent.com/SSnowly/ValoClip/main/brand/icon-256.png";
const LINK: &str = "https://github.com/SSnowly/ValoClip";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Activity {
    pub doing: Option<String>,
    pub picture: Option<String>,
    pub since: Option<i64>,
}

impl Activity {
    fn json(&self) -> Value {
        let mut a = json!({
            "details": "Clipping Valorant with ValoClip",
            "assets": { "large_image": self.picture.as_deref().unwrap_or(LOGO) },
            "buttons": [{ "label": "Get ValoClip", "url": LINK }],
        });
        if self.picture.is_some() {
            a["assets"]["small_image"] = LOGO.into();
        }
        if let Some(d) = &self.doing {
            a["state"] = d.as_str().into();
        }
        if let Some(s) = self.since {
            a["timestamps"] = json!({ "start": s });
        }
        a
    }
}

struct Pipe(File);

impl Pipe {
    fn open(pipe: &str, id: &str) -> Result<Self> {
        let file = (0..10).find_map(|n| OpenOptions::new().read(true).write(true).open(format!("{pipe}{n}")).ok());
        let mut p = Self(file.ok_or_else(|| anyhow::anyhow!("Discord isn't open"))?);
        p.send(0, &json!({ "v": 1, "client_id": id }))?;
        ensure!(p.answer()?["evt"] == "READY", "Discord refused");
        Ok(p)
    }

    fn send(&mut self, kind: u32, body: &Value) -> Result<()> {
        let body = body.to_string();
        let mut all = kind.to_le_bytes().to_vec();
        all.extend((body.len() as u32).to_le_bytes());
        all.extend(body.as_bytes());
        Ok(self.0.write_all(&all)?)
    }

    fn answer(&mut self) -> Result<Value> {
        loop {
            let mut head = [0; 8];
            self.0.read_exact(&mut head)?;
            let kind = u32::from_le_bytes(head[..4].try_into()?);
            let size = u32::from_le_bytes(head[4..].try_into()?);
            ensure!(size < 1 << 20, "the answer is too long");
            let mut body = vec![0; size as usize];
            self.0.read_exact(&mut body)?;
            let body = serde_json::from_slice(&body)?;
            match kind {
                1 => return Ok(body),
                3 => self.send(4, &body)?,
                _ => anyhow::bail!("Discord closed the connection: {body}"),
            }
        }
    }

    fn show(&mut self, a: &Option<Activity>, number: u32) -> Result<()> {
        let args = json!({ "pid": std::process::id(), "activity": a.as_ref().map(Activity::json) });
        self.send(1, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": number.to_string() }))?;
        let answer = self.answer()?;
        ensure!(answer["evt"] != "ERROR", "{}", answer["data"]["message"]);
        Ok(())
    }
}

pub fn start(id: String) -> Sender<Option<Activity>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || run(PIPE, &id, rx));
    tx
}

fn run(name: &str, id: &str, rx: Receiver<Option<Activity>>) {
    let (mut pipe, mut wanted, mut shown, mut number) = (None, None, None, 0);
    loop {
        match rx.recv_timeout(RETRY) {
            Ok(a) => wanted = rx.try_iter().last().unwrap_or(a),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if pipe.is_none() {
            shown = None;
            if wanted.is_none() {
                continue;
            }
            pipe = Pipe::open(name, id).ok();
        }
        if wanted == shown {
            continue;
        }
        if let Some(p) = &mut pipe {
            number += 1;
            match p.show(&wanted, number) {
                Ok(()) => shown = wanted.clone(),
                Err(_) => pipe = None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_happening() {
        let a = Activity { doing: Some("Recording Split".into()), picture: Some("map".into()), since: Some(5) }.json();
        assert_eq!(a["state"], "Recording Split");
        assert_eq!(a["assets"], json!({ "large_image": "map", "small_image": LOGO }));
        assert_eq!(a["timestamps"]["start"], 5);
        let idle = Activity::default().json();
        assert!(idle.get("state").is_none() && idle.get("timestamps").is_none());
        assert_eq!(idle["assets"], json!({ "large_image": LOGO }));
    }

    fn frame(f: &mut File) -> (u32, Value) {
        let mut head = [0; 8];
        f.read_exact(&mut head).unwrap();
        let mut body = vec![0; u32::from_le_bytes(head[4..].try_into().unwrap()) as usize];
        f.read_exact(&mut body).unwrap();
        (u32::from_le_bytes(head[..4].try_into().unwrap()), serde_json::from_slice(&body).unwrap())
    }

    fn reply(f: &mut File, kind: u32, body: Value) {
        let body = body.to_string();
        f.write_all(&[&kind.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body.as_bytes()].concat()).unwrap();
    }

    #[test]
    fn talks_to_discord() {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
        use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW};
        let name = format!(r"\\.\pipe\valoclip-test-{}-", std::process::id());
        let wide: Vec<u16> = format!("{name}0").encode_utf16().chain([0]).collect();
        let pipe =
            unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_DUPLEX, 0, 1, 4096, 4096, 0, std::ptr::null()) };
        let mut server = unsafe { File::from_raw_handle(pipe.cast()) };
        let (tx, rx) = channel();
        std::thread::spawn(move || run(&name, "123", rx));
        tx.send(Some(Activity::default())).unwrap();
        unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) };

        assert_eq!(frame(&mut server), (0, json!({ "v": 1, "client_id": "123" })));
        reply(&mut server, 1, json!({ "evt": "READY" }));
        let (kind, first) = frame(&mut server);
        assert_eq!((kind, &first["cmd"]), (1, &json!("SET_ACTIVITY")));
        assert_eq!(first["args"]["activity"]["details"], "Clipping Valorant with ValoClip");
        reply(&mut server, 3, json!({ "ping": 1 }));
        assert_eq!(frame(&mut server), (4, json!({ "ping": 1 })));
        reply(&mut server, 1, json!({ "evt": null }));

        tx.send(None).unwrap();
        assert!(frame(&mut server).1["args"]["activity"].is_null());
        reply(&mut server, 1, json!({ "evt": null }));
    }

    #[test]
    #[ignore = "needs Discord"]
    fn unknown_app_is_refused() {
        let e = Pipe::open(PIPE, "1").err().unwrap().to_string();
        println!("{e}");
        assert!(e.contains("closed the connection"));
    }
}
