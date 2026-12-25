extern crate gpui_kit as gpui;

mod hotkey;
mod i18n;
mod main_view;
mod runtime;
mod settings_view;
mod theme;

use anyhow::{Context, Result};
use gpui_kit::{
    px, size, AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowKind, WindowOptions,
};
use hotkey::HotkeyController;
use main_view::MainView;
use runtime::AppRuntime;
use std::path::PathBuf;
use std::sync::Arc;
use trivia_ai::{SolveRequest, SolveUpdate, TriviaEngine};
use trivia_auth::Secrets;
use trivia_core::{AnswerStatus, AppConfig, OcrMode, UiLanguage};

pub const MAIN_WINDOW_TITLE: &str = "QuizBreaker";

gpui_kit::actions!(quizbreaker, [QuitRequested]);

pub fn set_app_menu(lang: UiLanguage, cx: &mut gpui_kit::App) {
    let t = i18n::strings(lang);
    cx.set_menus(vec![gpui_kit::Menu {
        name: MAIN_WINDOW_TITLE.into(),
        items: vec![gpui_kit::MenuItem::action(t.quit_menu, QuitRequested)],
        disabled: false,
    }]);
}

fn run_cli_list_devices() -> Result<()> {
    println!("=== Мониторы ===");
    match trivia_capture::list_monitors() {
        Ok(monitors) if !monitors.is_empty() => {
            for m in monitors {
                println!(
                    "  [{}] {} — {}×{} @ ({}, {}) scale {:.1}x{}",
                    m.id,
                    m.name,
                    m.width,
                    m.height,
                    m.x,
                    m.y,
                    m.scale_factor,
                    if m.is_primary { " [primary]" } else { "" }
                );
            }
        }
        Ok(_) => println!("  Мониторы не найдены"),
        Err(e) => println!("  Ошибка: {e}"),
    }

    println!("\n=== Камеры ===");
    match trivia_capture::list_cameras() {
        Ok(cams) if !cams.is_empty() => {
            for c in cams {
                println!("  [{}] {}", c.id, c.name);
            }
        }
        Ok(_) => println!("  Камеры не найдены (или требуется разрешение macOS)"),
        Err(e) => println!("  Ошибка: {e}"),
    }
    Ok(())
}

fn run_cli_bench_ocr(path: &PathBuf) -> Result<()> {
    let img = image::open(path)
        .with_context(|| format!("не удалось открыть изображение {}", path.display()))?
        .to_rgba8();
    let cfg = AppConfig::load();
    println!(
        "Изображение: {} ({}×{}), языки: {:?}",
        path.display(),
        img.width(),
        img.height(),
        cfg.ocr_languages
    );

    for (name, mode) in [("Fast", OcrMode::Fast), ("Accurate", OcrMode::Accurate)] {
        let res = trivia_ocr::recognize_rgba(&img, mode, &cfg.ocr_languages)?;
        println!(
            "\n--- Apple Vision {name}: {} ms ({} блоков) ---",
            res.elapsed_ms,
            res.parsed.blocks.len()
        );
        println!("{}", res.parsed.raw_text);
    }
    Ok(())
}

