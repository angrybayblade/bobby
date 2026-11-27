//! The Bobby server's HTTP API, as this app reads it. The server is the engine: this app is one of its views, and
//! only needs the parts of each answer it draws.
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize, Clone, Debug)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Recent {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub number: u64,
    pub progress: Option<Progress>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Home {
    pub version: String,
    pub recents: Vec<Recent>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Pr {
    pub title: String,
    pub owner: String,
    pub repo: String,
    pub number: u64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct File {
    pub path: String,
    pub status: String,
    pub binary: bool,
    pub additions: u32,
    pub deletions: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Line {
    pub t: String,
    pub o: Option<u32>,
    pub n: Option<u32>,
    pub s: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Hunk {
    pub file: String,
    pub header: String,
    #[serde(default)]
    pub context: String,
    pub lines: Vec<Line>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Graph {
    pub pr: Pr,
    pub files: Vec<File>,
    pub hunks: Vec<Hunk>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Building {
    #[serde(default)]
    pub error: Option<String>,
}

/// What asking for a review's graph can answer: the graph, or that it's still being built.
pub enum Asked {
    Ready(Box<Graph>),
    Building(Building),
}

#[derive(Clone)]
pub struct Client {
    base: String,
    agent: ureq::Agent,
}

impl Client {
    pub fn new(base: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(120)))
            .build();
        Self { base: base.trim_end_matches('/').to_string(), agent: config.into() }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn home(&self) -> Result<Home, String> {
        let mut res = self.agent.get(format!("{}/api/home", self.base)).call().map_err(|e| self.unreachable(e))?;
        res.body_mut().read_json().map_err(|e| e.to_string())
    }

    /// Asks the server to open a review it isn't holding. Answers at once: the build goes on behind `graph`.
    pub fn open(&self, id: &str) -> Result<(), String> {
        let mut res = self
            .agent
            .post(format!("{}/r/{}/api/open", self.base, id))
            .send_json(serde_json::json!({}))
            .map_err(|e| self.unreachable(e))?;
        if res.status().is_success() {
            return Ok(());
        }
        Err(error_of(&mut res))
    }

    pub fn graph(&self, id: &str) -> Result<Asked, String> {
        let mut res = self.agent.get(format!("{}/r/{}/api/graph", self.base, id)).call().map_err(|e| self.unreachable(e))?;
        match res.status().as_u16() {
            200 => {
                // Up to tens of MB for a large PR.
                let body = res.body_mut().with_config().limit(512 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
                serde_json::from_slice(&body).map(Asked::Ready).map_err(|e| e.to_string())
            }
            202 => res.body_mut().read_json().map(Asked::Building).map_err(|e| e.to_string()),
            _ => Err(error_of(&mut res)),
        }
    }

    fn unreachable(&self, e: ureq::Error) -> String {
        format!("Can't reach Bobby at {}: {e}", self.base)
    }
}

fn error_of(res: &mut ureq::http::Response<ureq::Body>) -> String {
    let status = res.status();
    res.body_mut()
        .read_json::<Building>()
        .ok()
        .and_then(|b| b.error)
        .unwrap_or_else(|| format!("Bobby answered {status}"))
}
