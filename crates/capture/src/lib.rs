pub mod diff;
pub mod preview;
pub mod region_picker;
pub mod screen;
pub mod webcam;

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureIssue {
    ScreenPermissionDenied,
    CameraPermissionDenied,
    CameraPermissionPending,
    CameraNotFound,
    MonitorDisconnected,
    Other(String),
}

#[derive(Debug, Clone)]
pub struct CaptureFailure(pub CaptureIssue);

impl fmt::Display for CaptureFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            CaptureIssue::ScreenPermissionDenied => write!(f, "Screen Recording permission denied"),
            CaptureIssue::CameraPermissionDenied => write!(f, "Camera permission denied"),
            CaptureIssue::CameraPermissionPending => write!(f, "Camera permission pending"),
            CaptureIssue::CameraNotFound => write!(f, "Camera not found"),
            CaptureIssue::MonitorDisconnected => write!(f, "Selected monitor disconnected"),
            CaptureIssue::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for CaptureFailure {}

pub fn classify_capture_error(err: &anyhow::Error) -> CaptureIssue {
    if let Some(f) = err.downcast_ref::<CaptureFailure>() {
        return f.0.clone();
    }
    CaptureIssue::Other(format!("{err:#}"))
}

pub use diff::{changed_cell_ratio, frame_change_score, text_similarity, AutoTriggerDetector};
pub use preview::{downscale_rgba_to_bgra, encode_rgba_to_jpeg_base64};
pub use region_picker::open_region_picker;
pub use screen::{
    capture_monitor, capture_region, has_screen_capture_permission, list_monitors,
    request_screen_capture_permission, MonitorInfo, RegionCapturer,
};
#[cfg(target_os = "macos")]
pub use screen::ScreenRegionStream;
pub use webcam::{
    camera_permission_status, list_cameras, request_camera_permission, CameraPermission,
    WebcamInfo, WebcamSession,
};
