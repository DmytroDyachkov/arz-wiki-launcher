//! Один лаунчер на ПК: второй запуск показывает окно уже открытого (в том числе свёрнутого в трей).
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

const MUTEX: &str = "Local\\arz-wiki-launcher";
const EVENT: &str = "Local\\arz-wiki-launcher-show";

/// true — мы единственные. wait — сколько ждать закрытия старой версии после обновления.
pub fn acquire(wait: Duration) -> bool {
    let end = std::time::Instant::now() + wait;
    loop {
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, w(MUTEX).as_ptr());
            if h.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
                return true; // описатель держим до конца работы программы
            }
            CloseHandle(h);
            if std::time::Instant::now() >= end {
                AllowSetForegroundWindow(ASFW_ANY);
                let e = CreateEventW(std::ptr::null(), 0, 0, w(EVENT).as_ptr());
                if !e.is_null() {
                    SetEvent(e);
                    CloseHandle(e);
                }
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Ждёт сигнала от второго запуска и показывает окно.
pub fn listen(show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let e = CreateEventW(std::ptr::null(), 0, 0, w(EVENT).as_ptr());
        while !e.is_null() && WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
            show();
        }
    });
}
