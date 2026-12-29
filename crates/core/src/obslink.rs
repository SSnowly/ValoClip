use anyhow::{Context, Result, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

pub fn settings_file() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(r"obs-studio\plugin_config\obs-websocket\config.json")
}

fn settings(file: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn is_on(file: &Path) -> bool {
    settings(file).is_some_and(|s| s["server_enabled"] == true)
}

pub fn turn_on(file: &Path) -> Result<()> {
    let mut s =
        settings(file).unwrap_or_else(|| json!({"alerts_enabled": false, "first_load": false, "server_port": 4455}));
    if s["server_password"].as_str().unwrap_or_default().is_empty() {
        use std::hash::{BuildHasher, RandomState};
        s["server_password"] =
            format!("{:016x}{:016x}", RandomState::new().hash_one(1), RandomState::new().hash_one(2)).into();
        s["auth_required"] = true.into();
    }
    s["server_enabled"] = true.into();
    std::fs::create_dir_all(file.parent().context("no folder")?)?;
    let part = file.with_extension("part");
    std::fs::write(&part, serde_json::to_vec_pretty(&s)?)?;
    std::fs::rename(part, file)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Running {
    pub start: Timestamp,
    pub length: f64,
    pub paused: bool,
}

pub struct Link {
    ws: WebSocket<TcpStream>,
    pub recording: Option<Running>,
}

impl Link {
    pub fn open(file: &Path) -> Result<Self> {
        let s = settings(file).context("OBS has no connection settings")?;
        let port = s["server_port"].as_u64().unwrap_or(4455) as u16;
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let tcp = TcpStream::connect_timeout(&at, Duration::from_millis(500))?;
        tcp.set_read_timeout(Some(Duration::from_secs(2)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(2)))?;
        let (ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}"), tcp).map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut link = Self { ws, recording: None };

        let hello = link.next()?.context("OBS didn't answer")?;
        let mut me = json!({"rpcVersion": 1, "eventSubscriptions": 64});
        if let Some(salt) = hello["d"]["authentication"]["salt"].as_str() {
            let challenge = hello["d"]["authentication"]["challenge"].as_str().unwrap_or_default();
            me["authentication"] = answer(s["server_password"].as_str().unwrap_or_default(), salt, challenge).into();
        }
        link.send(1, me)?;
        if link.next().ok().flatten().is_none_or(|m| m["op"] != 2) {
            bail!("OBS refused the connection");
        }
        link.refresh()?;
        Ok(link)
    }

    fn send(&mut self, op: u8, d: Value) -> Result<()> {
        self.ws.send(Message::text(json!({"op": op, "d": d}).to_string()))?;
        Ok(())
    }

    fn next(&mut self) -> Result<Option<Value>> {
        loop {
            match self.ws.read() {
                Ok(Message::Text(t)) => return Ok(Some(serde_json::from_str(&t)?)),
                Ok(Message::Close(_)) => bail!("OBS closed"),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn ask(&mut self, what: &str) -> Result<Value> {
        self.send(6, json!({"requestType": what, "requestId": what}))?;
        loop {
            let m = self.next()?.context("OBS didn't answer")?;
            if m["op"] == 7 && m["d"]["requestId"] == what {
                let status = &m["d"]["requestStatus"];
                if status["result"] != true {
                    bail!("OBS said no: {}", status["comment"].as_str().unwrap_or("no reason given"));
                }
                return Ok(m["d"]["responseData"].clone());
            }
        }
    }

    pub fn refresh(&mut self) -> Result<()> {
        let s = self.ask("GetRecordStatus")?;
        self.recording = (s["outputActive"] == true).then(|| {
            let length = s["outputDuration"].as_f64().unwrap_or(0.0) / 1000.0;
            Running {
                start: Timestamp::now() - SignedDuration::from_secs_f64(length),
                length,
                paused: s["outputPaused"] == true,
            }
        });
        Ok(())
    }

    pub fn start(&mut self) -> Result<()> {
        self.ask("StartRecord").map(drop)
    }

    pub fn stop(&mut self) -> Result<()> {
        self.ask("StopRecord").map(drop)
    }
}

fn answer(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |s: String| BASE64_STANDARD.encode(Sha256::digest(s));
    hash(hash(format!("{password}{salt}")) + challenge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_like_the_documentation() {
        let a = answer(
            "supersecretpassword",
            "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
            "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
        );
        assert_eq!(a, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }

    #[test]
    fn turning_on_keeps_the_other_settings() {
        let f = std::env::temp_dir().join("valoclip-obs").join("config.json");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, r#"{"server_enabled":false,"server_password":"abc","server_port":4460,"other":1}"#).unwrap();
        assert!(!is_on(&f));
        turn_on(&f).unwrap();
        assert!(is_on(&f));
        let s = settings(&f).unwrap();
        assert_eq!(
            (s["server_password"].as_str(), s["server_port"].as_u64(), s["other"].as_u64()),
            (Some("abc"), Some(4460), Some(1))
        );
        std::fs::remove_file(&f).unwrap();
        turn_on(&f).unwrap();
        assert!(settings(&f).unwrap()["server_password"].as_str().unwrap().len() == 32);
    }
}
