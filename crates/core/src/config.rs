use crate::types::{ModelSlot, OcrMode, ProviderId, RegionRect, SourceMode, UiLanguage};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const CURRENT_OPENROUTER_CATALOG_VERSION: u32 = 5;
pub const CUSTOM_OPENROUTER_SLOT_PREFIX: &str = "or-custom-";

pub fn is_openrouter_free_model(model: &str) -> bool {
    model.ends_with(":free")
}

pub fn is_custom_openrouter_slot(id: &str) -> bool {
    id.starts_with(CUSTOM_OPENROUTER_SLOT_PREFIX)
}

pub fn make_custom_openrouter_slot(
    model_id: &str,
    label: Option<String>,
    supports_vision: bool,
) -> ModelSlot {
    let trimmed = model_id.trim();
    let id = format!("or-{}", trimmed.replace(['/', ':', '.'], "-"));
    let display = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.to_string());
    ModelSlot {
        id,
        label: display,
        provider: ProviderId::OpenRouter,
        model: trimmed.to_string(),
        enabled: true,
        use_web_search: false,
        supports_vision,
        weight: if supports_vision { 1.15 } else { 1.0 },
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomProviderConfig {
    pub base_url: String,
    pub model: String,
    pub supports_vision: bool,
}

impl Default for CustomProviderConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_string(),
            model: String::new(),
            supports_vision: false,
        }
    }
}

impl CustomProviderConfig {
    pub fn is_configured(&self) -> bool {
        !self.base_url.trim().is_empty() && !self.model.trim().is_empty()
    }

    pub fn chat_completions_url(&self) -> String {
        let trimmed = self.base_url.trim().trim_end_matches('/');
        if trimmed.ends_with("/chat/completions") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/chat/completions")
        }
    }

    pub fn display_label(&self) -> String {
        let m = self.model.trim();
        if m.is_empty() {
            "Custom".to_string()
        } else {
            m.to_string()
        }
    }
}

fn default_legacy_catalog_version() -> u32 {
    0
}

fn migrate_legacy_app_support_dir(new_dir: &PathBuf) {
    if new_dir.exists() {
        return;
    }
    let Some(parent) = new_dir.parent() else {
        return;
    };
    let legacy_dir = parent.join("trivia-live");
    if !legacy_dir.exists() {
        return;
    }
    if fs::create_dir_all(new_dir).is_err() {
        return;
    }
    for file_name in ["config.json", "secrets.json"] {
        let src = legacy_dir.join(file_name);
        let dst = new_dir.join(file_name);
        if src.exists() && fs::copy(&src, &dst).is_ok() {
            #[cfg(unix)]
            if file_name == "secrets.json" {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o600));
            }
        }
    }
}

pub fn app_support_dir() -> PathBuf {
    static MIGRATED: std::sync::Once = std::sync::Once::new();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = home
        .join("Library")
        .join("Application Support")
        .join("quizbreaker");
    MIGRATED.call_once(|| migrate_legacy_app_support_dir(&dir));
    dir
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub source_mode: SourceMode,
    pub capture_enabled: bool,
    pub selected_region: Option<RegionRect>,
    pub selected_camera_id: Option<String>,
    pub ocr_mode: OcrMode,
    pub ocr_languages: Vec<String>,
    pub ui_language: UiLanguage,
    pub vision_mode: bool,
    pub auto_trigger: bool,
    pub always_on_top: bool,
    pub openrouter_free_only: bool,
    #[serde(default = "default_legacy_catalog_version")]
    pub openrouter_catalog_version: u32,
    pub proxy_url: Option<String>,
    pub custom_provider: CustomProviderConfig,
    pub manual_hotkey: String,
    pub model_slots: Vec<ModelSlot>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            source_mode: SourceMode::ScreenRegion,
            capture_enabled: true,
            selected_region: None,
            selected_camera_id: None,
            ocr_mode: OcrMode::Fast,
            ocr_languages: vec!["ru-RU".to_string(), "en-US".to_string()],
            ui_language: UiLanguage::Ru,
            vision_mode: false,
            auto_trigger: false,
            always_on_top: true,
            openrouter_free_only: true,
            openrouter_catalog_version: CURRENT_OPENROUTER_CATALOG_VERSION,
            proxy_url: None,
            custom_provider: CustomProviderConfig::default(),
            manual_hotkey: "Cmd+Shift+Space".to_string(),
            model_slots: default_model_slots(),
        }
    }
}

