//! Only receives sanitized records on the diagnostic worker.
use sharecraft::{
    diagnostics::{self, Level},
    state::Settings,
};
pub fn configure(s: &Settings) {
    diagnostics::configure(s.log_level, s.native_logging, emit);
}
#[cfg(windows)]
pub const NAME: &str = "Windows Event Log · Application";
#[cfg(target_os = "macos")]
pub const NAME: &str = "macOS Unified Log · com.sharecraft.desktop";
#[cfg(all(unix, not(target_os = "macos")))]
pub const NAME: &str = "System log · syslog";

#[cfg(windows)]
fn emit(level: Level, line: &str) -> bool {
    use std::ffi::c_void;
    use std::ptr::null;
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegisterEventSourceW(server: *const u16, source: *const u16) -> *mut c_void;
        fn ReportEventW(
            handle: *mut c_void,
            kind: u16,
            category: u16,
            id: u32,
            user: *const c_void,
            count: u16,
            size: u32,
            strings: *const *const u16,
            data: *const c_void,
        ) -> i32;
        fn DeregisterEventSource(handle: *mut c_void) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let name = wide("ShareCraft");
    let text = wide(line);
    let kind = match level {
        Level::Error => 1,
        Level::Warn => 2,
        _ => 4,
    };
    // Both NUL-terminated buffers outlive the synchronous call.
    unsafe {
        let source = RegisterEventSourceW(null(), name.as_ptr());
        if source.is_null() {
            return false;
        }
        let ok = ReportEventW(
            source,
            kind,
            0,
            1000 + level as u32,
            null(),
            1,
            0,
            &text.as_ptr(),
            null(),
        );
        DeregisterEventSource(source);
        ok != 0
    }
}
#[cfg(unix)]
fn emit(level: Level, line: &str) -> bool {
    use std::ffi::{CString, c_char};
    let Ok(text) = CString::new(line) else {
        return false;
    };
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn sharecraft_log(level: u8, line: *const c_char);
        }
        unsafe {
            sharecraft_log(level as u8, text.as_ptr());
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        unsafe extern "C" {
            fn syslog(priority: i32, format: *const c_char, ...);
        }
        // LOG_USER facility and a constant format; no user-controlled format strings.
        let severity = match level {
            Level::Error => 3,
            Level::Warn => 4,
            Level::Info => 6,
            _ => 7,
        };
        unsafe {
            syslog(8 | severity, c"ShareCraft %s".as_ptr(), text.as_ptr());
        }
    }
    true
}
