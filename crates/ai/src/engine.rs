use crate::parse::parse_answer;
use crate::providers::{
    build_http_client_with_proxy, stream_gemini, stream_openai_compatible, warm_up_connections,
    OpenAiCompatRequest,
};
use anyhow::{anyhow, Result};
use async_channel::Sender;
use reqwest::Client;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use trivia_auth::Secrets;
use trivia_core::{
    AnswerStatus, AppConfig, ModelAnswer, ModelSlot, ParsedQuestion, ProviderId,
};

#[derive(Debug, Clone)]
pub struct SolveRequest {
    pub parsed: ParsedQuestion,
    pub image_jpeg_base64: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SolveUpdate {
    Started {
        slots: Vec<ModelSlot>,
    },
    SlotUpdated(ModelAnswer),
    Finished {
        answers: Vec<ModelAnswer>,
        first_answer_ms: Option<u64>,
        elapsed_ms: u64,
    },
}

struct AbortOnDrop(Vec<tokio::task::AbortHandle>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        for h in &self.0 {
            h.abort();
        }
    }
}

#[derive(Clone)]
pub struct TriviaEngine {
    client: Arc<std::sync::RwLock<Client>>,
}

impl TriviaEngine {
    pub fn new() -> Result<Self> {
        Self::with_proxy(None)
    }

    pub fn with_proxy(proxy_url: Option<&str>) -> Result<Self> {
        Ok(Self {
            client: Arc::new(std::sync::RwLock::new(build_http_client_with_proxy(
                proxy_url,
            )?)),
        })
    }

    pub fn set_proxy(&self, proxy_url: Option<&str>) -> Result<()> {
        let new_client = build_http_client_with_proxy(proxy_url)?;
        *self.client.write().unwrap() = new_client;
        Ok(())
    }

    pub fn client(&self) -> Client {
        self.client.read().unwrap().clone()
    }

    pub async fn warm_up(&self, config: &AppConfig, secrets: &Secrets) {
        let client = self.client();
        warm_up_connections(&client, config, secrets).await;
    }

    /// Selects enabled model slots backed by available credentials.
    pub fn active_slots(config: &AppConfig, secrets: &Secrets) -> Vec<ModelSlot> {
        let has_groq = secrets.get(ProviderId::Groq).is_some();
        let has_gemini = secrets.get(ProviderId::Gemini).is_some();
        let has_or = secrets.get(ProviderId::OpenRouter).is_some();
        let has_custom = config.custom_provider.is_configured();

        config
            .model_slots
            .iter()
            .filter(|slot| {
                if !slot.enabled {
                    return false;
                }
                if config.vision_mode && !slot.supports_vision {
                    return false;
                }
                match slot.provider {
                    ProviderId::Groq => has_groq,
                    ProviderId::Gemini => has_gemini,
                    ProviderId::Custom => has_custom,
                    ProviderId::OpenRouter => has_or && slot.model != "openrouter/free",
                    ProviderId::Legacy => false,
                }
            })
            .cloned()
            .collect()
    }