pub fn default_openrouter_free_slots() -> Vec<ModelSlot> {
    vec![
        ModelSlot {
            id: "or-nvidia-nemotron-3-5-lightning-free".to_string(),
            label: "NVIDIA: Nemotron 3.5 Lightning".to_string(),
            provider: ProviderId::OpenRouter,
            model: "nvidia/nemotron-3.5-lightning:free".to_string(),
            enabled: true,
            use_web_search: false,
            supports_vision: false,
            weight: 1.0,
        },
        ModelSlot {
            id: "or-nvidia-nemotron-3-5-super-vl-free".to_string(),
            label: "NVIDIA: Nemotron 3.5 Super VL".to_string(),
            provider: ProviderId::OpenRouter,
            model: "nvidia/nemotron-3.5-super-vl:free".to_string(),
            enabled: true,
            use_web_search: false,
            supports_vision: true,
            weight: 1.15,
        },
        ModelSlot {
            id: "or-nvidia-nemotron-3-nano-omni-30b-a3b-reasoning-free".to_string(),
            label: "NVIDIA: Nemotron 3 Nano Omni".to_string(),
            provider: ProviderId::OpenRouter,
            model: "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free".to_string(),
            enabled: true,
            use_web_search: false,
            supports_vision: true,
            weight: 1.05,
        },
    ]
}

pub fn default_direct_provider_slots() -> Vec<ModelSlot> {
    vec![
        ModelSlot {
            id: "gemini-flash-lite".to_string(),
            label: "Gemini 2.5 Flash-Lite".to_string(),
            provider: ProviderId::Gemini,
            model: "gemini-2.5-flash-lite".to_string(),
            enabled: true,
            use_web_search: false,
            supports_vision: true,
            weight: 1.2,
        },
        ModelSlot {
            id: "gemini-flash-search".to_string(),
            label: "Gemini 2.5 Flash + Search".to_string(),
            provider: ProviderId::Gemini,
            model: "gemini-2.5-flash".to_string(),
            enabled: true,
            use_web_search: true,
            supports_vision: true,
            weight: 1.35,
        },
        ModelSlot {
            id: "groq-llama-70b".to_string(),
            label: "Groq Llama 3.3 70B".to_string(),
            provider: ProviderId::Groq,
            model: "llama-3.3-70b-versatile".to_string(),
            enabled: true,
            use_web_search: false,
            supports_vision: false,
            weight: 1.0,
        },
        ModelSlot {
            id: "groq-llama-8b".to_string(),
            label: "Groq Llama 3.1 8B Instant".to_string(),
            provider: ProviderId::Groq,
            model: "llama-3.1-8b-instant".to_string(),
            enabled: false,
            use_web_search: false,
            supports_vision: false,
            weight: 0.9,
        },
        ModelSlot {
            id: "custom-openai".to_string(),
            label: "Custom".to_string(),
            provider: ProviderId::Custom,
            model: String::new(),
            enabled: true,
            use_web_search: false,
            supports_vision: false,
            weight: 1.0,
        },
    ]
}

pub fn default_model_slots() -> Vec<ModelSlot> {
    let mut slots = default_direct_provider_slots();
    slots.extend(default_openrouter_free_slots());
    slots
}

