use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    #[default]
    ScreenRegion,
    Webcam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionRect {
    pub monitor_id: Option<u32>,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    Ru,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OcrMode {
    #[default]
    Fast,
    Accurate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrBlock {
    pub text: String,
    pub x: f64,
    pub y_top: f64,
    pub width: f64,
    pub height: f64,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ParsedQuestion {
    pub raw_text: String,
    pub question: String,
    pub options: Vec<String>,
    pub blocks: Vec<OcrBlock>,
}

impl ParsedQuestion {
    pub fn option_letter(index: usize) -> &'static str {
        match index {
            0 => "A",
            1 => "B",
            2 => "C",
            3 => "D",
            4 => "E",
            5 => "F",
            _ => "?",
        }
    }

    pub fn letter_to_index(letter: &str) -> Option<usize> {
        match letter.trim().to_ascii_uppercase().as_str() {
            "A" => Some(0),
            "B" => Some(1),
            "C" => Some(2),
            "D" => Some(3),
            "E" => Some(4),
            "F" => Some(5),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.question.trim().is_empty() && self.raw_text.trim().is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    OpenRouter,
    Gemini,
    Groq,
    Custom,
    #[serde(other)]
    Legacy,
}

impl ProviderId {
    pub fn display_name(self) -> &'static str {
        match self {
            ProviderId::OpenRouter => "OpenRouter",
            ProviderId::Gemini => "Gemini",
            ProviderId::Groq => "Groq",
            ProviderId::Custom => "Custom",
            ProviderId::Legacy => "Legacy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSlot {
    pub id: String,
    pub label: String,
    pub provider: ProviderId,
    pub model: String,
    pub enabled: bool,
    pub use_web_search: bool,
    pub supports_vision: bool,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerStatus {
    Pending,
    Streaming,
    Done,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelAnswer {
    pub slot_id: String,
    pub label: String,
    pub raw_text: String,
    pub normalized_choice: Option<String>,
    pub latency_ms: u64,
    pub ttft_ms: Option<u64>,
    pub status: AnswerStatus,
}

impl ModelAnswer {
    pub fn pending(slot: &ModelSlot) -> Self {
        Self {
            slot_id: slot.id.clone(),
            label: slot.label.clone(),
            raw_text: String::new(),
            normalized_choice: None,
            latency_ms: 0,
            ttft_ms: None,
            status: AnswerStatus::Pending,
        }
    }
}
