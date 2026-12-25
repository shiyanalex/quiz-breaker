use crate::hotkey;
use crate::i18n;
use crate::runtime::{self, AppRuntime};
use crate::settings_view::{SettingsEvent, SettingsView};
use crate::theme;
use async_channel::Receiver;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, img, px, rgb, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window,
};
use image::RgbaImage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use trivia_ai::{SolveRequest, SolveUpdate, TriviaEngine};
use trivia_auth::Secrets;
use trivia_capture::{AutoTriggerDetector, WebcamInfo, WebcamSession};
use trivia_core::{
    AnswerStatus, AppConfig, ModelAnswer, OcrMode, ParsedQuestion, SourceMode,
};

type PreviewMailbox =
    Arc<Mutex<Option<Result<Arc<RenderImage>, trivia_capture::CaptureIssue>>>>;

struct PreviewState {
    mode: SourceMode,
    capture_enabled: bool,
    region: Option<trivia_core::RegionRect>,
    camera_id: Option<String>,
    paused: bool,
    auto_trigger: bool,
    is_solving: bool,
    reset_detector: bool,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

pub struct MainView {
    rt: Arc<AppRuntime>,
    config: AppConfig,
    secrets: Secrets,
    preview_state: Arc<Mutex<PreviewState>>,
    latest_frame: Arc<Mutex<Option<(RgbaImage, Instant)>>>,
    preview_image: Option<Arc<RenderImage>>,
    preview_error: Option<trivia_capture::CaptureIssue>,

    cameras: Vec<WebcamInfo>,
    parsed: ParsedQuestion,
    last_ocr_ms: Option<u64>,
    last_first_answer_ms: Option<u64>,
    last_ai_ms: Option<u64>,
    answers: Vec<ModelAnswer>,
    is_solving: bool,
    solve_generation: u64,
    active_solve_handles: Vec<tokio::task::AbortHandle>,
    status_line: SharedString,

    auto_detector: Arc<Mutex<AutoTriggerDetector>>,
    settings_view: Option<Entity<SettingsView>>,
    region_tx: async_channel::Sender<trivia_core::RegionRect>,
    quit_toast_deadline: Option<Instant>,
    show_ocr_text: bool,
    capture_shutdown: Arc<AtomicBool>,
}

impl Drop for MainView {
    fn drop(&mut self) {
        self.capture_shutdown.store(true, Ordering::Relaxed);
        for h in self.active_solve_handles.drain(..) {
            h.abort();
        }
    }
}

impl MainView {
    pub fn new(
        rt: Arc<AppRuntime>,
        hotkey_rx: Receiver<()>,
        quit_hint_rx: Receiver<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = AppConfig::load();
        let secrets = Secrets::load_effective();

        let preview_state = Arc::new(Mutex::new(PreviewState {
            mode: config.source_mode,
            capture_enabled: config.capture_enabled,
            region: config.selected_region,
            camera_id: config.selected_camera_id.clone(),
            paused: false,
            auto_trigger: config.auto_trigger,
            is_solving: false,
            reset_detector: false,
        }));
        let latest_frame: Arc<Mutex<Option<(RgbaImage, Instant)>>> = Arc::new(Mutex::new(None));
        let auto_detector = Arc::new(Mutex::new(AutoTriggerDetector::default()));

        let pending_preview: PreviewMailbox = Arc::new(Mutex::new(None));
        let pending_auto_frame: Arc<Mutex<Option<RgbaImage>>> = Arc::new(Mutex::new(None));
        let (wake_tx, wake_rx) = async_channel::bounded::<()>(1);
        let (region_tx, region_rx) = async_channel::bounded::<trivia_core::RegionRect>(4);
        let (cam_tx, cam_rx) = async_channel::bounded::<Vec<WebcamInfo>>(1);

        // Fetch camera list off the UI thread so window startup never blocks.
        rt.rt.spawn_blocking(move || {
            let cams = trivia_capture::list_cameras().unwrap_or_default();
            let _ = cam_tx.send_blocking(cams);
        });

        let view_for_cams = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(cams) = cam_rx.recv().await {
                let _ = view_for_cams.update_in(cx, |this, _, cx| {
                    this.cameras = cams;
                    cx.notify();
                });
            }
        })
        .detach();

