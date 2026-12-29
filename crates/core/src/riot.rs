use crate::gamelog::GameLog;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

pub struct Riot {
    agent: ureq::Agent,
    base: String,
    version: String,
    access: String,
    entitlement: String,
    pub me: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    access_token: String,
    token: String,
    subject: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct HistoryItem {
    #[serde(rename = "MatchID")]
    pub id: String,
    pub game_start_time: i64,
}

fn agent(own_machine: bool) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().disable_verification(own_machine).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("match-data-client/1.0")
        .build()
        .into()
}

impl Riot {
    pub fn connect(log: &GameLog) -> Result<Self> {
        let path = crate::local_app_data().join(r"Riot Games\Riot Client\Config\lockfile");
        let lock = std::fs::read_to_string(path).context("Valorant isn't open")?;
        let [_, _, port, password, scheme] = lock.trim().split(':').collect::<Vec<_>>()[..] else {
            bail!("the Riot Client lockfile looks different than expected");
        };
        let basic = BASE64_STANDARD.encode(format!("riot:{password}"));
        let token: Token = agent(true)
            .get(format!("{scheme}://127.0.0.1:{port}/entitlements/v1/token"))
            .header("Authorization", format!("Basic {basic}"))
            .call()
            .map_err(|e| match e {
                ureq::Error::StatusCode(404) => anyhow!("Valorant isn't open"),
                e => e.into(),
            })?
            .body_mut()
            .read_json()?;
        let shard = log.shard.as_deref().context("no region in the game log yet")?;
        Ok(Self {
            agent: agent(false),
            base: format!("https://pd.{shard}.a.pvp.net"),
            version: log.version.clone().context("no version in the game log yet")?,
            access: token.access_token,
            entitlement: token.token,
            me: token.subject,
        })
    }

    fn get(&self, path: &str) -> Result<Value> {
        const PLATFORM: &str = r#"{"platformType":"PC","platformOS":"Windows","platformOSVersion":"10.0.19042.1.256.64bit","platformChipset":"Unknown"}"#;
        Ok(self
            .agent
            .get(format!("{}{path}", self.base))
            .header("Authorization", format!("Bearer {}", self.access))
            .header("X-Riot-Entitlements-JWT", &self.entitlement)
            .header("X-Riot-ClientVersion", &self.version)
            .header("X-Riot-ClientPlatform", BASE64_STANDARD.encode(PLATFORM))
            .call()?
            .body_mut()
            .with_config()
            .limit(64 << 20)
            .read_json()?)
    }

    pub fn history(&self) -> Result<Vec<HistoryItem>> {
        let mut v = self.get(&format!("/match-history/v1/history/{}?startIndex=0&endIndex=20", self.me))?;
        Ok(serde_json::from_value(v["History"].take())?)
    }

    pub fn details(&self, id: &str) -> Result<Value> {
        self.get(&format!("/match-details/v1/matches/{id}"))
    }
}
