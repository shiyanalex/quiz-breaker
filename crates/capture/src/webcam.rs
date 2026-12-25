use crate::{CaptureFailure, CaptureIssue};
use anyhow::{anyhow, Result};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebcamInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPermission {
    NotDetermined,
    Denied,
    Authorized,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn trivia_cam_permission_status() -> i32;
    fn trivia_cam_request_permission();
    fn trivia_cam_list_json() -> *mut c_char;
    fn trivia_cam_free_str(ptr: *mut c_char);
    fn trivia_cam_free_buf(ptr: *mut u8);
    fn trivia_cam_start(device_id: *const c_char) -> i32;
    fn trivia_cam_stop();
    fn trivia_cam_grab_rgba(
        last_seq: u64,
        out_ptr: *mut *mut u8,
        out_w: *mut u32,
        out_h: *mut u32,
        out_seq: *mut u64,
    ) -> i32;
}

pub fn camera_permission_status() -> CameraPermission {
    #[cfg(target_os = "macos")]
    unsafe {
        match trivia_cam_permission_status() {
            2 => CameraPermission::Authorized,
            1 => CameraPermission::Denied,
            _ => CameraPermission::NotDetermined,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        CameraPermission::Denied
    }
}

pub fn request_camera_permission() {
    #[cfg(target_os = "macos")]
    unsafe {
        trivia_cam_request_permission();
    }
}

pub fn list_cameras() -> Result<Vec<WebcamInfo>> {
    #[cfg(target_os = "macos")]
    unsafe {
        let ptr = trivia_cam_list_json();
        if ptr.is_null() {
            return Ok(Vec::new());
        }
        let json = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        trivia_cam_free_str(ptr);
        let list: Vec<WebcamInfo> = serde_json::from_str(&json).unwrap_or_default();
        Ok(list)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(Vec::new())
    }
}

pub struct WebcamSession {
    last_seq: u64,
}

impl WebcamSession {
    pub fn start(device_id: Option<&str>) -> Result<Self> {
        #[cfg(target_os = "macos")]
        {
            match camera_permission_status() {
                CameraPermission::NotDetermined => {
                    request_camera_permission();
                    return Err(CaptureFailure(CaptureIssue::CameraPermissionPending).into());
                }
                CameraPermission::Denied => {
                    return Err(CaptureFailure(CaptureIssue::CameraPermissionDenied).into());
                }
                CameraPermission::Authorized => {}
            }
            let c_id = match device_id {
                Some(id) if !id.is_empty() => Some(CString::new(id)?),
                _ => None,
            };
            let code = unsafe {
                trivia_cam_start(c_id.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()))
            };
            match code {
                0 => Ok(Self { last_seq: 0 }),
                -1 => Err(CaptureFailure(CaptureIssue::CameraNotFound).into()),
                -2 => Err(CaptureFailure(CaptureIssue::CameraPermissionDenied).into()),
                other => Err(anyhow!("Не удалось запустить камеру (код {other})")),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = device_id;
            Err(anyhow!("Вебкамера поддерживается только на macOS"))
        }
    }

    pub fn grab_latest(&mut self) -> Result<Option<RgbaImage>> {
        #[cfg(target_os = "macos")]
        unsafe {
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut w: u32 = 0;
            let mut h: u32 = 0;
            let mut seq: u64 = self.last_seq;
            let status = trivia_cam_grab_rgba(self.last_seq, &mut ptr, &mut w, &mut h, &mut seq);
            if status == 0 {
                return Ok(None);
            }
            if status < 0 || ptr.is_null() {
                return Err(anyhow!("Ошибка чтения кадра камеры (код {status})"));
            }
            let len = (w as usize) * (h as usize) * 4;
            let slice = std::slice::from_raw_parts(ptr, len);
            let data = slice.to_vec();
            trivia_cam_free_buf(ptr);
            self.last_seq = seq;
            Ok(RgbaImage::from_raw(w, h, data))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(None)
        }
    }
}

impl Drop for WebcamSession {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            trivia_cam_stop();
        }
    }
}