    pub async fn solve(
        &self,
        config: &AppConfig,
        secrets: &Secrets,
        req: SolveRequest,
        tx: Sender<SolveUpdate>,
    ) {
        let slots = Self::active_slots(config, secrets);
        let _ = tx.send(SolveUpdate::Started { slots: slots.clone() }).await;

        let started = Instant::now();
        let initial_answers: Vec<ModelAnswer> = slots.iter().map(ModelAnswer::pending).collect();

        if slots.is_empty() {
            let _ = tx
                .send(SolveUpdate::Finished {
                    answers: initial_answers,
                    first_answer_ms: None,
                    elapsed_ms: 0,
                })
                .await;
            return;
        }

        let state = Arc::new(Mutex::new(initial_answers));
        let mut handles = Vec::with_capacity(slots.len());
        let mut abort_handles = Vec::with_capacity(slots.len());
        let base_client = self.client();
        let custom_cfg = config.custom_provider.clone();
        let mut or_free_idx: u64 = 0;

        for (idx, slot) in slots.iter().cloned().enumerate() {
            let client = base_client.clone();
            let secrets = secrets.clone();
            let parsed = req.parsed.clone();
            let image_b64 = req.image_jpeg_base64.clone();
            let state = Arc::clone(&state);
            let tx = tx.clone();
            let custom_c = custom_cfg.clone();
            let is_or_free = slot.provider == ProviderId::OpenRouter
                && trivia_core::is_openrouter_free_model(&slot.model);
            let stagger_ms = if is_or_free {
                let delay = or_free_idx * 180;
                or_free_idx += 1;
                delay
            } else {
                0
            };

            let jh = tokio::spawn(async move {
                if stagger_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(stagger_ms)).await;
                }
                let slot_started = Instant::now();
                let mut ttft_ms: Option<u64> = None;
                let slot_image = if slot.supports_vision {
                    image_b64.as_deref()
                } else {
                    None
                };

                let mut update_partial = |text: &str| {
                    if ttft_ms.is_none() && !text.trim().is_empty() {
                        ttft_ms = Some(slot_started.elapsed().as_millis() as u64);
                    }
                    let choice = parse_answer(text);
                    let latency = slot_started.elapsed().as_millis() as u64;
                    let updated = ModelAnswer {
                        slot_id: slot.id.clone(),
                        label: slot.label.clone(),
                        raw_text: text.to_string(),
                        normalized_choice: choice,
                        latency_ms: latency,
                        ttft_ms,
                        status: AnswerStatus::Streaming,
                    };

                    {
                        let mut guard = state.lock().unwrap();
                        guard[idx] = updated.clone();
                    }
                    let _ = tx.try_send(SolveUpdate::SlotUpdated(updated));
                };

                let result = match slot.provider {
                    ProviderId::OpenRouter => {
                        let key = secrets.get(ProviderId::OpenRouter);
                        stream_openai_compatible(
                            &client,
                            OpenAiCompatRequest {
                                url: "https://openrouter.ai/api/v1/chat/completions",
                                api_key: key,
                                model: &slot.model,
                                parsed: &parsed,
                                search_context: None,
                                image_jpeg_base64: slot_image,
                                extra_headers: &[("X-Title", "QuizBreaker")],
                                disable_reasoning: true,
                            },
                            &mut update_partial,
                        )
                        .await
                    }
                    ProviderId::Groq => {
                        let key = secrets.get(ProviderId::Groq);
                        stream_openai_compatible(
                            &client,
                            OpenAiCompatRequest {
                                url: "https://api.groq.com/openai/v1/chat/completions",
                                api_key: key,
                                model: &slot.model,
                                parsed: &parsed,
                                search_context: None,
                                image_jpeg_base64: None,
                                extra_headers: &[],
                                disable_reasoning: false,
                            },
                            &mut update_partial,
                        )
                        .await
                    }
                    ProviderId::Gemini => {
                        let key = secrets.get(ProviderId::Gemini).unwrap_or_default();
                        stream_gemini(
                            &client,
                            key,
                            &slot,
                            &parsed,
                            slot_image,
                            &mut update_partial,
                        )
                        .await
                    }
                    ProviderId::Custom => {
                        let url = custom_c.chat_completions_url();
                        let key = secrets.get(ProviderId::Custom);
                        let img = if custom_c.supports_vision {
                            image_b64.as_deref()
                        } else {
                            None
                        };
                        stream_openai_compatible(
                            &client,
                            OpenAiCompatRequest {
                                url: &url,
                                api_key: key,
                                model: custom_c.model.trim(),
                                parsed: &parsed,
                                search_context: None,
                                image_jpeg_base64: img,
                                extra_headers: &[],
                                disable_reasoning: false,
                            },
                            &mut update_partial,
                        )
                        .await
                    }
                    ProviderId::Legacy => Err(anyhow!("Unsupported legacy provider")),
                };

                let latency_ms = slot_started.elapsed().as_millis() as u64;
                let final_answer = match result {
                    Ok(raw_text) => match parse_answer(&raw_text) {
                        Some(choice) => ModelAnswer {
                            slot_id: slot.id.clone(),
                            label: slot.label.clone(),
                            raw_text,
                            normalized_choice: Some(choice),
                            latency_ms,
                            ttft_ms: ttft_ms.or(Some(latency_ms)),
                            status: AnswerStatus::Done,
                        },
                        None => {
                            let err_msg = if raw_text.trim().is_empty() {
                                "Empty response from model".to_string()
                            } else if raw_text.to_ascii_lowercase().contains("<think") {
                                "Model stopped mid-thought without a final answer".to_string()
                            } else {
                                let preview: String = raw_text.trim().chars().take(80).collect();
                                format!("Unparseable response: {preview}")
                            };
                            ModelAnswer {
                                slot_id: slot.id.clone(),
                                label: slot.label.clone(),
                                raw_text,
                                normalized_choice: None,
                                latency_ms,
                                ttft_ms,
                                status: AnswerStatus::Error(err_msg),
                            }
                        }
                    },
                    Err(err) => ModelAnswer {
                        slot_id: slot.id.clone(),
                        label: slot.label.clone(),
                        raw_text: String::new(),
                        normalized_choice: None,
                        latency_ms,
                        ttft_ms,
                        status: AnswerStatus::Error(format!("{err:#}")),
                    },
                };

                {
                    let mut guard = state.lock().unwrap();
                    guard[idx] = final_answer.clone();
                }
                let _ = tx.send(SolveUpdate::SlotUpdated(final_answer)).await;
            });
            abort_handles.push(jh.abort_handle());
            handles.push(jh);
        }

        let _abort_guard = AbortOnDrop(abort_handles);
        for h in handles {
            let _ = h.await;
        }
        drop(_abort_guard);

        let final_answers = state.lock().unwrap().clone();
        let first_answer_ms = final_answers
            .iter()
            .filter(|a| a.normalized_choice.is_some())
            .filter_map(|a| a.ttft_ms.or(Some(a.latency_ms)).filter(|&t| t > 0))
            .min();
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let _ = tx
            .send(SolveUpdate::Finished {
                answers: final_answers,
                first_answer_ms,
                elapsed_ms,
            })
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_picked_openrouter_models_and_excludes_free_router() {
        let mut cfg = AppConfig::default();
        cfg.model_slots.push(ModelSlot {
            id: "or-router".to_string(),
            label: "Router".to_string(),
            provider: ProviderId::OpenRouter,
            model: "openrouter/free".to_string(),
            enabled: true,
            use_web_search: false,
            supports_vision: true,
            weight: 1.0,
        });
        cfg.model_slots.push(trivia_core::make_custom_openrouter_slot(
            "google/gemini-2.5-flash-lite",
            Some("Gemini 2.5 Flash-Lite".to_string()),
            true,
        ));
        let secrets = Secrets {
            openrouter: Some("sk-or-test".to_string()),
            ..Default::default()
        };

        let active = TriviaEngine::active_slots(&cfg, &secrets);
        assert!(active.iter().all(|s| s.provider == ProviderId::OpenRouter));
        assert!(!active.iter().any(|s| s.model == "openrouter/free"));
        assert!(active
            .iter()
            .any(|s| s.model == "google/gemini-2.5-flash-lite"));
    }

    #[test]
    fn activates_gemini_groq_and_keyless_custom_provider() {
        let mut cfg = AppConfig::default();
        cfg.custom_provider.base_url = "http://127.0.0.1:11434/v1".to_string();
        cfg.custom_provider.model = "qwen2.5:14b".to_string();
        cfg.sync_custom_slot();
        let secrets = Secrets {
            gemini: Some("AIza-test".to_string()),
            groq: Some("gsk-test".to_string()),
            ..Default::default()
        };
        let active = TriviaEngine::active_slots(&cfg, &secrets);
        assert!(active.iter().any(|s| s.provider == ProviderId::Gemini));
        assert!(active.iter().any(|s| s.provider == ProviderId::Groq));
        assert!(active.iter().any(|s| s.provider == ProviderId::Custom));
        assert!(!active.iter().any(|s| s.provider == ProviderId::OpenRouter));
    }

    #[test]
    fn vision_mode_filters_out_non_vision_slots_and_restores_when_off() {
        let mut cfg = AppConfig {
            vision_mode: false,
            ..Default::default()
        };
        let secrets = Secrets {
            openrouter: Some("sk-or-test".to_string()),
            ..Default::default()
        };

        let all_active = TriviaEngine::active_slots(&cfg, &secrets);
        assert!(all_active.iter().any(|s| !s.supports_vision));
        assert!(all_active.iter().any(|s| s.supports_vision));

        cfg.vision_mode = true;
        let vision_only = TriviaEngine::active_slots(&cfg, &secrets);
        assert!(!vision_only.is_empty());
        assert!(vision_only.iter().all(|s| s.supports_vision));
        assert!(vision_only.len() < all_active.len());

        cfg.vision_mode = false;
        let restored = TriviaEngine::active_slots(&cfg, &secrets);
        assert_eq!(restored.len(), all_active.len());
    }
}
