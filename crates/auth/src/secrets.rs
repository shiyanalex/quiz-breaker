use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use trivia_core::{app_support_dir, ProviderId};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Secrets {
    pub openrouter: Option<String>,
    pub gemini: Option<String>,
    pub groq: Option<String>,
    pub custom: Option<String>,
}

fn clean_opt(val: Option<String>) -> Option<String> {
    val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn env_key(name: &str) -> Option<String> {
    clean_opt(std::env::var(name).ok())
}

impl Secrets {
    pub fn secrets_path() -> PathBuf {
        app_support_dir().join("secrets.json")
    }

    pub fn load_file() -> Self {
        let path = Self::secrets_path();
        let Ok(content) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    /// Loads saved secrets and fills missing keys from environment variables.
    pub fn load_effective() -> Self {
        let mut s = Self::load_file();
        s.openrouter = clean_opt(s.openrouter).or_else(|| env_key("OPENROUTER_API_KEY"));
        s.gemini = clean_opt(s.gemini).or_else(|| env_key("GEMINI_API_KEY"));
        s.groq = clean_opt(s.groq).or_else(|| env_key("GROQ_API_KEY"));
        s.custom = clean_opt(s.custom)
            .or_else(|| env_key("CUSTOM_API_KEY"))
            .or_else(|| env_key("OPENAI_API_KEY"));
        s
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::secrets_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create dir {}", parent.display()))?;
        }
        let mut cleaned = self.clone();
        cleaned.openrouter = clean_opt(cleaned.openrouter);
        cleaned.gemini = clean_opt(cleaned.gemini);
        cleaned.groq = clean_opt(cleaned.groq);
        cleaned.custom = clean_opt(cleaned.custom);

        let json = serde_json::to_string_pretty(&cleaned)?;
        fs::write(&path, json)
            .with_context(|| format!("failed to write {}", path.display()))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn get(&self, provider: ProviderId) -> Option<&str> {
        match provider {
            ProviderId::OpenRouter => self.openrouter.as_deref(),
            ProviderId::Gemini => self.gemini.as_deref(),
            ProviderId::Groq => self.groq.as_deref(),
            ProviderId::Custom => self.custom.as_deref(),
            ProviderId::Legacy => None,
        }
        .filter(|s| !s.trim().is_empty())
    }

    pub fn has_any_llm(&self) -> bool {
        self.get(ProviderId::OpenRouter).is_some()
            || self.get(ProviderId::Gemini).is_some()
            || self.get(ProviderId::Groq).is_some()
            || self.get(ProviderId::Custom).is_some()
    }
}
