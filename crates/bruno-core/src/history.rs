//! Recently sent requests, shared by the desktop app and tools.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub collection: String,
    pub collection_root: PathBuf,
    pub request_name: String,
    pub request_path: PathBuf,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub status_text: String,
    pub duration_ms: u128,
    pub response_size: usize,
    pub success: bool,
    pub error: Option<String>,
    pub sent_at: DateTime<Utc>,
    pub environment: Option<String>,
}

impl HistoryEntry {
    pub fn new(
        collection: &str,
        collection_root: impl Into<PathBuf>,
        request_name: &str,
        request_path: impl Into<PathBuf>,
        method: &str,
        url: &str,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            collection: collection.to_string(),
            collection_root: collection_root.into(),
            request_name: request_name.to_string(),
            request_path: request_path.into(),
            method: method.to_string(),
            url: url.to_string(),
            status: None,
            status_text: String::new(),
            duration_ms: 0,
            response_size: 0,
            success: false,
            error: None,
            sent_at: Utc::now(),
            environment: None,
        }
    }
}

/// A small capped history list persisted as JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub entries: Vec<HistoryEntry>,
    #[serde(default)]
    pub recent_collections: Vec<PathBuf>,
    #[serde(default)]
    pub last_collection: Option<PathBuf>,
    #[serde(default)]
    pub last_environment: Option<String>,
}

const MAX_ENTRIES: usize = 200;
const MAX_RECENT: usize = 12;

impl History {
    pub fn path() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("bruno-rust")
            .join("history.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        Self::load_from(&path).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    }

    pub fn push(&mut self, entry: HistoryEntry) {
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_ENTRIES);
    }

    pub fn remember_collection(&mut self, root: impl Into<PathBuf>) {
        let root = root.into();
        self.recent_collections.retain(|path| path != &root);
        self.recent_collections.insert(0, root.clone());
        self.recent_collections.truncate(MAX_RECENT);
        self.last_collection = Some(root);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
