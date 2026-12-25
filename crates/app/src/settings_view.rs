use crate::hotkey::{self, HotkeyController, PRESET_HOTKEYS};
use crate::i18n;
use crate::runtime::{self, AppRuntime};
use crate::theme;
use crate::MAIN_WINDOW_TITLE;
use async_channel::Sender;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{IconName, IndexPath, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, rgb, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use trivia_auth::Secrets;
use trivia_core::{
    is_openrouter_free_model, make_custom_openrouter_slot, AppConfig, ModelSlot, ProviderId,
    UiLanguage,
};

enum ProbeState {
    Testing,
    Ok { ms: u64, mandatory_reasoning: bool },
    Err(SharedString),
}

pub enum SettingsEvent {
    Close,
    Updated {
        config: Box<AppConfig>,
        secrets: Box<Secrets>,
    },
}

const PROVIDER_TABS: [ProviderId; 4] = [
    ProviderId::OpenRouter,
    ProviderId::Gemini,
    ProviderId::Groq,
    ProviderId::Custom,
];

pub struct SettingsView {
    rt: Arc<AppRuntime>,
    config: AppConfig,
    secrets: Secrets,
    on_event: Sender<SettingsEvent>,

    selected_provider: ProviderId,
    openrouter_input: Entity<InputState>,
    gemini_input: Entity<InputState>,
    groq_input: Entity<InputState>,
    custom_url_input: Entity<InputState>,
    custom_model_input: Entity<InputState>,
    custom_key_input: Entity<InputState>,
    catalog_search_input: Entity<InputState>,
    proxy_input: Entity<InputState>,
    language_select: Entity<SelectState<SearchableVec<&'static str>>>,
    _subs: Vec<Subscription>,

    catalog: Vec<trivia_ai::OpenRouterCatalogEntry>,
    catalog_query: String,
    catalog_free_only: bool,
    catalog_error: Option<SharedString>,

    hotkey_error: Option<SharedString>,
    status_note: Option<(SharedString, bool)>,
    refreshing_models: bool,
    probe_generation: u64,
    probe_results: HashMap<String, ProbeState>,
    focus_handle: FocusHandle,
}

impl SettingsView {
    pub fn new(
        rt: Arc<AppRuntime>,
        mut config: AppConfig,
        secrets: Secrets,
        on_event: Sender<SettingsEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        config.sync_custom_slot();
        let t = i18n::strings(config.ui_language);

        let selected_provider = PROVIDER_TABS
            .into_iter()
            .find(|&p| Self::provider_configured(&config, &secrets, p))
            .unwrap_or(ProviderId::OpenRouter);

        let or_init = secrets.openrouter.clone().unwrap_or_default();
        let openrouter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("sk-or-v1-...")
                .default_value(or_init)
                .masked(true)
        });
        let gemini_init = secrets.gemini.clone().unwrap_or_default();
        let gemini_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("AIza...")
                .default_value(gemini_init)
                .masked(true)
        });
        let groq_init = secrets.groq.clone().unwrap_or_default();
        let groq_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("gsk_...")
                .default_value(groq_init)
                .masked(true)
        });
        let custom_url_init = config.custom_provider.base_url.clone();
        let custom_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.custom_url_placeholder)
                .default_value(custom_url_init)
        });
        let custom_model_init = config.custom_provider.model.clone();
        let custom_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.custom_model_placeholder)
                .default_value(custom_model_init)
        });
        let custom_key_init = secrets.custom.clone().unwrap_or_default();
        let custom_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("sk-...")
                .default_value(custom_key_init)
                .masked(true)
        });
        let catalog_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.search_or_placeholder));
        let initial_proxy = config.proxy_url.clone().unwrap_or_default();
        let proxy_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.proxy_placeholder)
                .default_value(initial_proxy)
        });

        let initial_lang_idx = match config.ui_language {
            UiLanguage::Ru => 0,
            UiLanguage::En => 1,
        };
        let language_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(vec![t.lang_ru, t.lang_en]),
                Some(IndexPath::new(initial_lang_idx)),
                window,
                cx,
            )
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(
            &openrouter_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_secret(ProviderId::OpenRouter, false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.save_secret(ProviderId::OpenRouter, true, cx)
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &gemini_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_secret(ProviderId::Gemini, false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.save_secret(ProviderId::Gemini, true, cx)
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &groq_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_secret(ProviderId::Groq, false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.save_secret(ProviderId::Groq, true, cx)
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &custom_key_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_secret(ProviderId::Custom, false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.save_secret(ProviderId::Custom, true, cx)
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &custom_url_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_custom_config(false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.save_custom_config(true, cx)
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &custom_model_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_custom_config(false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.save_custom_config(true, cx)
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &catalog_search_input,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.catalog_query = this.catalog_search_input.read(cx).value().to_string();
                    if this.catalog.is_empty() && !this.refreshing_models {
                        this.refresh_openrouter_catalog(window, cx, true);
                    }
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe(
            &proxy_input,
            |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => this.save_proxy(false, cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => this.save_proxy(true, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe(
            &language_select,
            |this: &mut Self, _, ev: &SelectEvent<SearchableVec<&'static str>>, cx| {
                if let SelectEvent::Confirm(Some(val)) = ev {
                    let lang = if *val == i18n::strings(UiLanguage::En).lang_en {
                        UiLanguage::En
                    } else {
                        UiLanguage::Ru
                    };
                    this.set_language(lang, cx);
                }
            },
        ));

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let catalog = trivia_ai::cached_openrouter_catalog();
        let mut view = Self {
            rt,
            config,
            secrets,
            on_event,
            selected_provider,
            openrouter_input,
            gemini_input,
            groq_input,
            custom_url_input,
            custom_model_input,
            custom_key_input,
            catalog_search_input,
            proxy_input,
            language_select,
            _subs: subs,
            catalog,
            catalog_query: String::new(),
            catalog_free_only: false,
            catalog_error: None,
            hotkey_error: None,
            status_note: None,
            refreshing_models: false,
            probe_generation: 0,
            probe_results: HashMap::new(),
            focus_handle,
        };

        let (_, show_or, _) = view.visible_models();
        if view.catalog.is_empty() && show_or {
            view.refresh_openrouter_catalog(window, cx, true);
        }
        view
    }

    fn provider_configured(config: &AppConfig, secrets: &Secrets, provider: ProviderId) -> bool {
        match provider {
            ProviderId::OpenRouter => secrets.get(ProviderId::OpenRouter).is_some(),
            ProviderId::Gemini => secrets.get(ProviderId::Gemini).is_some(),
            ProviderId::Groq => secrets.get(ProviderId::Groq).is_some(),
            ProviderId::Custom => config.custom_provider.is_configured(),
            ProviderId::Legacy => false,
        }
    }

    fn visible_models(&self) -> (Vec<ModelSlot>, bool, usize) {
        let has_or = self.secrets.get(ProviderId::OpenRouter).is_some();
        let has_gemini = self.secrets.get(ProviderId::Gemini).is_some();
        let has_groq = self.secrets.get(ProviderId::Groq).is_some();
        let has_custom = self.config.custom_provider.is_configured();
        let show_or = has_or || (!has_gemini && !has_groq && !has_custom);

        let mut provider_set: HashSet<ProviderId> = HashSet::new();
        let slots: Vec<ModelSlot> = self
            .config
            .model_slots
            .iter()
            .filter(|s| match s.provider {
                ProviderId::OpenRouter => show_or && s.model != "openrouter/free",
                ProviderId::Gemini => has_gemini,
                ProviderId::Groq => has_groq,
                ProviderId::Custom => has_custom,
                ProviderId::Legacy => false,
            })
            .cloned()
            .collect();

        for s in &slots {
            provider_set.insert(s.provider);
        }
        (slots, show_or, provider_set.len())
    }

    fn emit_updated(&self) {
        let _ = self.on_event.try_send(SettingsEvent::Updated {
            config: Box::new(self.config.clone()),
            secrets: Box::new(self.secrets.clone()),
        });
    }

    fn apply_hotkey(&mut self, spec: &str, cx: &mut Context<Self>) {
        match cx.global_mut::<HotkeyController>().rebind(spec) {
            Ok(()) => {
                self.config.manual_hotkey = spec.to_string();
                let _ = self.config.save();
                self.hotkey_error = None;
                self.status_note = Some((
                    i18n::hotkey_updated(
                        self.config.ui_language,
                        &hotkey::format_hotkey_display(spec),
                    )
                    .into(),
                    false,
                ));
                self.emit_updated();
            }
            Err(e) => {
                self.hotkey_error =
                    Some(i18n::hotkey_error(self.config.ui_language, &e).into());
            }
        }
        cx.notify();
    }

    fn set_language(&mut self, lang: UiLanguage, cx: &mut Context<Self>) {
        if self.config.ui_language == lang {
            return;
        }
        self.config.ui_language = lang;
        let _ = self.config.save();
        self.status_note = None;
        crate::set_app_menu(lang, cx);
        self.emit_updated();
        cx.notify();
    }

    fn save_secret(&mut self, provider: ProviderId, warm_up: bool, cx: &mut Context<Self>) {
        let raw = match provider {
            ProviderId::OpenRouter => self.openrouter_input.read(cx).value().to_string(),
            ProviderId::Gemini => self.gemini_input.read(cx).value().to_string(),
            ProviderId::Groq => self.groq_input.read(cx).value().to_string(),
            ProviderId::Custom => self.custom_key_input.read(cx).value().to_string(),
            ProviderId::Legacy => return,
        };
        let trimmed = raw.trim().to_string();
        let new_val = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        let slot_mut = match provider {
            ProviderId::OpenRouter => &mut self.secrets.openrouter,
            ProviderId::Gemini => &mut self.secrets.gemini,
            ProviderId::Groq => &mut self.secrets.groq,
            ProviderId::Custom => &mut self.secrets.custom,
            ProviderId::Legacy => return,
        };
        if *slot_mut == new_val {
            if warm_up && new_val.is_some() {
                self.rt.warm_up(self.config.clone(), self.secrets.clone());
            }
            return;
        }
        let pasted_complete = new_val.as_deref().is_some_and(|k| k.len() >= 20);
        *slot_mut = new_val;
        let t = i18n::strings(self.config.ui_language);

        match self.secrets.save() {
            Ok(()) => {
                self.status_note = Some((t.saved.into(), false));
                self.emit_updated();
                if warm_up || pasted_complete {
                    self.rt.warm_up(self.config.clone(), self.secrets.clone());
                }
            }
            Err(e) => {
                self.status_note =
                    Some((i18n::save_error(self.config.ui_language, &e).into(), true));
            }
        }
        cx.notify();
    }

    fn save_custom_config(&mut self, warm_up: bool, cx: &mut Context<Self>) {
        let base_url = self.custom_url_input.read(cx).value().trim().to_string();
        let model = self.custom_model_input.read(cx).value().trim().to_string();
        let changed = self.config.custom_provider.base_url != base_url
            || self.config.custom_provider.model != model;
        if !changed {
            if warm_up && self.config.custom_provider.is_configured() {
                self.rt.warm_up(self.config.clone(), self.secrets.clone());
            }
            return;
        }
        self.config.custom_provider.base_url = base_url;
        self.config.custom_provider.model = model;
        self.config.sync_custom_slot();
        let t = i18n::strings(self.config.ui_language);
        match self.config.save() {
            Ok(()) => {
                self.status_note = Some((t.saved.into(), false));
                self.emit_updated();
                if warm_up && self.config.custom_provider.is_configured() {
                    self.rt.warm_up(self.config.clone(), self.secrets.clone());
                }
            }
            Err(e) => {
                self.status_note =
                    Some((i18n::save_error(self.config.ui_language, &e).into(), true));
            }
        }
        cx.notify();
    }

    fn save_proxy(&mut self, warm_up: bool, cx: &mut Context<Self>) {
        let raw = self.proxy_input.read(cx).value().trim().to_string();
        let new_proxy = if raw.is_empty() { None } else { Some(raw) };
        let t = i18n::strings(self.config.ui_language);

        match self.rt.engine.set_proxy(new_proxy.as_deref()) {
            Ok(()) => {
                let changed = self.config.proxy_url != new_proxy;
                if changed {
                    self.config.proxy_url = new_proxy;
                    match self.config.save() {
                        Ok(()) => {
                            self.status_note = Some((t.saved.into(), false));
                            self.emit_updated();
                        }
                        Err(e) => {
                            self.status_note = Some((
                                i18n::save_error(self.config.ui_language, &e).into(),
                                true,
                            ));
                        }
                    }
                } else {
                    self.status_note = None;
                }
                if warm_up
                    && (self.secrets.has_any_llm() || self.config.custom_provider.is_configured())
                {
                    self.rt.warm_up(self.config.clone(), self.secrets.clone());
                }
            }
            Err(_) => {
                self.status_note = Some((t.proxy_invalid.into(), true));
            }
        }
        cx.notify();
    }

    fn toggle_catalog_model(
        &mut self,
        entry: &trivia_ai::OpenRouterCatalogEntry,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if checked {
            if let Some(existing) = self
                .config
                .model_slots
                .iter_mut()
                .find(|s| {
                    s.provider == ProviderId::OpenRouter && s.model.eq_ignore_ascii_case(&entry.id)
                })
            {
                existing.enabled = true;
            } else {
                self.config
                    .model_slots
                    .push(make_custom_openrouter_slot(
                        &entry.id,
                        Some(entry.label.clone()),
                        entry.supports_vision,
                    ));
            }
        } else {
            let mut removed_ids = Vec::new();
            self.config.model_slots.retain(|s| {
                let remove = s.provider == ProviderId::OpenRouter
                    && s.model.eq_ignore_ascii_case(&entry.id);
                if remove {
                    removed_ids.push(s.id.clone());
                }
                !remove
            });
            for id in removed_ids {
                self.probe_results.remove(&id);
            }
        }

        if let Err(e) = self.config.save() {
            self.status_note =
                Some((i18n::save_error(self.config.ui_language, &e).into(), true));
        } else {
            self.emit_updated();
        }
        cx.notify();
    }

    fn refresh_openrouter_catalog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        silent: bool,
    ) {
        if self.refreshing_models {
            return;
        }
        self.refreshing_models = true;
        self.catalog_error = None;
        cx.notify();

        let client = self.rt.engine.client();
        let (tx, rx) =
            async_channel::bounded::<anyhow::Result<Vec<trivia_ai::OpenRouterCatalogEntry>>>(1);
        self.rt.rt.spawn(async move {
            let res = trivia_ai::fetch_openrouter_catalog(&client).await;
            let _ = tx.send(res).await;
        });

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(res) = rx.recv().await else {
                return;
            };
            let _ = view.update_in(cx, |this, _, cx| {
                this.refreshing_models = false;
                let lang = this.config.ui_language;
                match res {
                    Ok(entries) if !entries.is_empty() => {
                        let meta_map: HashMap<&str, (&str, bool)> = entries
                            .iter()
                            .map(|e| (e.id.as_str(), (e.label.as_str(), e.supports_vision)))
                            .collect();
                        let mut changed = false;
                        for slot in &mut this.config.model_slots {
                            if slot.provider == ProviderId::OpenRouter {
                                if let Some(&(label, vision)) = meta_map.get(slot.model.as_str()) {
                                    if slot.label != label || slot.supports_vision != vision {
                                        slot.label = label.to_string();
                                        slot.supports_vision = vision;
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            let _ = this.config.save();
                            this.emit_updated();
                        }
                        let total = entries.len();
                        let free_count = entries.iter().filter(|e| e.is_free).count();
                        this.catalog = entries;
                        this.catalog_error = None;
                        if !silent {
                            this.status_note = Some((
                                i18n::catalog_refreshed(lang, total, free_count).into(),
                                false,
                            ));
                        }
                    }
                    Ok(_) => {
                        let msg: SharedString =
                            i18n::models_refresh_error(lang, &"empty catalog").into();
                        this.catalog_error = Some(msg.clone());
                        if !silent {
                            this.status_note = Some((msg, true));
                        }
                    }
                    Err(e) => {
                        let msg: SharedString = i18n::models_refresh_error(lang, &e).into();
                        this.catalog_error = Some(msg.clone());
                        if !silent {
                            this.status_note = Some((msg, true));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn probe_all_visible_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (visible, _, _) = self.visible_models();
        let targets: Vec<ModelSlot> = visible
            .into_iter()
            .filter(|s| Self::provider_configured(&self.config, &self.secrets, s.provider))
            .collect();
        if targets.is_empty() {
            let t = i18n::strings(self.config.ui_language);
            self.status_note = Some((t.enter_provider_key_first.into(), true));
            cx.notify();
            return;
        }

        self.probe_generation = self.probe_generation.wrapping_add(1);
        let gen = self.probe_generation;
        for slot in &targets {
            self.probe_results
                .insert(slot.id.clone(), ProbeState::Testing);
        }
        cx.notify();

        let (tx, rx) =
            async_channel::unbounded::<(String, anyhow::Result<trivia_ai::ProbeOutcome>)>();
        let client = self.rt.engine.client();
        let cfg = self.config.clone();
        let secrets = self.secrets.clone();
        let mut or_free_idx: u64 = 0;

        for slot in targets {
            let delay_ms = if slot.provider == ProviderId::OpenRouter
                && is_openrouter_free_model(&slot.model)
            {
                let d = or_free_idx * 250;
                or_free_idx += 1;
                d
            } else {
                0
            };
            let client = client.clone();
            let cfg = cfg.clone();
            let secrets = secrets.clone();
            let tx = tx.clone();
            self.rt.rt.spawn(async move {
                if delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                }
                let res = trivia_ai::probe_model_slot(&client, &slot, &cfg, &secrets).await;
                let _ = tx.send((slot.id, res)).await;
            });
        }
        drop(tx);

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            while let Ok((slot_id, res)) = rx.recv().await {
                let alive = view.update_in(cx, |this, _, cx| {
                    if this.probe_generation != gen {
                        return;
                    }
                    let state = match res {
                        Ok(out) => ProbeState::Ok {
                            ms: out.latency_ms,
                            mandatory_reasoning: out.mandatory_reasoning,
                        },
                        Err(e) => {
                            let msg: String = format!("{e:#}").chars().take(24).collect();
                            ProbeState::Err(msg.into())
                        }
                    };
                    this.probe_results.insert(slot_id, state);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::strings(self.config.ui_language);
        let current_hk_display = hotkey::format_hotkey_display(&self.config.manual_hotkey);
        let current_hk_spec = self.config.manual_hotkey.clone();

        let (visible_models, show_or, visible_provider_count) = self.visible_models();
        let models_total = visible_models.len();
        let models_enabled = visible_models.iter().filter(|s| s.enabled).count();
        let refreshing = self.refreshing_models;
        let any_testing = self
            .probe_results
            .values()
            .any(|p| matches!(p, ProbeState::Testing));

        let show_catalog_results =
            show_or && (!self.catalog_query.trim().is_empty() || self.catalog_free_only);
        let catalog_matches = if show_catalog_results {
            trivia_ai::search_openrouter_catalog(
                &self.catalog,
                &self.catalog_query,
                self.catalog_free_only,
                10,
            )
        } else {
            Vec::new()
        };
        let selected_or_models: HashSet<String> = self
            .config
            .model_slots
            .iter()
            .filter(|s| s.provider == ProviderId::OpenRouter)
            .map(|s| s.model.to_lowercase())
            .collect();

        let selected_provider = self.selected_provider;
        let provider_fields = match selected_provider {
            ProviderId::OpenRouter | ProviderId::Gemini | ProviderId::Groq => {
                let (input, has_key) = match selected_provider {
                    ProviderId::OpenRouter => (
                        &self.openrouter_input,
                        self.secrets.get(ProviderId::OpenRouter).is_some(),
                    ),
                    ProviderId::Gemini => (
                        &self.gemini_input,
                        self.secrets.get(ProviderId::Gemini).is_some(),
                    ),
                    _ => (
                        &self.groq_input,
                        self.secrets.get(ProviderId::Groq).is_some(),
                    ),
                };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(76.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .child(t.api_key_label),
                    )
                    .child(div().flex_1().child(Input::new(input).mask_toggle()))
                    .when(has_key, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(theme::SUCCESS_BG))
                                .border_1()
                                .border_color(rgb(theme::SUCCESS_BORDER))
                                .text_color(rgb(theme::SUCCESS_TEXT))
                                .text_xs()
                                .child(t.key_set),
                        )
                    })
                    .into_any_element()
            }
            ProviderId::Custom | ProviderId::Legacy => div()
                .v_flex()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(76.0))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .child(t.base_url_label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.custom_url_input).small()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(76.0))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .child(t.model_id_label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.custom_model_input).small()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(76.0))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .child(t.api_key_optional_label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.custom_key_input).small().mask_toggle()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .child(t.custom_vision_label),
                        )
                        .child(
                            Switch::new("sw-custom-vision")
                                .checked(self.config.custom_provider.supports_vision)
                                .on_change(cx.listener(|this, val: &bool, _, cx| {
                                    this.config.custom_provider.supports_vision = *val;
                                    this.config.sync_custom_slot();
                                    let _ = this.config.save();
                                    this.emit_updated();
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        };

        div()
            .key_context("SettingsView")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &gpui_kit::base::actions::Cancel, _, _| {
                let _ = this.on_event.try_send(SettingsEvent::Close);
            }))
            .v_flex()
            .size_full()
            .bg(rgb(theme::BG_CANVAS))
            .text_color(rgb(theme::TEXT_PRIMARY))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .bg(rgb(theme::BG_CARD))
                    .border_b_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .child(t.settings_title),
                    )
                    .child(
                        Button::new("settings-back")
                            .outline()
                            .label(t.back)
                            .on_click(cx.listener(|this, _, _, _| {
                                let _ = this.on_event.try_send(SettingsEvent::Close);
                            })),
                    ),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .v_flex()
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_3()
                    // 1. Trigger hotkey
                    .child(
                        div()
                            .flex_shrink_0()
                            .v_flex()
                            .p_3()
                            .gap_2p5()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .bg(rgb(theme::BG_CARD))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                            .child(t.section_hotkey),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(rgb(theme::INFO_BG))
                                            .border_1()
                                            .border_color(rgb(theme::INFO_BORDER))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(theme::INFO_TEXT))
                                            .child(current_hk_display),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .children(PRESET_HOTKEYS.iter().map(|(spec, label)| {
                                        let is_active =
                                            current_hk_spec.eq_ignore_ascii_case(spec);
                                        let spec_owned = (*spec).to_string();
                                        let id = SharedString::from(format!("hk-preset-{spec}"));
                                        Button::new(id)
                                            .label(*label)
                                            .when(is_active, |b| b.primary())
                                            .when(!is_active, |b| b.outline())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.apply_hotkey(&spec_owned, cx);
                                            }))
                                    })),
                            )
                            .when_some(self.hotkey_error.clone(), |el, err| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::ERROR_TEXT))
                                        .child(err),
                                )
                            }),
                    )
                    // 2. Providers (tabbed: OpenRouter | Gemini | Groq | Custom)
                    .child(
                        div()
                            .flex_shrink_0()
                            .v_flex()
                            .p_3()
                            .gap_2p5()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .bg(rgb(theme::BG_CARD))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .child(t.section_providers),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .children(PROVIDER_TABS.iter().map(|&prov| {
                                        let active = selected_provider == prov;
                                        let configured = Self::provider_configured(
                                            &self.config,
                                            &self.secrets,
                                            prov,
                                        );
                                        let label = if prov == ProviderId::Custom {
                                            t.provider_custom
                                        } else {
                                            prov.display_name()
                                        };
                                        let dot_color = if configured {
                                            theme::SUCCESS_BORDER
                                        } else {
                                            theme::BORDER
                                        };
                                        Button::new(SharedString::from(format!(
                                            "prov-tab-{}",
                                            prov.display_name()
                                        )))
                                        .small()
                                        .when(active, |b| b.primary())
                                        .when(!active, |b| b.outline())
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(
                                                    div()
                                                        .w(px(6.0))
                                                        .h(px(6.0))
                                                        .rounded_full()
                                                        .bg(rgb(dot_color)),
                                                )
                                                .child(label),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_provider = prov;
                                            cx.notify();
                                        }))
                                    })),
                            )
                            .child(provider_fields),
                    )
                    // 3. Models (deletable pool + fzf catalog search with checkboxes)
                    .child(
                        div()
                            .flex_shrink_0()
                            .v_flex()
                            .p_3()
                            .gap_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .bg(rgb(theme::BG_CARD))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_semibold()
                                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                                    .child(t.section_models),
                                            )
                                            .child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(rgb(if models_enabled == 0 {
                                                        theme::WARN_BG
                                                    } else {
                                                        theme::INFO_BG
                                                    }))
                                                    .border_1()
                                                    .border_color(rgb(if models_enabled == 0 {
                                                        theme::WARN_BORDER
                                                    } else {
                                                        theme::INFO_BORDER
                                                    }))
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(rgb(if models_enabled == 0 {
                                                        theme::WARN_TEXT
                                                    } else {
                                                        theme::INFO_TEXT
                                                    }))
                                                    .child(i18n::models_selected_badge(
                                                        models_enabled,
                                                        models_total,
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .when(show_or, |el| {
                                                el.child(
                                                    Button::new("refresh-or-models")
                                                        .outline()
                                                        .small()
                                                        .icon(IconName::RefreshCw)
                                                        .disabled(refreshing)
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.refresh_openrouter_catalog(
                                                                    window, cx, false,
                                                                );
                                                            },
                                                        )),
                                                )
                                            })
                                            .child(
                                                Button::new("test-all-models")
                                                    .outline()
                                                    .small()
                                                    .label(if any_testing {
                                                        t.testing_all
                                                    } else {
                                                        t.test_all
                                                    })
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.probe_all_visible_models(
                                                                window, cx,
                                                            );
                                                        },
                                                    )),
                                            ),
                                    ),
                            )
                            .when(visible_models.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py_2()
                                        .text_xs()
                                        .text_color(rgb(theme::TEXT_MUTED))
                                        .child(t.models_empty_pool),
                                )
                            })
                            .when(!visible_models.is_empty(), |el| {
                                el.child(
                                    div()
                                        .v_flex()
                                        .gap_1()
                                        .children(visible_models.into_iter().map(|slot| {
                                            let slot_id = slot.id.clone();
                                            let slot_id_for_cb = slot.id.clone();
                                            let slot_id_for_rm = slot.id.clone();
                                            let is_removable =
                                                slot.provider == ProviderId::OpenRouter;
                                            let enabled = slot.enabled;
                                            let probe = self.probe_results.get(&slot.id);
                                            let is_reasoning = trivia_ai::is_mandatory_reasoning(
                                                &slot.model,
                                            ) || matches!(
                                                probe,
                                                Some(ProbeState::Ok {
                                                    mandatory_reasoning: true,
                                                    ..
                                                })
                                            );
                                            let probe_badge = match probe {
                                                Some(ProbeState::Testing) => Some((
                                                    SharedString::from("…"),
                                                    theme::BG_CANVAS,
                                                    theme::BORDER,
                                                    theme::TEXT_MUTED,
                                                )),
                                                Some(ProbeState::Ok { ms, .. }) => Some((
                                                    SharedString::from(format!("{ms} ms")),
                                                    theme::SUCCESS_BG,
                                                    theme::SUCCESS_BORDER,
                                                    theme::SUCCESS_TEXT,
                                                )),
                                                Some(ProbeState::Err(msg)) => Some((
                                                    msg.clone(),
                                                    theme::BG_CANVAS,
                                                    theme::ERROR_BORDER,
                                                    theme::ERROR_TEXT,
                                                )),
                                                None => None,
                                            };
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .py_1()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .overflow_hidden()
                                                        .when(visible_provider_count > 1, |el| {
                                                            let tag = match slot.provider {
                                                                ProviderId::OpenRouter => "OR",
                                                                ProviderId::Gemini => "Gemini",
                                                                ProviderId::Groq => "Groq",
                                                                ProviderId::Custom => "API",
                                                                ProviderId::Legacy => "",
                                                            };
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .px_1()
                                                                    .py_0p5()
                                                                    .rounded_sm()
                                                                    .bg(rgb(theme::BG_CANVAS))
                                                                    .border_1()
                                                                    .border_color(rgb(
                                                                        theme::BORDER,
                                                                    ))
                                                                    .text_xs()
                                                                    .text_color(rgb(
                                                                        theme::TEXT_MUTED,
                                                                    ))
                                                                    .child(tag),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .min_w(px(0.0))
                                                                .truncate()
                                                                .text_xs()
                                                                .text_color(rgb(if enabled {
                                                                    theme::TEXT_PRIMARY
                                                                } else {
                                                                    theme::TEXT_SECONDARY
                                                                }))
                                                                .child(slot.label),
                                                        )
                                                        .when(slot.supports_vision, |el| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .px_1p5()
                                                                    .py_0p5()
                                                                    .rounded_sm()
                                                                    .bg(rgb(theme::INFO_BG))
                                                                    .border_1()
                                                                    .border_color(rgb(
                                                                        theme::INFO_BORDER,
                                                                    ))
                                                                    .text_xs()
                                                                    .text_color(rgb(
                                                                        theme::INFO_TEXT,
                                                                    ))
                                                                    .child(t.vision_badge),
                                                            )
                                                        })
                                                        .when(is_reasoning, |el| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .px_1p5()
                                                                    .py_0p5()
                                                                    .rounded_sm()
                                                                    .bg(rgb(theme::WARN_BG))
                                                                    .border_1()
                                                                    .border_color(rgb(
                                                                        theme::WARN_BORDER,
                                                                    ))
                                                                    .text_xs()
                                                                    .text_color(rgb(
                                                                        theme::WARN_TEXT,
                                                                    ))
                                                                    .child(t.reasoning_badge),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .flex_shrink_0()
                                                        .when_some(
                                                            probe_badge,
                                                            |el, (txt, bg, border, fg)| {
                                                                el.child(
                                                                    div()
                                                                        .px_1p5()
                                                                        .py_0p5()
                                                                        .rounded_sm()
                                                                        .bg(rgb(bg))
                                                                        .border_1()
                                                                        .border_color(rgb(border))
                                                                        .text_xs()
                                                                        .text_color(rgb(fg))
                                                                        .child(txt),
                                                                )
                                                            },
                                                        )
                                                        .when(is_removable, |el| {
                                                            el.child(
                                                                Button::new(SharedString::from(
                                                                    format!("model-rm-{slot_id}"),
                                                                ))
                                                                .ghost()
                                                                .small()
                                                                .icon(IconName::Close)
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.config
                                                                            .model_slots
                                                                            .retain(|s| {
                                                                                s.id != slot_id_for_rm
                                                                            });
                                                                        this.probe_results
                                                                            .remove(&slot_id_for_rm);
                                                                        let _ = this.config.save();
                                                                        this.emit_updated();
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            )
                                                        })
                                                        .child(
                                                            Switch::new(SharedString::from(
                                                                format!("model-sw-{slot_id}"),
                                                            ))
                                                            .checked(enabled)
                                                            .on_change(cx.listener(
                                                                move |this, val: &bool, _, cx| {
                                                                    if let Some(s) = this
                                                                        .config
                                                                        .model_slots
                                                                        .iter_mut()
                                                                        .find(|s| {
                                                                            s.id == slot_id_for_cb
                                                                        })
                                                                    {
                                                                        s.enabled = *val;
                                                                        let _ = this.config.save();
                                                                        this.emit_updated();
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            )),
                                                        ),
                                                )
                                        })),
                                )
                            })
                            .when(show_or, |el| {
                                el.child(
                                    div()
                                        .v_flex()
                                        .gap_1p5()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(rgb(theme::BORDER))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(
                                                    div().flex_1().min_w(px(0.0)).child(
                                                        Input::new(&self.catalog_search_input)
                                                            .small(),
                                                    ),
                                                )
                                                .when(!self.catalog_query.is_empty(), |row| {
                                                    row.child(
                                                        Button::new("catalog-clear")
                                                            .ghost()
                                                            .small()
                                                            .icon(IconName::Close)
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.catalog_query.clear();
                                                                    this.catalog_search_input
                                                                        .update(cx, |s, cx| {
                                                                            s.set_value(
                                                                                "", window, cx,
                                                                            );
                                                                        });
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                })
                                                .child(
                                                    Button::new("catalog-free-filter")
                                                        .small()
                                                        .when(self.catalog_free_only, |b| {
                                                            b.primary()
                                                        })
                                                        .when(!self.catalog_free_only, |b| {
                                                            b.outline()
                                                        })
                                                        .label(t.free_badge)
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.catalog_free_only =
                                                                    !this.catalog_free_only;
                                                                if this.catalog.is_empty()
                                                                    && !this.refreshing_models
                                                                {
                                                                    this.refresh_openrouter_catalog(
                                                                        window, cx, true,
                                                                    );
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                        )
                                        .when(show_catalog_results, |el| {
                                            let body = if refreshing && self.catalog.is_empty() {
                                                div()
                                                    .p_2()
                                                    .text_xs()
                                                    .text_color(rgb(theme::TEXT_MUTED))
                                                    .child(t.catalog_loading)
                                                    .into_any_element()
                                            } else if self.catalog.is_empty() {
                                                if let Some(err) = &self.catalog_error {
                                                    div()
                                                        .p_2()
                                                        .text_xs()
                                                        .text_color(rgb(theme::ERROR_TEXT))
                                                        .child(err.clone())
                                                        .into_any_element()
                                                } else {
                                                    div()
                                                        .p_2()
                                                        .text_xs()
                                                        .text_color(rgb(theme::TEXT_MUTED))
                                                        .child(t.catalog_no_matches)
                                                        .into_any_element()
                                                }
                                            } else if catalog_matches.is_empty() {
                                                div()
                                                    .p_2()
                                                    .text_xs()
                                                    .text_color(rgb(theme::TEXT_MUTED))
                                                    .child(t.catalog_no_matches)
                                                    .into_any_element()
                                            } else {
                                                div()
                                                    .v_flex()
                                                    .gap_0p5()
                                                    .children(catalog_matches.into_iter().map(
                                                        |entry| {
                                                            let is_selected = selected_or_models
                                                                .contains(
                                                                    &entry.id.to_lowercase(),
                                                                );
                                                            let entry_for_cb = entry.clone();
                                                            let chk_id = SharedString::from(
                                                                format!("cat-chk-{}", entry.id),
                                                            );
                                                            div()
                                                                .w_full()
                                                                .min_w(px(0.0))
                                                                .overflow_hidden()
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_sm()
                                                                .child(
                                                                    Checkbox::new(chk_id)
                                                                        .checked(is_selected)
                                                                        .on_click(cx.listener(
                                                                            move |this,
                                                                                  checked: &bool,
                                                                                  _,
                                                                                  cx| {
                                                                                this.toggle_catalog_model(
                                                                                    &entry_for_cb,
                                                                                    *checked,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        )),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w(px(0.0))
                                                                        .overflow_hidden()
                                                                        .v_flex()
                                                                        .child(
                                                                            div()
                                                                                .truncate()
                                                                                .text_xs()
                                                                                .text_color(rgb(
                                                                                    if is_selected {
                                                                                        theme::TEXT_PRIMARY
                                                                                    } else {
                                                                                        theme::TEXT_SECONDARY
                                                                                    },
                                                                                ))
                                                                                .child(entry.label),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .truncate()
                                                                                .text_xs()
                                                                                .text_color(rgb(
                                                                                    theme::TEXT_MUTED,
                                                                                ))
                                                                                .child(entry.id),
                                                                        ),
                                                                )
                                                                .when(entry.is_free, |r| {
                                                                    r.child(
                                                                        div()
                                                                            .flex_shrink_0()
                                                                            .px_1p5()
                                                                            .py_0p5()
                                                                            .rounded_sm()
                                                                            .bg(rgb(
                                                                                theme::SUCCESS_BG,
                                                                            ))
                                                                            .border_1()
                                                                            .border_color(rgb(
                                                                                theme::SUCCESS_BORDER,
                                                                            ))
                                                                            .text_xs()
                                                                            .text_color(rgb(
                                                                                theme::SUCCESS_TEXT,
                                                                            ))
                                                                            .child(t.free_badge),
                                                                    )
                                                                })
                                                                .when(entry.supports_vision, |r| {
                                                                    r.child(
                                                                        div()
                                                                            .flex_shrink_0()
                                                                            .px_1p5()
                                                                            .py_0p5()
                                                                            .rounded_sm()
                                                                            .bg(rgb(theme::INFO_BG))
                                                                            .border_1()
                                                                            .border_color(rgb(
                                                                                theme::INFO_BORDER,
                                                                            ))
                                                                            .text_xs()
                                                                            .text_color(rgb(
                                                                                theme::INFO_TEXT,
                                                                            ))
                                                                            .child(t.vision_badge),
                                                                    )
                                                                })
                                                        },
                                                    ))
                                                    .into_any_element()
                                            };

                                            el.child(
                                                div()
                                                    .w_full()
                                                    .overflow_hidden()
                                                    .p_1p5()
                                                    .rounded_md()
                                                    .bg(rgb(theme::BG_CANVAS))
                                                    .border_1()
                                                    .border_color(rgb(theme::BORDER))
                                                    .child(body),
                                            )
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(if models_enabled == 0 {
                                        theme::WARN_TEXT
                                    } else {
                                        theme::TEXT_MUTED
                                    }))
                                    .child(if models_enabled == 0 {
                                        t.models_none_selected
                                    } else {
                                        t.models_hint_multi
                                    }),
                            ),
                    )
                    // 4. Other (language + always on top + proxy)
                    .child(
                        div()
                            .flex_shrink_0()
                            .v_flex()
                            .p_3()
                            .gap_2p5()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .bg(rgb(theme::BG_CARD))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .child(t.section_other),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                            .child(t.language_label),
                                    )
                                    .child(
                                        div()
                                            .w(px(140.0))
                                            .flex_shrink_0()
                                            .child(
                                                Select::new(&self.language_select)
                                                    .id("lang-select")
                                                    .small()
                                                    .w_full(),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                            .child(t.always_on_top),
                                    )
                                    .child(
                                        Switch::new("sw-top-settings")
                                            .checked(self.config.always_on_top)
                                            .on_change(cx.listener(|this, val: &bool, _, cx| {
                                                this.config.always_on_top = *val;
                                                runtime::set_window_always_on_top(
                                                    MAIN_WINDOW_TITLE,
                                                    *val,
                                                );
                                                let _ = this.config.save();
                                                this.emit_updated();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                            .child(t.proxy_label),
                                    )
                                    .child(
                                        div()
                                            .w(px(210.0))
                                            .flex_shrink_0()
                                            .child(Input::new(&self.proxy_input).small()),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px_4()
                    .py_2p5()
                    .bg(rgb(theme::BG_CARD))
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(match &self.status_note {
                                Some((_, true)) => rgb(theme::ERROR_TEXT),
                                Some((_, false)) => rgb(theme::SUCCESS_TEXT),
                                None => rgb(theme::TEXT_SECONDARY),
                            })
                            .child(
                                self.status_note
                                    .as_ref()
                                    .map(|(m, _)| m.clone())
                                    .unwrap_or_else(|| t.auto_saved_hint.into()),
                            ),
                    ),
            )
    }
}
