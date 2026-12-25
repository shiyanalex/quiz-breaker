use image::{Frame, RgbaImage};
use std::sync::Arc;
use tokio::runtime::Runtime;
use trivia_ai::TriviaEngine;
use trivia_auth::Secrets;
use trivia_core::AppConfig;

pub struct AppRuntime {
    pub rt: Arc<Runtime>,
    pub engine: TriviaEngine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyPane {
    ScreenCapture,
    Camera,
}

impl AppRuntime {
    pub fn new(proxy_url: Option<&str>) -> anyhow::Result<Self> {
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()?,
        );
        let engine = TriviaEngine::with_proxy(proxy_url).or_else(|_| TriviaEngine::new())?;
        Ok(Self { rt, engine })
    }

    pub fn warm_up(&self, config: AppConfig, secrets: Secrets) {
        let engine = self.engine.clone();
        self.rt.spawn(async move {
            engine.warm_up(&config, &secrets).await;
        });
    }
}

/// Smooth Retina-quality downscale (`FilterType::Triangle` compiled at opt-level 3 in `trivia-capture`)
/// + RGBA->BGRA swizzle for preview rendering (runs off UI thread).
pub fn rgba_to_preview_image(
    img: &RgbaImage,
    max_width: u32,
    max_height: u32,
) -> Arc<gpui_kit::RenderImage> {
    let bgra = trivia_capture::downscale_rgba_to_bgra(img, max_width, max_height);
    let frame = Frame::new(bgra);
    Arc::new(gpui_kit::RenderImage::new(smallvec::smallvec![frame]))
}

/// Forces macOS Dark Aqua appearance for the application window chrome and titlebar.
#[cfg(target_os = "macos")]
pub fn force_macos_dark_appearance() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearance, NSAppearanceNameDarkAqua, NSApplication};

    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        if let Some(dark) =
            NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
        {
            app.setAppearance(Some(&dark));
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn force_macos_dark_appearance() {}

/// Sets the macOS NSWindow floating level for the window with the given title.
#[cfg(target_os = "macos")]
pub fn set_window_always_on_top(title: &str, always_on_top: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSFloatingWindowLevel, NSNormalWindowLevel};

    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        let windows = app.windows();
        for w in windows.iter() {
            if w.title().to_string() == title {
                let level = if always_on_top {
                    NSFloatingWindowLevel
                } else {
                    NSNormalWindowLevel
                };
                w.setLevel(level);
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_window_always_on_top(_title: &str, _always_on_top: bool) {}

/// Opens the relevant macOS Privacy & Security System Settings pane.
#[cfg(target_os = "macos")]
pub fn open_macos_privacy_settings(pane: PrivacyPane) {
    let url = match pane {
        PrivacyPane::ScreenCapture => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        PrivacyPane::Camera => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera"
        }
    };
    let _ = std::process::Command::new("open").arg(url).spawn();
}

#[cfg(not(target_os = "macos"))]
pub fn open_macos_privacy_settings(_pane: PrivacyPane) {}

/// Builds a concise localized status string showing which providers have active credentials.
pub fn active_providers_summary(config: &AppConfig, secrets: &Secrets) -> String {
    let slots = TriviaEngine::active_slots(config, secrets);
    crate::i18n::active_models_summary(config.ui_language, &slots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::time::Instant;

    #[test]
    fn preview_downscale_preserves_aspect_and_is_fast() {
        let frame = RgbaImage::from_pixel(1280, 720, Rgba([10, 100, 200, 255]));
        let started = Instant::now();
        let preview = rgba_to_preview_image(&frame, 880, 400);
        let elapsed_ms = started.elapsed().as_millis();
        let sz = preview.size(0);
        // 1280x720 fitted inside 880x400 -> 711x400 (preserving 16:9 aspect).
        assert_eq!(u32::from(sz.width), 711);
        assert_eq!(u32::from(sz.height), 400);
        assert!(elapsed_ms < 50, "downscale too slow: {elapsed_ms}ms");
    }
}