fn migrate_config(cfg: &mut AppConfig) {
    cfg.model_slots
        .retain(|s| s.provider != ProviderId::Legacy && s.model != "openrouter/free");

    if cfg.openrouter_catalog_version < 5 {
        let kept_custom: Vec<ModelSlot> = cfg
            .model_slots
            .iter()
            .filter(|s| s.provider == ProviderId::OpenRouter && is_custom_openrouter_slot(&s.id))
            .cloned()
            .collect();
        cfg.model_slots
            .retain(|s| s.provider != ProviderId::OpenRouter);
        for d in default_openrouter_free_slots() {
            if !kept_custom
                .iter()
                .any(|c| c.model.eq_ignore_ascii_case(&d.model))
            {
                cfg.model_slots.push(d);
            }
        }
        cfg.model_slots.extend(kept_custom);
    }

    // Rename legacy direct preset ids while preserving user toggles.
    let old_gemini_enabled = cfg
        .model_slots
        .iter()
        .find(|s| s.id == "gemini-search")
        .map(|s| s.enabled);
    let old_groq_enabled = cfg
        .model_slots
        .iter()
        .find(|s| s.id == "groq-fast")
        .map(|s| s.enabled);
    cfg.model_slots
        .retain(|s| s.id != "gemini-search" && s.id != "groq-fast");

    for mut preset in default_direct_provider_slots() {
        if let Some(existing) = cfg.model_slots.iter().find(|s| s.id == preset.id) {
            let _ = existing;
            continue;
        }
        if preset.id == "gemini-flash-search" {
            if let Some(en) = old_gemini_enabled {
                preset.enabled = en;
            }
        } else if preset.id == "groq-llama-70b" {
            if let Some(en) = old_groq_enabled {
                preset.enabled = en;
            }
        }
        cfg.model_slots.push(preset);
    }

    cfg.sync_custom_slot();
    cfg.openrouter_catalog_version = CURRENT_OPENROUTER_CATALOG_VERSION;
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        app_support_dir().join("config.json")
    }

    pub fn sync_custom_slot(&mut self) {
        let label = self.custom_provider.display_label();
        let model = self.custom_provider.model.trim().to_string();
        let supports_vision = self.custom_provider.supports_vision;
        if let Some(slot) = self
            .model_slots
            .iter_mut()
            .find(|s| s.provider == ProviderId::Custom)
        {
            slot.label = label;
            slot.model = model;
            slot.supports_vision = supports_vision;
        } else {
            self.model_slots.push(ModelSlot {
                id: "custom-openai".to_string(),
                label,
                provider: ProviderId::Custom,
                model,
                enabled: true,
                use_web_search: false,
                supports_vision,
                weight: 1.0,
            });
        }
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path())
    }

    pub fn load_from(path: &PathBuf) -> Self {
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&content).unwrap_or_default();
        migrate_config(&mut cfg);
        cfg
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &PathBuf) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config dir {}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)
            .with_context(|| format!("failed to write config file {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_through_json() {
        let cfg = AppConfig {
            source_mode: SourceMode::Webcam,
            selected_region: Some(RegionRect {
                monitor_id: Some(1),
                x: 100,
                y: 200,
                width: 640,
                height: 480,
            }),
            ocr_mode: OcrMode::Accurate,
            ui_language: UiLanguage::En,
            vision_mode: true,
            always_on_top: false,
            openrouter_catalog_version: CURRENT_OPENROUTER_CATALOG_VERSION,
            proxy_url: Some("http://127.0.0.1:2080".to_string()),
            ..Default::default()
        };

        let path = std::env::temp_dir().join(format!(
            "quizbreaker-cfg-test-{}.json",
            std::process::id()
        ));
        cfg.save_to(&path).unwrap();
        let loaded = AppConfig::load_from(&path);
        let _ = fs::remove_file(&path);

        assert_eq!(cfg, loaded);
    }

    #[test]
    fn config_missing_capture_enabled_defaults_true() {
        let json = r#"{ "source_mode": "screen_region" }"#;
        let loaded: AppConfig = serde_json::from_str(json).unwrap();
        assert!(loaded.capture_enabled);
        assert!(loaded.openrouter_free_only);
        assert_eq!(loaded.ui_language, UiLanguage::Ru);
        assert!(!loaded.vision_mode);
        assert!(loaded.proxy_url.is_none());
        assert_eq!(loaded.manual_hotkey, "Cmd+Shift+Space");
    }

    #[test]
    fn default_openrouter_pool_has_three_fast_non_reasoning_free_models() {
        let defaults = default_openrouter_free_slots();
        let models: Vec<_> = defaults.iter().map(|s| s.model.as_str()).collect();
        assert_eq!(
            models,
            vec![
                "nvidia/nemotron-3.5-lightning:free",
                "nvidia/nemotron-3.5-super-vl:free",
                "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free",
            ]
        );
        assert!(defaults.iter().all(|s| s.enabled && is_openrouter_free_model(&s.model)));
    }

    #[test]
    fn migrates_v4_to_v5_and_preserves_custom_paid_slots() {
        let json = r#"{
            "openrouter_catalog_version": 4,
            "model_slots": [
                {
                    "id": "or-free-glm",
                    "label": "Z.ai GLM 5.3",
                    "provider": "open_router",
                    "model": "z-ai/glm-5.3:free",
                    "enabled": true,
                    "use_web_search": false,
                    "supports_vision": false,
                    "weight": 1.0
                },
                {
                    "id": "or-free-router",
                    "label": "OpenRouter Free Router",
                    "provider": "open_router",
                    "model": "openrouter/free",
                    "enabled": true,
                    "use_web_search": false,
                    "supports_vision": true,
                    "weight": 1.0
                },
                {
                    "id": "or-custom-google-gemini-2-5-flash-lite",
                    "label": "Google: Gemini 2.5 Flash-Lite",
                    "provider": "open_router",
                    "model": "google/gemini-2.5-flash-lite",
                    "enabled": true,
                    "use_web_search": false,
                    "supports_vision": true,
                    "weight": 1.15
                }
            ]
        }"#;
        let path = std::env::temp_dir().join(format!(
            "quizbreaker-v4-to-v5-{}.json",
            std::process::id()
        ));
        fs::write(&path, json).unwrap();
        let loaded = AppConfig::load_from(&path);
        let _ = fs::remove_file(&path);

        assert_eq!(
            loaded.openrouter_catalog_version,
            CURRENT_OPENROUTER_CATALOG_VERSION
        );
        let or_models: Vec<_> = loaded
            .model_slots
            .iter()
            .filter(|s| s.provider == ProviderId::OpenRouter)
            .map(|s| s.model.as_str())
            .collect();
        assert_eq!(
            or_models,
            vec![
                "nvidia/nemotron-3.5-lightning:free",
                "nvidia/nemotron-3.5-super-vl:free",
                "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free",
                "google/gemini-2.5-flash-lite",
            ]
        );
    }

    #[test]
    fn v5_preserves_empty_openrouter_pool_after_deleting_all_models() {
        let mut cfg = AppConfig::default();
        cfg.model_slots
            .retain(|s| s.provider != ProviderId::OpenRouter);
        let path = std::env::temp_dir().join(format!(
            "quizbreaker-v5-empty-or-{}.json",
            std::process::id()
        ));
        cfg.save_to(&path).unwrap();
        let loaded = AppConfig::load_from(&path);
        let _ = fs::remove_file(&path);

        assert_eq!(
            loaded
                .model_slots
                .iter()
                .filter(|s| s.provider == ProviderId::OpenRouter)
                .count(),
            0
        );
    }

    #[test]
    fn v5_preserves_custom_enabled_toggles() {
        let mut cfg = AppConfig::default();
        for s in &mut cfg.model_slots {
            if s.provider == ProviderId::OpenRouter {
                s.enabled = s.model == "nvidia/nemotron-3.5-lightning:free";
            }
        }
        let path = std::env::temp_dir().join(format!(
            "quizbreaker-v5-preserve-{}.json",
            std::process::id()
        ));
        cfg.save_to(&path).unwrap();
        let loaded = AppConfig::load_from(&path);
        let _ = fs::remove_file(&path);

        let enabled: Vec<_> = loaded
            .model_slots
            .iter()
            .filter(|s| s.provider == ProviderId::OpenRouter && s.enabled)
            .map(|s| s.model.as_str())
            .collect();
        assert_eq!(enabled, vec!["nvidia/nemotron-3.5-lightning:free"]);
    }

    #[test]
    fn migrates_legacy_providers_and_preserves_custom_openrouter_slots() {
        let json = r#"{
            "openrouter_catalog_version": 3,
            "proxy_url": "http://127.0.0.1:2080",
            "model_slots": [
                {
                    "id": "openai-arbiter",
                    "label": "GPT-4.1 Mini",
                    "provider": "open_ai",
                    "model": "gpt-4.1-mini",
                    "enabled": true,
                    "use_web_search": false,
                    "supports_vision": true,
                    "weight": 1.2
                },
                {
                    "id": "gemini-search",
                    "label": "Gemini 2.5 Flash Search",
                    "provider": "gemini",
                    "model": "gemini-2.5-flash",
                    "enabled": false,
                    "use_web_search": true,
                    "supports_vision": true,
                    "weight": 1.35
                },
                {
                    "id": "or-custom-google-gemini-2-5-flash-lite",
                    "label": "Google: Gemini 2.5 Flash-Lite",
                    "provider": "open_router",
                    "model": "google/gemini-2.5-flash-lite",
                    "enabled": true,
                    "use_web_search": false,
                    "supports_vision": true,
                    "weight": 1.15
                }
            ]
        }"#;
        let path = std::env::temp_dir().join(format!(
            "quizbreaker-legacy-providers-{}.json",
            std::process::id()
        ));
        fs::write(&path, json).unwrap();
        let loaded = AppConfig::load_from(&path);
        let _ = fs::remove_file(&path);

        assert_eq!(loaded.proxy_url.as_deref(), Some("http://127.0.0.1:2080"));
        assert!(!loaded
            .model_slots
            .iter()
            .any(|s| s.provider == ProviderId::Legacy));
        assert!(loaded
            .model_slots
            .iter()
            .any(|s| s.id == "or-custom-google-gemini-2-5-flash-lite" && s.enabled));
        let gemini_search = loaded
            .model_slots
            .iter()
            .find(|s| s.id == "gemini-flash-search")
            .unwrap();
        assert!(!gemini_search.enabled);
        assert!(loaded.model_slots.iter().any(|s| s.id == "gemini-flash-lite"));
        assert!(loaded.model_slots.iter().any(|s| s.id == "groq-llama-70b"));
        assert!(loaded.model_slots.iter().any(|s| s.id == "custom-openai"));
    }

    #[test]
    fn custom_provider_builds_chat_completions_url() {
        let c1 = CustomProviderConfig {
            base_url: "http://127.0.0.1:11434/v1/".to_string(),
            model: "qwen2.5:14b".to_string(),
            supports_vision: false,
        };
        assert!(c1.is_configured());
        assert_eq!(
            c1.chat_completions_url(),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        let c2 = CustomProviderConfig {
            base_url: "https://api.openai.com/v1/chat/completions".to_string(),
            model: "gpt-4.1-mini".to_string(),
            supports_vision: true,
        };
        assert_eq!(
            c2.chat_completions_url(),
            "https://api.openai.com/v1/chat/completions"
        );
    }
}
