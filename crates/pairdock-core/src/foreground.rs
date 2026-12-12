//! Local foreground detection for application shortcuts.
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

#[cfg(windows)]
pub use changes::Changes;

#[cfg(windows)]
mod changes {
    use std::{cell::OnceCell, ptr::null_mut, sync::Arc};
    use tokio::sync::Notify;
    use windows_sys::Win32::{
        Foundation::HWND,
        System::Threading::GetCurrentThreadId,
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetMessageW, MSG, PM_NOREMOVE,
                PeekMessageW, PostThreadMessageW, WINEVENT_OUTOFCONTEXT, WM_QUIT,
            },
        },
    };

    thread_local! {
        static CHANGED: OnceCell<Arc<Notify>> = const { OnceCell::new() };
    }

    unsafe extern "system" fn on_change(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        CHANGED.with(|signal| {
            if let Some(signal) = signal.get() {
                signal.notify_one();
            }
        });
    }

    pub struct Changes(u32);

    impl Changes {
        pub fn start(signal: Arc<Notify>) -> Option<Self> {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                CHANGED.with(|cell| cell.set(signal.clone()).unwrap());
                // SAFETY: out-of-context callbacks run on this thread. Create its message
                // queue before publishing the thread ID and unhook before thread exit.
                unsafe {
                    let mut msg = MSG::default();
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                    let hook = SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        null_mut(),
                        Some(on_change),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    );
                    if hook.is_null() {
                        return;
                    }
                    if tx.send(GetCurrentThreadId()).is_ok() {
                        signal.notify_one();
                        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                            DispatchMessageW(&msg);
                        }
                    }
                    UnhookWinEvent(hook);
                }
            });
            rx.recv().ok().map(Self)
        }
    }

    impl Drop for Changes {
        fn drop(&mut self) {
            // SAFETY: the listener owns a message queue and has no windows.
            unsafe {
                PostThreadMessageW(self.0, WM_QUIT, 0, 0);
            }
        }
    }
}
