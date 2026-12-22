//! Запуск gta_sa.exe: ключи из настроек, подготовка перед стартом (реестр, зависшая игра, libcef).
use crate::settings::Settings;
use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const REFERRER: &str = "utm_source=arz-wiki&utm_medium=launcher";

/// Отпечаток ПК для -userId: sha256(MachineGuid + соль). Не личные данные, повторяется на том же ПК.
pub fn user_id() -> String {
    use sha2::{Digest, Sha256};
    let guid = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Cryptography")
        .and_then(|k| k.get_value::<String, _>("MachineGuid"))
        .unwrap_or_else(|_| "unknown".into());
    hex::encode(Sha256::digest(format!("arz-wiki-launcher:{guid}").as_bytes()))
}

/// Ключи командной строки. Порядок как у официального лаунчера:
/// -c -h <ip> -p <port> -n <ник> [-z пароль] -mem N [опции] -arizona -userId … -cdn … -referrer …
pub fn build_args(s: &Settings, host: &str, port: u16, nick: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["-c", "-h", host, "-p", &port.to_string(), "-n", nick]
        .into_iter()
        .map(String::from)
        .collect();
    if !s.server_password.trim().is_empty() {
        a.push("-z".into());
        a.push(s.server_password.trim().into());
    }
    a.push("-mem".into());
    a.push(s.mem.clamp(512, 4096).to_string());
    if s.opt("old_window") {
        a.push("-old_window".into());
    } else if s.opt("windowed") {
        a.push("-window".into());
    }
    let flags = [
        ("modern_scale", "-modern_scale"),
        ("hdr", "-allow_hdr"),
        ("grass", "-enable_grass"),
        ("new_textures", "-trees_new"),
        ("preload", "-ldo"),
        ("new_auth", "-auth_cef_enable"),
        ("ui_optimize", "-t"),
        ("dialog_ids", "-show_dialog_ids"),
        ("d3dx9_43", "-use_d3dx9_43"),
    ];
    for (k, f) in flags {
        if s.opt(k) {
            a.push(f.into());
        }
    }
    a.push("-arizona".into());
    a.push("-userId".into());
    a.push(user_id());
    let c = (s.cdn.min(1) + 1).to_string();
    a.push("-cdn".into());
    a.push(format!("{c},{c},{c}"));
    a.push("-referrer".into());
    a.push(REFERRER.into());
    a
}

/// Имена exe игры. Счётчик на кнопке «Закрыть» и само закрытие работают по одному списку.
const GAME_EXES: [&str; 3] = ["gta_sa.exe", "gtasa.exe", "gta-sa.exe"];

/// PID всех запущенных копий игры (через снимок процессов Windows, без запуска tasklist).
pub fn game_pids() -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
                if GAME_EXES.contains(&name.as_str()) {
                    out.push(e.th32ProcessID);
                }
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

/// Видимые окна верхнего уровня: процесс, «не отвечает», окно-диалог (класс #32770, им же сделаны MessageBox), заголовок.
struct Win { pid: u32, hung: bool, dialog: bool, title: String }

fn top_windows() -> Vec<Win> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible};
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l as *mut Vec<Win>);
        if IsWindowVisible(h) == 0 {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        let mut buf = [0u16; 256];
        let n = GetClassNameW(h, buf.as_mut_ptr(), 256).max(0) as usize;
        let dialog = String::from_utf16_lossy(&buf[..n]) == "#32770";
        let n = GetWindowTextW(h, buf.as_mut_ptr(), 256).max(0) as usize;
        v.push(Win { pid, hung: IsHungAppWindow(h) != 0, dialog, title: String::from_utf16_lossy(&buf[..n]) });
        1
    }
    let mut v: Vec<Win> = vec![];
    unsafe { EnumWindows(Some(cb), &mut v as *mut Vec<Win> as LPARAM) };
    v
}

/// PID копий игры, у которых есть живое окно (видимое и отвечающее). Их не трогаем — это рабочие твинки.
fn alive_pids(w: &[Win]) -> Vec<u32> {
    w.iter().filter(|x| !x.hung).map(|x| x.pid).collect()
}

