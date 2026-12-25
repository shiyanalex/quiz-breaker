use trivia_core::RegionRect;

#[cfg(target_os = "macos")]
type RegionCallbackFn = extern "C" fn(
    userdata: *mut std::ffi::c_void,
    accepted: i32,
    monitor_id: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
);

#[cfg(target_os = "macos")]
extern "C" {
    fn trivia_region_picker_show(cb: RegionCallbackFn, userdata: *mut std::ffi::c_void);
}

#[cfg(target_os = "macos")]
extern "C" fn region_trampoline(
    userdata: *mut std::ffi::c_void,
    accepted: i32,
    monitor_id: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) {
    if userdata.is_null() {
        return;
    }
    let closure: Box<Box<dyn FnOnce(Option<RegionRect>) + Send>> =
        unsafe { Box::from_raw(userdata.cast()) };
    let rect = if accepted != 0 && w >= 20 && h >= 20 {
        Some(RegionRect {
            monitor_id: (monitor_id != 0).then_some(monitor_id),
            x,
            y,
            width: w,
            height: h,
        })
    } else {
        None
    };
    closure(rect);
}

/// Opens a persistent native AppKit borderless region picker overlay (hidden via `orderOut`).
pub fn open_region_picker<F>(on_done: F)
where
    F: FnOnce(Option<RegionRect>) + Send + 'static,
{
    #[cfg(target_os = "macos")]
    {
        let boxed: Box<Box<dyn FnOnce(Option<RegionRect>) + Send>> = Box::new(Box::new(on_done));
        let ptr = Box::into_raw(boxed).cast::<std::ffi::c_void>();
        unsafe {
            trivia_region_picker_show(region_trampoline, ptr);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        on_done(None);
    }
}