        // Background frame capture loop: 60 FPS ScreenCaptureKit stream / 30 FPS webcam hardware pacing.
        let capture_shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_for_thread = Arc::clone(&capture_shutdown);
        let p_state = Arc::clone(&preview_state);
        let latest_for_thread = Arc::clone(&latest_frame);
        let det_for_thread = Arc::clone(&auto_detector);
        let preview_mailbox = Arc::clone(&pending_preview);
        let auto_mailbox = Arc::clone(&pending_auto_frame);
        std::thread::spawn(move || {
            const FALLBACK_FRAME_INTERVAL: Duration = Duration::from_millis(33);
            const AUTO_CHECK_INTERVAL: Duration = Duration::from_millis(90);

            let mut active_cam: Option<(Option<String>, WebcamSession)> = None;
            #[cfg(target_os = "macos")]
            let mut active_screen: Option<trivia_capture::ScreenRegionStream> = None;
            let mut screen_capturer = trivia_capture::RegionCapturer::new();
            let mut last_auto_check = Instant::now() - Duration::from_secs(1);

            loop {
                if shutdown_for_thread.load(Ordering::Relaxed) {
                    break;
                }
                let tick_start = Instant::now();
                let (mode, capture_enabled, region, camera_id, paused, auto_enabled, is_solving, reset_det) = {
                    let mut g = p_state.lock().unwrap();
                    let reset = g.reset_detector;
                    g.reset_detector = false;
                    (
                        g.mode,
                        g.capture_enabled,
                        g.region,
                        g.camera_id.clone(),
                        g.paused,
                        g.auto_trigger,
                        g.is_solving,
                        reset,
                    )
                };

                if reset_det {
                    det_for_thread.lock().unwrap().reset();
                }

                if !capture_enabled || paused {
                    // Drop camera and stream immediately so macOS turns off indicators.
                    active_cam = None;
                    #[cfg(target_os = "macos")]
                    {
                        active_screen = None;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                    continue;
                }

                let mut used_fallback = false;
                let frame_result: Option<Result<RgbaImage, trivia_capture::CaptureIssue>> = match mode {
                    SourceMode::ScreenRegion => {
                        if active_cam.is_some() {
                            active_cam = None;
                        }
                        if let Some(r) = region {
                            #[cfg(target_os = "macos")]
                            {
                                let need_start = active_screen
                                    .as_ref()
                                    .is_none_or(|s| s.region() != r);
                                if need_start {
                                    active_screen = None;
                                    match trivia_capture::ScreenRegionStream::start(r) {
                                        Ok(stream) => active_screen = Some(stream),
                                        Err(e) => {
                                            let issue = trivia_capture::classify_capture_error(&e);
                                            if matches!(
                                                issue,
                                                trivia_capture::CaptureIssue::ScreenPermissionDenied
                                                    | trivia_capture::CaptureIssue::MonitorDisconnected
                                            ) {
                                                *preview_mailbox.lock().unwrap() = Some(Err(issue));
                                                let _ = wake_tx.try_send(());
                                                std::thread::sleep(Duration::from_millis(400));
                                                continue;
                                            }
                                            used_fallback = true;
                                        }
                                    }
                                }
                                if let Some(stream) = active_screen.as_ref() {
                                    match stream.recv_timeout(Duration::from_millis(40)) {
                                        Ok(Some(f)) => Some(Ok(f)),
                                        Ok(None) => continue,
                                        Err(e) => {
                                            active_screen = None;
                                            *preview_mailbox.lock().unwrap() = Some(Err(
                                                trivia_capture::classify_capture_error(&e),
                                            ));
                                            let _ = wake_tx.try_send(());
                                            std::thread::sleep(Duration::from_millis(200));
                                            continue;
                                        }
                                    }
                                } else {
                                    used_fallback = true;
                                    Some(
                                        screen_capturer
                                            .capture(&r)
                                            .map_err(|e| trivia_capture::classify_capture_error(&e)),
                                    )
                                }
                            }
                            #[cfg(not(target_os = "macos"))]
                            {
                                used_fallback = true;
                                Some(
                                    screen_capturer
                                        .capture(&r)
                                        .map_err(|e| trivia_capture::classify_capture_error(&e)),
                                )
                            }
                        } else {
                            #[cfg(target_os = "macos")]
                            {
                                active_screen = None;
                            }
                            std::thread::sleep(Duration::from_millis(80));
                            continue;
                        }
                    }
                    SourceMode::Webcam => {
                        #[cfg(target_os = "macos")]
                        {
                            active_screen = None;
                        }
                        let need_restart = match &active_cam {
                            Some((id, _)) => id != &camera_id,
                            None => true,
                        };
                        if need_restart {
                            active_cam = None;
                            match WebcamSession::start(camera_id.as_deref()) {
                                Ok(sess) => active_cam = Some((camera_id.clone(), sess)),
                                Err(e) => {
                                    *preview_mailbox.lock().unwrap() =
                                        Some(Err(trivia_capture::classify_capture_error(&e)));
                                    let _ = wake_tx.try_send(());
                                    std::thread::sleep(Duration::from_millis(500));
                                    continue;
                                }
                            }
                        }
                        match active_cam.as_mut() {
                            Some((_, sess)) => match sess.grab_latest() {
                                Ok(Some(f)) => Some(Ok(f)),
                                Ok(None) => {
                                    std::thread::sleep(Duration::from_millis(3));
                                    continue;
                                }
                                Err(e) => Some(Err(trivia_capture::classify_capture_error(&e))),
                            },
                            None => None,
                        }
                    }
                };

                if let Some(res) = frame_result {
                    match res {
                        Ok(frame) => {
                            let preview = runtime::rgba_to_preview_image(&frame, 880, 400);
                            if auto_enabled
                                && !is_solving
                                && last_auto_check.elapsed() >= AUTO_CHECK_INTERVAL
                            {
                                last_auto_check = Instant::now();
                                let fired = det_for_thread
                                    .lock()
                                    .unwrap()
                                    .feed_frame(&frame, last_auto_check);
                                if fired {
                                    *auto_mailbox.lock().unwrap() = Some(frame.clone());
                                }
                            }
                            *latest_for_thread.lock().unwrap() = Some((frame, Instant::now()));
                            *preview_mailbox.lock().unwrap() = Some(Ok(preview));
                            let _ = wake_tx.try_send(());
                        }
                        Err(e) => {
                            *preview_mailbox.lock().unwrap() = Some(Err(e));
                            let _ = wake_tx.try_send(());
                        }
                    }
                }

                if used_fallback {
                    let elapsed = tick_start.elapsed();
                    if elapsed < FALLBACK_FRAME_INTERVAL {
                        std::thread::sleep(FALLBACK_FRAME_INTERVAL - elapsed);
                    }
                }
            }
        });

        let status_line: SharedString = runtime::active_providers_summary(&config, &secrets).into();

        // Preview frame consumer: drains the coalescing latest-frame mailbox at up to ~60 Hz.
        let view_for_frames = cx.entity().clone();
        let preview_consumer_box = Arc::clone(&pending_preview);
        let auto_consumer_box = Arc::clone(&pending_auto_frame);
        cx.spawn_in(window, async move |_, cx| {
            while wake_rx.recv().await.is_ok() {
                let maybe_res = preview_consumer_box.lock().unwrap().take();
                let maybe_auto = auto_consumer_box.lock().unwrap().take();
                if maybe_res.is_none() && maybe_auto.is_none() {
                    continue;
                }
                let alive = view_for_frames.update_in(cx, |this, window, cx| {
                    let mut changed = false;
                    if let Some(res) = maybe_res {
                        match res {
                            Ok(preview) => {
                                if this.config.capture_enabled {
                                    this.preview_error = None;
                                    if let Some(old) = this.preview_image.replace(preview) {
                                        let _ = window.drop_image(old);
                                    }
                                    changed = true;
                                }
                            }
                            Err(issue) => {
                                if this.config.capture_enabled {
                                    this.preview_error = Some(issue);
                                    changed = true;
                                }
                            }
                        }
                    }
                    if let Some(auto_frame) = maybe_auto {
                        if this.config.capture_enabled
                            && this.config.auto_trigger
                            && !this.is_solving
                            && this.settings_view.is_none()
                        {
                            this.start_solve_for_frame(auto_frame, true, None, window, cx);
                            changed = true;
                        }
                    }
                    if changed {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(4))
                    .await;
            }
        })
        .detach();

        // Global hotkey consumer (Cmd+Shift+Space).
        let view_for_hk = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            while hotkey_rx.recv().await.is_ok() {
                let alive = view_for_hk.update_in(cx, |this, window, cx| {
                    if this.settings_view.is_none() {
                        this.trigger_capture_and_solve(window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Double Cmd+Q confirmation toast consumer.
        let view_for_quit = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            while quit_hint_rx.recv().await.is_ok() {
                let alive = view_for_quit.update_in(cx, |this, window, cx| {
                    this.quit_toast_deadline =
                        Some(Instant::now() + Duration::from_millis(1500));
                    cx.notify();
                    let view_clear = cx.entity().clone();
                    cx.spawn_in(window, async move |_, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1550))
                            .await;
                        let _ = view_clear.update_in(cx, |this, _, cx| {
                            if this
                                .quit_toast_deadline
                                .is_some_and(|d| Instant::now() >= d)
                            {
                                this.quit_toast_deadline = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Region selection overlay result consumer.
        let view_for_region = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            while let Ok(region) = region_rx.recv().await {
                let alive = view_for_region.update_in(cx, |this, _, cx| {
                    this.config.selected_region = Some(region);
                    this.config.source_mode = SourceMode::ScreenRegion;
                    this.preview_error = None;
                    let _ = this.config.save();
                    this.sync_preview_state(true);
                    this.status_line = i18n::region_selected(
                        this.config.ui_language,
                        region.width,
                        region.height,
                        region.x,
                        region.y,
                    )
                    .into();
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            rt,
            config,
            secrets,
            preview_state,
            latest_frame,
            preview_image: None,
            preview_error: None,
            cameras: Vec::new(),
            parsed: ParsedQuestion::default(),
            last_ocr_ms: None,
            last_first_answer_ms: None,
            last_ai_ms: None,
            answers: Vec::new(),
            is_solving: false,
            solve_generation: 0,
            active_solve_handles: Vec::new(),
            status_line,
            auto_detector,
            settings_view: None,
            region_tx,
            quit_toast_deadline: None,
            show_ocr_text: false,
            capture_shutdown,
        }
    }

    fn sync_preview_state(&self, reset_detector: bool) {
        let mut g = self.preview_state.lock().unwrap();
        g.mode = self.config.source_mode;
        g.capture_enabled = self.config.capture_enabled;
        g.region = self.config.selected_region;
        g.camera_id = self.config.selected_camera_id.clone();
        g.paused = self.settings_view.is_some();
        g.auto_trigger = self.config.auto_trigger;
        g.is_solving = self.is_solving;
        if reset_detector {
            g.reset_detector = true;
        }
    }

    fn open_region_selector(&mut self, _cx: &mut Context<Self>) {
        let tx = self.region_tx.clone();
        trivia_capture::open_region_picker(move |region| {
            if let Some(r) = region {
                let _ = tx.try_send(r);
            }
        });
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ev_tx, ev_rx) = async_channel::bounded::<SettingsEvent>(4);
        let rt = Arc::clone(&self.rt);
        let cfg = self.config.clone();
        let sec = self.secrets.clone();
        let sv = cx.new(|cx| SettingsView::new(rt, cfg, sec, ev_tx, window, cx));
        self.settings_view = Some(sv);
        self.sync_preview_state(false);

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            while let Ok(ev) = ev_rx.recv().await {
                let alive = view.update_in(cx, |this, _, cx| match ev {
                    SettingsEvent::Close => {
                        this.settings_view = None;
                        this.sync_preview_state(false);
                        cx.notify();
                    }
                    SettingsEvent::Updated { config, secrets } => {
                        this.config = *config;
                        this.secrets = *secrets;
                        this.sync_preview_state(false);
                        this.status_line =
                            runtime::active_providers_summary(&this.config, &this.secrets).into();
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn cycle_camera(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::bounded::<Vec<WebcamInfo>>(1);
        self.rt.rt.spawn_blocking(move || {
            let cams = trivia_capture::list_cameras().unwrap_or_default();
            let _ = tx.send_blocking(cams);
        });

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(cams) = rx.recv().await else {
                return;
            };
            let _ = view.update_in(cx, |this, _, cx| {
                this.cameras = cams;
                if this.cameras.is_empty() {
                    this.status_line = i18n::strings(this.config.ui_language).no_cameras_found.into();
                    cx.notify();
                    return;
                }
                let next_idx = match &this.config.selected_camera_id {
                    Some(cur) => this
                        .cameras
                        .iter()
                        .position(|c| &c.id == cur)
                        .map(|i| (i + 1) % this.cameras.len())
                        .unwrap_or(0),
                    None => 0,
                };
                let cam = &this.cameras[next_idx];
                this.config.selected_camera_id = Some(cam.id.clone());
                let _ = this.config.save();
                this.sync_preview_state(true);
                this.status_line = i18n::camera_selected(this.config.ui_language, &cam.name).into();
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_active_solve(&mut self) {
        self.solve_generation = self.solve_generation.wrapping_add(1);
        for h in self.active_solve_handles.drain(..) {
            h.abort();
        }
        self.is_solving = false;
        self.sync_preview_state(false);
    }

    fn trigger_capture_and_solve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let t = i18n::strings(self.config.ui_language);
        if !self.config.capture_enabled {
            self.status_line = t.capture_disabled_hint.into();
            cx.notify();
            return;
        }

        match self.config.source_mode {
            SourceMode::ScreenRegion => {
                let Some(region) = self.config.selected_region else {
                    self.status_line = t.select_region_first.into();
                    cx.notify();
                    return;
                };
                self.cancel_active_solve();
                let gen = self.solve_generation;
                let fresh_frame = self
                    .latest_frame
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|(f, ts)| {
                        (ts.elapsed() <= Duration::from_millis(250)).then(|| f.clone())
                    });
                if let Some(frame) = fresh_frame {
                    self.preview_error = None;
                    self.start_solve_for_frame(frame, false, Some(gen), window, cx);
                    return;
                }
                self.is_solving = true;
                self.sync_preview_state(false);
                self.status_line = t.capturing_screen.into();
                cx.notify();

                let (tx, rx) = async_channel::bounded::<anyhow::Result<RgbaImage>>(1);
                let jh = self.rt.rt.spawn_blocking(move || {
                    let _ = tx.send_blocking(trivia_capture::capture_region(&region));
                });
                self.active_solve_handles.push(jh.abort_handle());

                let view = cx.entity().clone();
                cx.spawn_in(window, async move |_, cx| {
                    let Ok(res) = rx.recv().await else {
                        return;
                    };
                    let _ = view.update_in(cx, |this, window, cx| {
                        if this.solve_generation != gen {
                            return;
                        }
                        match res {
                            Ok(frame) => {
                                this.preview_error = None;
                                this.start_solve_for_frame(frame, false, Some(gen), window, cx);
                            }
                            Err(err) => {
                                let issue = trivia_capture::classify_capture_error(&err);
                                this.preview_error = Some(issue.clone());
                                this.is_solving = false;
                                this.active_solve_handles.clear();
                                this.sync_preview_state(false);
                                this.status_line =
                                    i18n::capture_issue_message(this.config.ui_language, &issue)
                                        .into();
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            }
            SourceMode::Webcam => {
                let Some((frame, _)) = self.latest_frame.lock().unwrap().clone() else {
                    self.status_line = t.no_camera_frame_wait.into();
                    cx.notify();
                    return;
                };
                self.cancel_active_solve();
                let gen = self.solve_generation;
                self.start_solve_for_frame(frame, false, Some(gen), window, cx);
            }
        }
    }

    fn start_solve_for_frame(
        &mut self,
        frame: RgbaImage,
        dedup_for_auto: bool,
        existing_gen: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gen = match existing_gen {
            Some(g) => g,
            None => {
                self.solve_generation = self.solve_generation.wrapping_add(1);
                self.solve_generation
            }
        };
        self.is_solving = true;
        self.sync_preview_state(false);
        self.status_line = i18n::strings(self.config.ui_language).ocr_running.into();
        cx.notify();

        let cfg = self.config.clone();
        let sec = self.secrets.clone();
        let engine = self.rt.engine.clone();
        let rt_handle = self.rt.rt.clone();
        let auto_det = Arc::clone(&self.auto_detector);

        let (ocr_tx, ocr_rx) =
            async_channel::bounded::<(anyhow::Result<trivia_ocr::OcrResult>, Option<String>)>(1);
        let ocr_mode = cfg.ocr_mode;
        let langs = cfg.ocr_languages.clone();
        let vision_mode = cfg.vision_mode;

        let ocr_jh = rt_handle.spawn_blocking(move || {
            let res = trivia_ocr::recognize_rgba(&frame, ocr_mode, &langs);
            let img_b64 = if vision_mode {
                trivia_capture::encode_rgba_to_jpeg_base64(&frame, 1024, 80).ok()
            } else {
                None
            };
            let _ = ocr_tx.send_blocking((res, img_b64));
        });
        self.active_solve_handles.push(ocr_jh.abort_handle());

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok((ocr_res, img_b64)) = ocr_rx.recv().await else {
                return;
            };

            let ocr = match ocr_res {
                Ok(res) => res,
                Err(err) => {
                    let _ = view.update_in(cx, |this, _, cx| {
                        if this.solve_generation != gen {
                            return;
                        }
                        this.is_solving = false;
                        this.active_solve_handles.clear();
                        this.sync_preview_state(false);
                        this.status_line = i18n::ocr_error(this.config.ui_language, &err).into();
                        cx.notify();
                    });
                    return;
                }
            };

            if dedup_for_auto {
                let accepted = {
                    let mut det = auto_det.lock().unwrap();
                    det.accept_text(&ocr.parsed.raw_text)
                };
                if !accepted {
                    let _ = view.update_in(cx, |this, _, cx| {
                        if this.solve_generation != gen {
                            return;
                        }
                        this.is_solving = false;
                        this.active_solve_handles.clear();
                        this.sync_preview_state(false);
                        cx.notify();
                    });
                    return;
                }
            }

            let ocr_ms = ocr.elapsed_ms;
            if ocr.parsed.is_empty() && img_b64.is_none() {
                let _ = view.update_in(cx, |this, _, cx| {
                    if this.solve_generation != gen {
                        return;
                    }
                    this.parsed = ocr.parsed;
                    this.last_ocr_ms = None;
                    this.last_first_answer_ms = None;
                    this.last_ai_ms = None;
                    this.answers.clear();
                    this.is_solving = false;
                    this.active_solve_handles.clear();
                    this.sync_preview_state(false);
                    this.status_line =
                        i18n::ocr_empty_text(this.config.ui_language, ocr_ms).into();
                    cx.notify();
                });
                return;
            }

            let parsed_clone = ocr.parsed.clone();
            let active_empty = TriviaEngine::active_slots(&cfg, &sec).is_empty();
            let has_photo = img_b64.is_some();

            let mut should_continue = false;
            let _ = view.update_in(cx, |this, _, cx| {
                if this.solve_generation != gen {
                    return;
                }
                should_continue = true;
                this.parsed = ocr.parsed.clone();
                this.last_ocr_ms = Some(ocr_ms);
                this.last_first_answer_ms = None;
                this.last_ai_ms = None;
                this.answers.clear();
                let lang = this.config.ui_language;
                if active_empty {
                    this.is_solving = false;
                    this.active_solve_handles.clear();
                    this.sync_preview_state(false);
                    this.status_line = i18n::strings(lang).ocr_ready_no_key.into();
                } else {
                    this.status_line = i18n::ocr_querying(lang, ocr_ms, has_photo).into();
                }
                cx.notify();
            });

            if !should_continue || active_empty {
                return;
            }

            let (upd_tx, upd_rx) = async_channel::unbounded::<SolveUpdate>();
            let req = SolveRequest {
                parsed: parsed_clone,
                image_jpeg_base64: img_b64,
            };
            let cfg_c = cfg.clone();
            let sec_c = sec.clone();
            let solve_jh = rt_handle.spawn(async move {
                engine.solve(&cfg_c, &sec_c, req, upd_tx).await;
            });
            let solve_abort = solve_jh.abort_handle();
            let mut registered = false;
            let _ = view.update_in(cx, |this, _, _| {
                if this.solve_generation == gen {
                    this.active_solve_handles.push(solve_abort.clone());
                    registered = true;
                }
            });
            if !registered {
                solve_abort.abort();
                return;
            }

            while let Ok(update) = upd_rx.recv().await {
                let should_break = matches!(update, SolveUpdate::Finished { .. });
                let mut still_current = false;
                let alive = view.update_in(cx, |this, _, cx| {
                    if this.solve_generation != gen {
                        return;
                    }
                    still_current = true;
                    match update {
                        SolveUpdate::Started { slots } => {
                            this.answers = slots.iter().map(ModelAnswer::pending).collect();
                            cx.notify();
                        }
                        SolveUpdate::SlotUpdated(ans) => {
                            if this.last_first_answer_ms.is_none()
                                && ans.normalized_choice.is_some()
                            {
                                this.last_first_answer_ms = ans
                                    .ttft_ms
                                    .or((ans.latency_ms > 0).then_some(ans.latency_ms));
                            }
                            if let Some(pos) =
                                this.answers.iter().position(|a| a.slot_id == ans.slot_id)
                            {
                                this.answers[pos] = ans;
                            }
                            cx.notify();
                        }
                        SolveUpdate::Finished {
                            answers,
                            first_answer_ms,
                            elapsed_ms,
                        } => {
                            this.answers = answers;
                            this.last_first_answer_ms = first_answer_ms;
                            this.last_ai_ms = Some(elapsed_ms);
                            this.is_solving = false;
                            this.active_solve_handles.clear();
                            this.sync_preview_state(false);
                            this.status_line =
                                i18n::done_summary(this.config.ui_language, ocr_ms, elapsed_ms)
                                    .into();
                            cx.notify();
                        }
                    }
                });
                if alive.is_err() || !still_current || should_break {
                    break;
                }
            }
        })
        .detach();
    }

    fn wrap_with_quit_toast(
        &self,
        content: gpui_kit::AnyElement,
    ) -> gpui_kit::AnyElement {
        let show_toast = self
            .quit_toast_deadline
            .is_some_and(|d| Instant::now() < d);
        div()
            .relative()
            .size_full()
            .child(content)
            .when(show_toast, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(12.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
                                .bg(rgb(0x1e2433))
                                .border_1()
                                .border_color(rgb(0x3b455c))
                                .text_xs()
                                .font_medium()
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .child(i18n::strings(self.config.ui_language).quit_toast),
                        ),
                )
            })
            .into_any_element()
    }
}

impl Render for MainView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(sv) = self.settings_view.clone() {
            return self.wrap_with_quit_toast(div().size_full().child(sv).into_any_element());
        }

        let lang = self.config.ui_language;
        let t = i18n::strings(lang);
        let active_slots = TriviaEngine::active_slots(&self.config, &self.secrets);
        let has_active_slots = !active_slots.is_empty();
        let has_any_provider =
            self.secrets.has_any_llm() || self.config.custom_provider.is_configured();
        let any_enabled_for_configured = self.config.model_slots.iter().any(|s| {
            s.enabled
                && match s.provider {
                    trivia_core::ProviderId::OpenRouter => {
                        self.secrets.get(trivia_core::ProviderId::OpenRouter).is_some()
                            && s.model != "openrouter/free"
                    }
                    trivia_core::ProviderId::Gemini => {
                        self.secrets.get(trivia_core::ProviderId::Gemini).is_some()
                    }
                    trivia_core::ProviderId::Groq => {
                        self.secrets.get(trivia_core::ProviderId::Groq).is_some()
                    }
                    trivia_core::ProviderId::Custom => self.config.custom_provider.is_configured(),
                    trivia_core::ProviderId::Legacy => false,
                }
        });
        let is_screen = self.config.source_mode == SourceMode::ScreenRegion;
        let capture_on = self.config.capture_enabled;
        let vision_on = self.config.vision_mode;

        let timing_line = match (
            self.last_ocr_ms,
            self.last_first_answer_ms,
            self.last_ai_ms,
        ) {
            (Some(ocr), _, Some(ai)) => i18n::timing_full(lang, ocr, ai),
            (Some(ocr), Some(first), None) => i18n::timing_streaming(lang, ocr, first),
            (Some(ocr), None, None) => format!("OCR {ocr} ms"),
            _ => self.status_line.to_string(),
        };

        let source_pill = if is_screen {
            match self.config.selected_region {
                Some(r) => i18n::region_pill(lang, r.width, r.height),
                None => t.no_region_selected.to_string(),
            }
        } else {
            let name = self
                .config
                .selected_camera_id
                .as_deref()
                .and_then(|id| self.cameras.iter().find(|c| c.id == id))
                .or_else(|| self.cameras.first())
                .map(|c| c.name.as_str())
                .unwrap_or(t.camera_default);
            truncate_chars(name, 26)
        };

        let hotkey_display = hotkey::format_hotkey_display(&self.config.manual_hotkey);
        let auto_mode = self.config.auto_trigger;

        let body = div()
            .v_flex()
            .size_full()
            .bg(rgb(theme::BG_CANVAS))
            .text_color(rgb(theme::TEXT_PRIMARY))
            // Compact Top Header Bar (never overflows at 460px)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2p5()
                    .bg(rgb(theme::BG_CARD))
                    .border_b_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .p_0p5()
                            .rounded_md()
                            .bg(rgb(theme::BG_CANVAS))
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .child(
                                Button::new("src-screen")
                                    .label(t.source_screen)
                                    .when(is_screen, |b| b.primary())
                                    .when(!is_screen, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.config.source_mode = SourceMode::ScreenRegion;
                                        if let Some(old) = this.preview_image.take() {
                                            let _ = window.drop_image(old);
                                        }
                                        *this.latest_frame.lock().unwrap() = None;
                                        let _ = this.config.save();
                                        this.preview_error = None;
                                        this.sync_preview_state(true);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("src-cam")
                                    .label(t.source_camera)
                                    .when(!is_screen, |b| b.primary())
                                    .when(is_screen, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.config.source_mode = SourceMode::Webcam;
                                        if let Some(old) = this.preview_image.take() {
                                            let _ = window.drop_image(old);
                                        }
                                        *this.latest_frame.lock().unwrap() = None;
                                        let _ = this.config.save();
                                        this.preview_error = None;
                                        this.sync_preview_state(true);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .when(is_screen, |el| {
                                el.child(
                                    Button::new("pick-region")
                                        .outline()
                                        .label(t.pick_region)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_region_selector(cx);
                                        })),
                                )
                            })
                            .when(!is_screen, |el| {
                                el.child(
                                    Button::new("cycle-cam")
                                        .outline()
                                        .label(t.switch_camera)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cycle_camera(window, cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("open-settings")
                                    .outline()
                                    .label("⚙")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_settings(window, cx);
                                    })),
                            ),
                    ),
            )
            // Scrollable body
            .child(
                div()
                    .id("main-scroll")
                    .v_flex()
                    .flex_1()
                    .overflow_y_scroll()
                    .p_3()
                    .gap_3()
                    // Inline setup prompt when no active models/API keys configured
                    .when(!has_active_slots, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_3()
                                .py_2()
                                .rounded_lg()
                                .bg(rgb(theme::WARN_BG))
                                .border_1()
                                .border_color(rgb(theme::WARN_BORDER))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .text_color(rgb(theme::WARN_TEXT))
                                        .child(if !has_any_provider {
                                            t.missing_keys_banner
                                        } else if vision_on && any_enabled_for_configured {
                                            t.models_no_vision_selected
                                        } else {
                                            t.models_none_selected
                                        }),
                                )
                                .child(
                                    Button::new("banner-settings")
                                        .primary()
                                        .label(t.configure)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_settings(window, cx);
                                        })),
                                ),
                        )
                    })
                    // Preview panel with built-in Capture ON/OFF header bar (flex_shrink_0 fixes collapse)
                    .child(
                        div()
                            .flex_shrink_0()
                            .v_flex()
                            .w_full()
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .bg(rgb(theme::BG_CARD))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_3()
                                    .py_1p5()
                                    .border_b_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .w(px(8.0))
                                                    .h(px(8.0))
                                                    .rounded_full()
                                                    .bg(rgb(if capture_on {
                                                        theme::SUCCESS_BORDER
                                                    } else {
                                                        theme::TEXT_MUTED
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(rgb(if capture_on {
                                                        theme::TEXT_PRIMARY
                                                    } else {
                                                        theme::TEXT_SECONDARY
                                                    }))
                                                    .child(source_pill),
                                            ),
                                    )
                                    .child(
                                        Switch::new("sw-capture")
                                            .label(if capture_on { t.on } else { t.off })
                                            .checked(capture_on)
                                            .on_change(cx.listener(|this, val: &bool, window, cx| {
                                                this.config.capture_enabled = *val;
                                                if !*val {
                                                    if let Some(old) = this.preview_image.take() {
                                                        let _ = window.drop_image(old);
                                                    }
                                                    this.preview_error = None;
                                                    *this.latest_frame.lock().unwrap() = None;
                                                }
                                                this.sync_preview_state(true);
                                                let _ = this.config.save();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .h(px(200.0))
                                    .min_h(px(200.0))
                                    .w_full()
                                    .bg(rgb(theme::BG_PREVIEW))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(if !capture_on {
                                        div()
                                            .p_4()
                                            .text_xs()
                                            .text_color(rgb(theme::TEXT_MUTED))
                                            .child(if is_screen {
                                                t.screen_capture_off
                                            } else {
                                                t.camera_off
                                            })
                                            .into_any_element()
                                    } else if let Some(issue) = &self.preview_error {
                                        let msg = i18n::capture_issue_message(lang, issue);
                                        let action_btn = match issue {
                                            trivia_capture::CaptureIssue::ScreenPermissionDenied => Some(
                                                Button::new("open-screen-perm")
                                                    .outline()
                                                    .label(t.open_macos_settings)
                                                    .on_click(|_, _, _| {
                                                        runtime::open_macos_privacy_settings(
                                                            runtime::PrivacyPane::ScreenCapture,
                                                        );
                                                    })
                                                    .into_any_element(),
                                            ),
                                            trivia_capture::CaptureIssue::CameraPermissionDenied => Some(
                                                Button::new("open-cam-perm")
                                                    .outline()
                                                    .label(t.open_macos_settings)
                                                    .on_click(|_, _, _| {
                                                        runtime::open_macos_privacy_settings(
                                                            runtime::PrivacyPane::Camera,
                                                        );
                                                    })
                                                    .into_any_element(),
                                            ),
                                            trivia_capture::CaptureIssue::MonitorDisconnected => Some(
                                                Button::new("repick-disconnected")
                                                    .primary()
                                                    .label(t.reselect_region)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.open_region_selector(cx);
                                                    }))
                                                    .into_any_element(),
                                            ),
                                            _ => None,
                                        };
                                        div()
                                            .v_flex()
                                            .items_center()
                                            .justify_center()
                                            .gap_2()
                                            .p_4()
                                            .max_w(px(360.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_center()
                                                    .text_color(rgb(theme::ERROR_TEXT))
                                                    .child(msg),
                                            )
                                            .when_some(action_btn, |el, btn| el.child(btn))
                                            .into_any_element()
                                    } else if let Some(frame_img) = &self.preview_image {
                                        let sz = frame_img.size(0);
                                        img(frame_img.clone())
                                            .w(px(sz.width.0 as f32))
                                            .h(px(sz.height.0 as f32))
                                            .max_w_full()
                                            .max_h_full()
                                            .object_fit(gpui_kit::ObjectFit::Contain)
                                            .into_any_element()
                                    } else {
                                        div()
                                            .p_4()
                                            .text_xs()
                                            .text_color(rgb(theme::TEXT_SECONDARY))
                                            .child(if is_screen {
                                                t.pick_region_hint
                                            } else {
                                                t.waiting_camera_frame
                                            })
                                            .into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_3()
                                    .py_1p5()
                                    .border_t_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(rgb(if vision_on {
                                                theme::TEXT_PRIMARY
                                            } else {
                                                theme::TEXT_SECONDARY
                                            }))
                                            .child(t.send_photo_to_ai),
                                    )
                                    .child(
                                        Switch::new("sw-vision")
                                            .label(if vision_on { t.on } else { t.off })
                                            .checked(vision_on)
                                            .on_change(cx.listener(|this, val: &bool, _, cx| {
                                                this.config.vision_mode = *val;
                                                let _ = this.config.save();
                                                this.status_line =
                                                    runtime::active_providers_summary(
                                                        &this.config,
                                                        &this.secrets,
                                                    )
                                                    .into();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    // Compact single-row mode slider (left) + Scan button (right)
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .p_0p5()
                                    .rounded_md()
                                    .bg(rgb(theme::BG_CARD))
                                    .border_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(
                                        Button::new("mode-manual")
                                            .label(t.mode_manual)
                                            .when(!auto_mode, |b| b.primary())
                                            .when(auto_mode, |b| b.ghost())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.auto_trigger = false;
                                                this.sync_preview_state(true);
                                                let _ = this.config.save();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("mode-auto")
                                            .label(t.mode_auto)
                                            .when(auto_mode, |b| b.primary())
                                            .when(!auto_mode, |b| b.ghost())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.auto_trigger = true;
                                                this.sync_preview_state(true);
                                                let _ = this.config.save();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div().flex_1().flex().justify_end().child(
                                    Button::new("scan-btn")
                                        .primary()
                                        .label(if self.is_solving {
                                            i18n::rescan_with_hotkey(lang, &hotkey_display)
                                        } else {
                                            i18n::scan_with_hotkey(lang, &hotkey_display)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.trigger_capture_and_solve(window, cx);
                                        })),
                                ),
                            ),
                    )
                    // Compact status/timing strip
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_1()
                            .text_xs()
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .child(timing_line),
                    )
                    // Active models list (always visible; answers shown directly opposite model name)
                    .when(!active_slots.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .v_flex()
                                .gap_1p5()
                                .children(active_slots.iter().map(|slot| {
                                    let maybe_ans =
                                        self.answers.iter().find(|a| a.slot_id == slot.id);
                                    let (
                                        card_border,
                                        dot_color,
                                        main_text,
                                        main_color,
                                        is_done,
                                        is_streaming,
                                        is_error,
                                        latency_ms,
                                        sub_line,
                                        label_color,
                                    ) = match maybe_ans {
                                        None => (
                                            theme::BORDER,
                                            theme::TEXT_MUTED,
                                            "—".to_string(),
                                            theme::TEXT_MUTED,
                                            false,
                                            false,
                                            false,
                                            0u64,
                                            None,
                                            theme::TEXT_PRIMARY,
                                        ),
                                        Some(ans) => {
                                            let (
                                                cb,
                                                dc,
                                                mt,
                                                mc,
                                                done,
                                                streaming,
                                                err_flag,
                                                sub,
                                            ) = match &ans.status {
                                                AnswerStatus::Pending => (
                                                    theme::BORDER,
                                                    theme::TEXT_MUTED,
                                                    t.waiting_dots.to_string(),
                                                    theme::TEXT_MUTED,
                                                    false,
                                                    false,
                                                    false,
                                                    None,
                                                ),
                                                AnswerStatus::Streaming => (
                                                    theme::BORDER,
                                                    theme::INFO_BORDER,
                                                    ans.normalized_choice
                                                        .clone()
                                                        .unwrap_or_else(|| "…".to_string()),
                                                    theme::INFO_TEXT,
                                                    false,
                                                    true,
                                                    false,
                                                    None,
                                                ),
                                                AnswerStatus::Done => (
                                                    theme::SUCCESS_BORDER,
                                                    theme::SUCCESS_BORDER,
                                                    ans.normalized_choice
                                                        .clone()
                                                        .unwrap_or_else(|| "?".to_string()),
                                                    theme::SUCCESS_TEXT,
                                                    true,
                                                    false,
                                                    false,
                                                    None,
                                                ),
                                                AnswerStatus::Error(err) => (
                                                    theme::ERROR_BORDER,
                                                    theme::ERROR_BORDER,
                                                    t.error_short.to_string(),
                                                    theme::ERROR_TEXT,
                                                    false,
                                                    false,
                                                    true,
                                                    Some(err.clone()),
                                                ),
                                            };
                                            (
                                                cb,
                                                dc,
                                                mt,
                                                mc,
                                                done,
                                                streaming,
                                                err_flag,
                                                ans.latency_ms,
                                                sub,
                                                theme::TEXT_SECONDARY,
                                            )
                                        }
                                    };
                                    div()
                                        .w_full()
                                        .overflow_hidden()
                                        .v_flex()
                                        .gap_1()
                                        .px_3()
                                        .py_2()
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(rgb(card_border))
                                        .bg(rgb(theme::BG_CARD))
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w(px(0.0))
                                                .flex()
                                                .items_start()
                                                .justify_between()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .flex_shrink_0()
                                                        .max_w(px(210.0))
                                                        .pt_0p5()
                                                        .child(
                                                            div()
                                                                .w(px(8.0))
                                                                .h(px(8.0))
                                                                .rounded_full()
                                                                .bg(rgb(dot_color)),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(rgb(label_color))
                                                                .child(truncate_chars(
                                                                    &slot.label, 20,
                                                                )),
                                                        )
                                                        .when(slot.supports_vision, |el| {
                                                            el.child(
                                                                div()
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
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .overflow_hidden()
                                                        .flex()
                                                        .items_start()
                                                        .justify_end()
                                                        .gap_1p5()
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .text_right()
                                                                .when(is_done, |d| {
                                                                    d.text_base().font_bold()
                                                                })
                                                                .when(is_streaming, |d| {
                                                                    d.text_sm().font_semibold()
                                                                })
                                                                .when(
                                                                    !is_done && !is_streaming,
                                                                    |d| {
                                                                        d.text_xs().when(
                                                                            is_error,
                                                                            |d| d.font_semibold(),
                                                                        )
                                                                    },
                                                                )
                                                                .text_color(rgb(main_color))
                                                                .child(main_text),
                                                        )
                                                        .when(latency_ms > 0, |el| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .pt_0p5()
                                                                    .text_xs()
                                                                    .text_color(rgb(
                                                                        theme::TEXT_MUTED,
                                                                    ))
                                                                    .child(format!(
                                                                        "{latency_ms} ms"
                                                                    )),
                                                            )
                                                        }),
                                                ),
                                        )
                                        .when_some(sub_line, |el, err_text| {
                                            el.child(
                                                div()
                                                    .w_full()
                                                    .min_w(px(0.0))
                                                    .overflow_hidden()
                                                    .text_xs()
                                                    .text_color(rgb(theme::ERROR_TEXT))
                                                    .child(err_text),
                                            )
                                        })
                                })),
                        )
                    })
                    // OCR mode + raw OCR text box (always visible, collapsed by default)
                    .child({
                        let expanded = self.show_ocr_text;
                        let ocr_idx = match self.config.ocr_mode {
                            OcrMode::Fast => Some(0),
                            OcrMode::Accurate => Some(1),
                        };
                        let ocr_badge = match self.config.ocr_mode {
                            OcrMode::Fast => t.ocr_fast_short,
                            OcrMode::Accurate => t.ocr_accurate_short,
                        };
                        div()
                            .flex_shrink_0()
                            .v_flex()
                            .px_3()
                            .py_2()
                            .gap_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .bg(rgb(theme::BG_CARD))
                            .child(
                                div()
                                    .id("toggle-ocr-text")
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_ocr_text = !this.show_ocr_text;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_bold()
                                                    .text_color(rgb(0xffffff))
                                                    .child(if expanded { "▼" } else { "▶" }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                                    .child(t.raw_ocr_title),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(rgb(theme::BG_CANVAS))
                                            .border_1()
                                            .border_color(rgb(theme::BORDER))
                                            .text_xs()
                                            .text_color(rgb(theme::TEXT_SECONDARY))
                                            .child(ocr_badge),
                                    ),
                            )
                            .when(expanded, |el| {
                                el.child(
                                    div()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(rgb(theme::BORDER))
                                        .child(
                                            RadioGroup::new("ocr-mode-main")
                                                .children([t.ocr_fast, t.ocr_accurate])
                                                .selected_index(ocr_idx)
                                                .on_change(cx.listener(
                                                    |this, idx: &usize, _, cx| {
                                                        this.config.ocr_mode = if *idx == 0 {
                                                            OcrMode::Fast
                                                        } else {
                                                            OcrMode::Accurate
                                                        };
                                                        let _ = this.config.save();
                                                        cx.notify();
                                                    },
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(rgb(theme::BORDER))
                                        .text_xs()
                                        .text_color(rgb(if self.parsed.is_empty() {
                                            theme::TEXT_MUTED
                                        } else {
                                            theme::TEXT_PRIMARY
                                        }))
                                        .child(if self.parsed.is_empty() {
                                            t.no_ocr_text_yet.to_string()
                                        } else {
                                            self.parsed.raw_text.clone()
                                        }),
                                )
                            })
                    }),
            )
            .into_any_element();
        self.wrap_with_quit_toast(body)
    }
}