/// Игра упала, но процесс висит с окном ошибки («Игра вылетела», ошибка fastman92 и т.п.):
/// у процесса есть только окна-диалоги, а самого окна игры нет. Возвращает (pid, заголовок окна ошибки).
fn crashed(pids: &[u32], w: &[Win]) -> Vec<(u32, String)> {
    pids.iter().filter_map(|&p| {
        let mine: Vec<&Win> = w.iter().filter(|x| x.pid == p).collect();
        let err = mine.iter().find(|x| x.dialog)?;
        mine.iter().all(|x| x.dialog).then(|| (p, err.title.clone()))
    }).collect()
}

fn terminate(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 1) != 0;
        CloseHandle(h);
        ok
    }
}

fn kill_enb() {
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/IM", "enb.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

/// Перед запуском: закрываем только «висящие» копии — без видимого окна или с окном «не отвечает».
/// Рабочие окна с другими аккаунтами остаются. Возвращает, сколько закрыли.
pub fn kill_hung() -> u32 {
    let pids = game_pids();
    if pids.is_empty() {
        return 0;
    }
    let w = top_windows();
    let (alive, dead) = (alive_pids(&w), crashed(&pids, &w));
    let hung: Vec<u32> = pids.into_iter().filter(|p| !alive.contains(p) || dead.iter().any(|d| d.0 == *p)).collect();
    let n = hung.iter().filter(|p| terminate(**p)).count() as u32;
    if game_pids().is_empty() {
        kill_enb();
    }
    n
}

/// Кнопка «Закрыть»: закрывает все копии игры (интерфейс спрашивает подтверждение, если их больше одной).
pub fn kill_all() -> u32 {
    let n = game_pids().into_iter().filter(|p| terminate(*p)).count() as u32;
    kill_enb();
    n
}

#[derive(Serialize)]
pub struct GameState {
    pub count: u32,
    /// Заголовки окон ошибок у копий, которые вылетели, но не закрылись.
    pub crashed: Vec<String>,
}

pub fn game_state() -> GameState {
    let pids = game_pids();
    if pids.is_empty() {
        return GameState { count: 0, crashed: vec![] };
    }
    let w = top_windows();
    GameState { count: pids.len() as u32, crashed: crashed(&pids, &w).into_iter().map(|x| x.1).collect() }
}

/// Сколько запущено копий игры (для счётчика на кнопке «Закрыть»).
pub fn game_count() -> u32 {
    game_pids().len() as u32
}

/// HKCU\Software\SAMP (ник и путь к игре) + исправление GameUX (пустое значение Games),
/// из-за которого Windows иногда долго «думает» перед стартом gta_sa.exe.
pub fn fix_registry(game_exe: &Path, nick: &str) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (samp, _) = hkcu.create_subkey("Software\\SAMP").map_err(|e| e.to_string())?;
    samp.set_value("PlayerName", &nick.to_string()).map_err(|e| e.to_string())?;
    samp.set_value("gta_sa_exe", &game_exe.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;
    let (gx, _) = hkcu
        .create_subkey("Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\GameUX\\ServiceLocation")
        .map_err(|e| e.to_string())?;
    gx.set_value("Games", &String::new()).map_err(|e| e.to_string())?;
    Ok(())
}

/// «Отключить libcef.asi»: переименовываем в libcef.asi.off и обратно. Ничего не удаляем.
pub fn toggle_cef(game_dir: &Path, disable: bool) -> Result<(), String> {
    let on = game_dir.join("libcef.asi");
    let off = game_dir.join("libcef.asi.off");
    if disable && on.exists() {
        std::fs::rename(&on, &off).map_err(|e| e.to_string())?;
    } else if !disable && off.exists() && !on.exists() {
        std::fs::rename(&off, &on).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Загрузчики скриптов. Арту самой Аризоны (cleo, modloader) не трогаем.
const SCRIPT_ASI: [&str; 2] = ["MoonLoader.asi", "SAMPFUNCS.asi"];
/// Своё окончание, чтобы не спутать с тем, что игрок отключил сам (.off).
const SAFE_EXT: &str = ".arzoff";
static SAFE_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Запуск без скриптов: на время игры прячем загрузчики. Возвращает, сколько спрятали.
pub fn scripts_hide(game_dir: &Path) -> Result<u32, String> {
    *SAFE_AT.lock().unwrap() = Some(std::time::Instant::now());
    let mut n = 0;
    for f in SCRIPT_ASI {
        let (on, off) = (game_dir.join(f), game_dir.join(format!("{f}{SAFE_EXT}")));
        if on.exists() {
            std::fs::rename(&on, &off).map_err(|e| format!("{f}: {e}"))?;
            n += 1;
        }
    }
    Ok(n)
}

/// Возвращает спрятанные загрузчики на место.
pub fn scripts_restore(game_dir: &Path) -> u32 {
    let mut n = 0;
    for f in SCRIPT_ASI {
        let (on, off) = (game_dir.join(f), game_dir.join(format!("{f}{SAFE_EXT}")));
        if off.exists() && !on.exists() && std::fs::rename(&off, &on).is_ok() {
            n += 1;
        }
    }
    n
}

/// Игра закрыта — возвращаем загрузчики во всех сборках. Минуту после запуска ждём: процесс мог ещё не появиться.
pub fn scripts_restore_idle(dirs: &[String]) {
    if SAFE_AT.lock().unwrap().map(|t| t.elapsed().as_secs() < 60).unwrap_or(false) {
        return;
    }
    for d in dirs.iter().filter(|d| !d.trim().is_empty()) {
        scripts_restore(Path::new(d.trim()));
    }
}

/// «Автоочистка»: удаляет только логи и дампы падений в корне игры и в moonloader.
pub fn auto_clean(game_dir: &Path) -> u32 {
    let mut n = 0;
    for dir in [game_dir.to_path_buf(), game_dir.join("moonloader")] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if (name.ends_with(".dmp") || name.ends_with(".log") || name == "crashinfo.txt")
                    && e.path().is_file()
                    && std::fs::remove_file(e.path()).is_ok()
                {
                    n += 1;
                }
            }
        }
    }
    n
}

