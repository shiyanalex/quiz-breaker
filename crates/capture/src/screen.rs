use crate::{CaptureFailure, CaptureIssue};
use anyhow::{anyhow, Context, Result};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use trivia_core::RegionRect;
use xcap::{CaptureRegion, FrameReceiver, Monitor, OutputSize, VideoRecorder, VideoRecorderOptions};

#[cfg(target_os = "macos")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub fn has_screen_capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        CGPreflightScreenCaptureAccess()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn request_screen_capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        CGRequestScreenCaptureAccess()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[cfg(target_os = "macos")]
static REQUESTED_SCREEN_PERM: AtomicBool = AtomicBool::new(false);

fn ensure_screen_permission() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        if !has_screen_capture_permission() {
            if !REQUESTED_SCREEN_PERM.swap(true, Ordering::Relaxed) {
                let _ = request_screen_capture_permission();
            }
            return Err(CaptureFailure(CaptureIssue::ScreenPermissionDenied).into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub is_primary: bool,
}

pub fn list_monitors() -> Result<Vec<MonitorInfo>> {
    let monitors = Monitor::all().map_err(|e| anyhow!("Не удалось получить список экранов: {e}"))?;
    let mut out = Vec::with_capacity(monitors.len());
    for m in monitors {
        let id = m.id().unwrap_or(0);
        let name = m
            .friendly_name()
            .or_else(|_| m.name())
            .unwrap_or_else(|_| format!("Display #{id}"));
        let x = m.x().unwrap_or(0);
        let y = m.y().unwrap_or(0);
        let width = m.width().unwrap_or(0);
        let height = m.height().unwrap_or(0);
        let scale_factor = m.scale_factor().unwrap_or(1.0);
        let is_primary = m.is_primary().unwrap_or(false);
        out.push(MonitorInfo {
            id,
            name,
            x,
            y,
            width,
            height,
            scale_factor,
            is_primary,
        });
    }
    Ok(out)
}

fn find_monitor(monitor_id: Option<u32>) -> Result<Monitor> {
    let monitors = Monitor::all().map_err(|e| anyhow!("Не удалось получить список экранов: {e}"))?;
    if monitors.is_empty() {
        return Err(CaptureFailure(CaptureIssue::MonitorDisconnected).into());
    }
    if let Some(id) = monitor_id {
        if let Some(found) = monitors.iter().find(|m| m.id().ok() == Some(id)).cloned() {
            return Ok(found);
        }
        return Err(CaptureFailure(CaptureIssue::MonitorDisconnected).into());
    }
    if let Some(primary) = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .cloned()
    {
        return Ok(primary);
    }
    Ok(monitors.into_iter().next().unwrap())
}

fn clamp_region(monitor: &Monitor, region: &RegionRect) -> Result<(u32, u32, u32, u32)> {
    let mw = monitor.width().context("monitor width unavailable")?;
    let mh = monitor.height().context("monitor height unavailable")?;

    if mw < 16 || mh < 16 {
        return Err(anyhow!("Некорректный размер экрана: {mw}×{mh}"));
    }

    let x = region.x.min(mw.saturating_sub(16));
    let y = region.y.min(mh.saturating_sub(16));
    let w = region.width.max(16).min(mw.saturating_sub(x));
    let h = region.height.max(16).min(mh.saturating_sub(y));
    Ok((x, y, w, h))
}

fn capture_with_monitor(monitor: &Monitor, region: &RegionRect) -> Result<RgbaImage> {
    let (x, y, w, h) = clamp_region(monitor, region)?;
    monitor.capture_region(x, y, w, h).map_err(|e| {
        if !has_screen_capture_permission() {
            CaptureFailure(CaptureIssue::ScreenPermissionDenied).into()
        } else {
            CaptureFailure(CaptureIssue::Other(format!("Ошибка захвата экрана: {e}"))).into()
        }
    })
}

/// Hardware-paced 60 FPS ScreenCaptureKit region stream (macOS) via `xcap::VideoRecorder`.
#[cfg(target_os = "macos")]
pub struct ScreenRegionStream {
    recorder: VideoRecorder,
    rx: FrameReceiver,
    region: RegionRect,
}

#[cfg(target_os = "macos")]
impl ScreenRegionStream {
    pub fn start(region: RegionRect) -> Result<Self> {
        ensure_screen_permission()?;
        let monitor = find_monitor(region.monitor_id)?;
        let (x, y, w, h) = clamp_region(&monitor, &region)?;
        let output_size = if (w as u64) * (h as u64) > 500_000 {
            OutputSize::Logical
        } else {
            OutputSize::Native
        };
        let opts = VideoRecorderOptions::default()
            .fps(60)
            .region(CaptureRegion {
                x,
                y,
                width: w,
                height: h,
            })
            .excludes_own_windows(true)
            .output_size(output_size)
            .channel_capacity(1);

        let (recorder, rx) = monitor
            .video_recorder_with_options(opts)
            .map_err(|e| {
                if !has_screen_capture_permission() {
                    anyhow::Error::from(CaptureFailure(CaptureIssue::ScreenPermissionDenied))
                } else {
                    anyhow!("Не удалось создать ScreenCaptureKit поток: {e}")
                }
            })?;
        recorder.start().map_err(|e| {
            if !has_screen_capture_permission() {
                anyhow::Error::from(CaptureFailure(CaptureIssue::ScreenPermissionDenied))
            } else {
                anyhow!("Не удалось запустить ScreenCaptureKit поток: {e}")
            }
        })?;
        Ok(Self {
            recorder,
            rx,
            region,
        })
    }

    pub fn region(&self) -> RegionRect {
        self.region
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<Option<RgbaImage>> {
        match self.rx.recv_timeout(timeout) {
            Ok(frame) => {
                let img = RgbaImage::from_raw(frame.width, frame.height, frame.raw)
                    .ok_or_else(|| anyhow!("Некорректный буфер кадра ScreenCaptureKit"))?;
                Ok(Some(img))
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                if !has_screen_capture_permission() {
                    Err(CaptureFailure(CaptureIssue::ScreenPermissionDenied).into())
                } else if find_monitor(self.region.monitor_id).is_err() {
                    Err(CaptureFailure(CaptureIssue::MonitorDisconnected).into())
                } else {
                    Err(CaptureFailure(CaptureIssue::Other(
                        "Screen stream disconnected".to_string(),
                    ))
                    .into())
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for ScreenRegionStream {
    fn drop(&mut self) {
        let _ = self.recorder.stop();
    }
}

/// Caches the `xcap::Monitor` handle across preview frames to avoid re-enumerating displays on every tick.
pub struct RegionCapturer {
    cached_id: Option<u32>,
    monitor: Option<Monitor>,
}

impl Default for RegionCapturer {
    fn default() -> Self {
        Self::new()
    }
}

impl RegionCapturer {
    pub fn new() -> Self {
        Self {
            cached_id: None,
            monitor: None,
        }
    }

    pub fn capture(&mut self, region: &RegionRect) -> Result<RgbaImage> {
        ensure_screen_permission()?;
        let had_cache = self.cached_id == region.monitor_id && self.monitor.is_some();
        if !had_cache {
            let mon = find_monitor(region.monitor_id)?;
            self.cached_id = region.monitor_id;
            self.monitor = Some(mon);
        }

        let res = capture_with_monitor(self.monitor.as_ref().unwrap(), region);
        if res.is_err() && had_cache {
            self.monitor = None;
            self.cached_id = None;
            let mon = find_monitor(region.monitor_id)?;
            self.cached_id = region.monitor_id;
            self.monitor = Some(mon);
            return capture_with_monitor(self.monitor.as_ref().unwrap(), region);
        }
        res
    }
}

pub fn capture_region(region: &RegionRect) -> Result<RgbaImage> {
    ensure_screen_permission()?;
    let monitor = find_monitor(region.monitor_id)?;
    capture_with_monitor(&monitor, region)
}

pub fn capture_monitor(monitor_id: Option<u32>) -> Result<RgbaImage> {
    ensure_screen_permission()?;
    let monitor = find_monitor(monitor_id)?;
    monitor.capture_image().map_err(|e| {
        if !has_screen_capture_permission() {
            CaptureFailure(CaptureIssue::ScreenPermissionDenied).into()
        } else {
            CaptureFailure(CaptureIssue::Other(format!("Ошибка захвата экрана: {e}"))).into()
        }
    })
}