fn run_cli_solve(path: &PathBuf) -> Result<()> {
    let img = image::open(path)
        .with_context(|| format!("не удалось открыть изображение {}", path.display()))?
        .to_rgba8();
    let cfg = AppConfig::load();
    let secrets = Secrets::load_effective();

    let ocr = trivia_ocr::recognize_rgba(&img, cfg.ocr_mode, &cfg.ocr_languages)?;
    println!("OCR ({:?}): {} ms", cfg.ocr_mode, ocr.elapsed_ms);
    println!("{}", ocr.parsed.raw_text);

    if ocr.parsed.is_empty() && !cfg.vision_mode {
        println!("\nOCR не обнаружил текст на изображении.");
        return Ok(());
    }

    let active = TriviaEngine::active_slots(&cfg, &secrets);
    if active.is_empty() {
        println!("\nНет настроенного API-ключа OpenRouter. Запустите GUI и откройте Настройки.");
        return Ok(());
    }

    println!("\nЗапуск {} моделей...", active.len());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let engine = TriviaEngine::with_proxy(cfg.proxy_url.as_deref())?;

    rt.block_on(async move {
        let (tx, rx) = async_channel::unbounded();
        let image_jpeg_base64 = if cfg.vision_mode {
            trivia_capture::encode_rgba_to_jpeg_base64(&img, 1024, 80).ok()
        } else {
            None
        };
        let req = SolveRequest {
            parsed: ocr.parsed,
            image_jpeg_base64,
        };
        let eng = engine.clone();
        let cfg_c = cfg.clone();
        let sec_c = secrets.clone();
        tokio::spawn(async move {
            eng.solve(&cfg_c, &sec_c, req, tx).await;
        });

        while let Ok(update) = rx.recv().await {
            match update {
                SolveUpdate::Started { .. } => {}
                SolveUpdate::SlotUpdated(ans) => {
                    if let AnswerStatus::Done = ans.status {
                        println!(
                            "  [{}] {} ({} ms)",
                            ans.label,
                            ans.normalized_choice.as_deref().unwrap_or("?"),
                            ans.latency_ms,
                        );
                    } else if let AnswerStatus::Error(err) = ans.status {
                        println!("  [{}] ОШИБКА ({} ms): {}", ans.label, ans.latency_ms, err);
                    }
                }
                SolveUpdate::Finished {
                    first_answer_ms,
                    elapsed_ms,
                    ..
                } => {
                    println!(
                        "\nГотово: 1-й ответ {:?} ms, всего {} ms",
                        first_answer_ms, elapsed_ms
                    );
                    break;
                }
            }
        }
    });

    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first() {
        match first.as_str() {
            "--list-devices" => return run_cli_list_devices(),
            "--bench-ocr" => {
                let path = args
                    .get(1)
                    .map(PathBuf::from)
                    .context("Usage: quizbreaker --bench-ocr <image-path>")?;
                return run_cli_bench_ocr(&path);
            }
            "--solve" => {
                let path = args
                    .get(1)
                    .map(PathBuf::from)
                    .context("Usage: quizbreaker --solve <image-path>")?;
                return run_cli_solve(&path);
            }
            "--help" | "-h" => {
                println!("QuizBreaker — fast macOS trivia assistant (Rust + GPUI)");
                println!("Flags:");
                println!("  --list-devices        List detected monitors and cameras");
                println!("  --bench-ocr <file>    Benchmark Apple Vision Fast vs Accurate");
                println!("  --solve <file>        Run OCR + active models in CLI");
                return Ok(());
            }
            _ => {}
        }
    }

    let initial_cfg = AppConfig::load();
    let app_rt = Arc::new(AppRuntime::new(initial_cfg.proxy_url.as_deref())?);
    let secrets = Secrets::load_effective();
    app_rt.warm_up(initial_cfg, secrets);

    let (hotkey_tx, hotkey_rx) = async_channel::unbounded::<()>();
    let rt_for_ui = Arc::clone(&app_rt);
    let (quit_hint_tx, quit_hint_rx) = async_channel::bounded::<()>(4);
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(gpui_kit::QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
            runtime::force_macos_dark_appearance();

            let initial_cfg = AppConfig::load();
            let hk_ctrl = HotkeyController::new(&initial_cfg.manual_hotkey, hotkey_tx.clone());
            cx.set_global(hk_ctrl);

            cx.bind_keys([
                gpui_kit::KeyBinding::new("cmd-q", QuitRequested, None),
                gpui_kit::KeyBinding::new(
                    "escape",
                    gpui_kit::base::actions::Cancel,
                    Some("SettingsView"),
                ),
            ]);
            set_app_menu(initial_cfg.ui_language, cx);
            let last_quit_press = Arc::new(std::sync::Mutex::new(None::<std::time::Instant>));
            let quit_tx = quit_hint_tx.clone();
            cx.on_action(move |_: &QuitRequested, cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                    return;
                }
                let now = std::time::Instant::now();
                let mut guard = last_quit_press.lock().unwrap();
                let should_quit = guard
                    .map(|prev| now.duration_since(prev) <= std::time::Duration::from_millis(1500))
                    .unwrap_or(false);
                if should_quit {
                    *guard = None;
                    drop(guard);
                    cx.quit();
                } else {
                    *guard = Some(now);
                    let _ = quit_tx.try_send(());
                }
            });

            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(460.0), px(660.0)),
                    cx,
                ))),
                window_min_size: Some(size(px(420.0), px(540.0))),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some(MAIN_WINDOW_TITLE.into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                kind: WindowKind::Normal,
                focus: true,
                show: true,
                is_movable: true,
                is_resizable: true,
                ..Default::default()
            };

            let rt_c = Arc::clone(&rt_for_ui);
            let hk_rx = hotkey_rx.clone();
            let q_rx = quit_hint_rx.clone();
            gpui_kit::open_window(opts, cx, move |window, cx| {
                let initial_on_top = AppConfig::load().always_on_top;
                let view = cx.new(|cx| MainView::new(rt_c, hk_rx, q_rx, window, cx));
                runtime::set_window_always_on_top(MAIN_WINDOW_TITLE, initial_on_top);
                view
            })
            .detach_and_log_err(cx);
        });

    Ok(())
}