#[derive(Serialize)]
pub struct LaunchResult {
    pub pid: u32,
    pub command: String,
    pub notes: Vec<String>,
}

pub fn game_exe(s: &Settings) -> Result<PathBuf, String> {
    if s.game_dir.trim().is_empty() {
        return Err("Не выбрана папка с игрой".into());
    }
    let exe = Path::new(s.game_dir.trim()).join("gta_sa.exe");
    if !exe.exists() {
        return Err(format!("Не найден {}", exe.display()));
    }
    Ok(exe)
}

pub fn launch(s: &Settings, host: &str, port: u16, nick: &str, safe: bool) -> Result<LaunchResult, String> {
    let exe = game_exe(s)?;
    let dir = exe.parent().unwrap().to_path_buf();
    let mut notes = vec![];
    if s.opt("kill_hung") {
        let n = kill_hung();
        if n > 0 {
            notes.push(format!("закрыли зависшую GTA: {n}"));
        }
    }
    if s.opt("fix_registry") {
        match fix_registry(&exe, nick) {
            Ok(_) => notes.push("реестр SAMP/GameUX исправлен".into()),
            Err(e) => notes.push(format!("реестр: {e}")),
        }
    }
    if let Err(e) = toggle_cef(&dir, s.opt("disable_cef")) {
        notes.push(format!("libcef.asi: {e}"));
    }
    if safe {
        let n = scripts_hide(&dir)?;
        notes.push(if n > 0 { "без MoonLoader и SAMPFUNCS, после игры вернём".into() } else { "MoonLoader и SAMPFUNCS в сборке нет".to_string() });
    } else {
        scripts_restore(&dir);
    }
    if s.opt("auto_clean") {
        notes.push(format!("автоочистка: удалено файлов {}", auto_clean(&dir)));
    }
    let _ = std::fs::write(dir.join("startup.cfg"), format!("{{\"referrer\":\"{REFERRER}\"}}"));

    let args = build_args(s, host, port, nick);
    let child = std::process::Command::new(&exe)
        .args(&args)
        .current_dir(&dir)
        .spawn()
        .map_err(|e| format!("Не удалось запустить игру: {e}"))?;
    if s.opt("high_priority") {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::{SetPriorityClass, HIGH_PRIORITY_CLASS};
        let ok = unsafe { SetPriorityClass(child.as_raw_handle() as _, HIGH_PRIORITY_CLASS) };
        notes.push(if ok != 0 { "высокий приоритет".into() } else { "приоритет не изменён".into() });
    }
    Ok(LaunchResult { pid: child.id(), command: format!("gta_sa.exe {}", args.join(" ")), notes })
}
