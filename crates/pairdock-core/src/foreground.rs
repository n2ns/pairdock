//! Resolve only the foreground executable, on demand at button-down.
#[cfg(windows)]
pub fn executable() -> Option<String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };

    let mut pid = 0;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: pid and the path buffer are writable for the given sizes.
    // The process handle is closed once, before inspecting the result.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() || GetWindowThreadProcessId(window, &mut pid) == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 || GetForegroundWindow() != window {
            return None;
        }
    }
    let path = String::from_utf16(&path[..len as usize]).ok()?;
    Some(path.rsplit('\\').next()?.to_lowercase())
}

#[cfg(not(windows))]
pub fn executable() -> Option<String> {
    None
}
