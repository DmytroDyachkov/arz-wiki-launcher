//! Установка лаунчера на ПК: при первом запуске из «Загрузок» он копирует себя в
//! %LOCALAPPDATA%\Programs\arz-wiki-launcher, делает ярлыки на рабочем столе и в «Пуске»,
//! добавляется в «Установленные приложения» Windows и перезапускается уже оттуда.
//! Права администратора не нужны. Настройки лежат отдельно, в %APPDATA%, их установка не трогает.
//! Рядом с exe лежит файл portable.txt — лаунчер работает из своей папки и ничего не ставит.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const EXE: &str = "arz-wiki-launcher.exe";
const NAME: &str = "arz-wiki launcher";
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\arz-wiki-launcher";

/// Проверочный запуск: ARZ_LAUNCHER_HOME — своя папка установки, ARZ_LAUNCHER_LNK_DIR — куда класть ярлыки.
/// Тогда запись в «Установленных приложениях» отдельная, а автозапуск настоящего лаунчера не трогаем.
pub fn test_mode() -> bool {
    std::env::var_os("ARZ_LAUNCHER_HOME").is_some()
}
fn uninstall_key() -> String {
    if test_mode() { format!("{UNINSTALL_KEY}-test") } else { UNINSTALL_KEY.to_string() }
}
fn lnk_dirs() -> String {
    match std::env::var("ARZ_LAUNCHER_LNK_DIR") {
        Ok(d) => format!("@({})", ps_quote(&d)),
        Err(_) => "@([Environment]::GetFolderPath('Desktop'),[Environment]::GetFolderPath('Programs'))".into(),
    }
}
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn home() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("ARZ_LAUNCHER_HOME") {
        return Some(PathBuf::from(h));
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("arz-wiki-launcher"))
}

fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
    n(a) == n(b)
}

/// 0.6.10 > 0.6.9: сравниваем числами.
fn ver(s: &str) -> Vec<u32> {
    s.trim().split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

/// Запущены не из своей папки: ставим себя (если наша версия не старше уже установленной),
/// запускаем установленную копию с теми же ключами и сообщаем, что этому процессу пора выйти.
pub fn from_elsewhere() -> bool {
    let (Ok(cur), Some(home)) = (std::env::current_exe(), home()) else { return false };
    let target = home.join(EXE);
    if same(&cur, &target) || cur.with_file_name("portable.txt").exists() {
        return false;
    }
    let installed = std::fs::read_to_string(home.join("version.txt")).unwrap_or_default();
    let fresh = !target.exists() || ver(VERSION) >= ver(&installed);
    if fresh {
        // установленная копия может быть открыта — тогда просто покажем её окно
        if std::fs::create_dir_all(&home).is_err() || copy_over(&cur, &target).is_err() {
            return false;
        }
        let _ = std::fs::write(home.join("version.txt"), VERSION);
    }
    // --after-update тоже передаём: старая версия ещё закрывается, установленной копии надо её подождать
    let args: Vec<String> = std::env::args().skip(1).collect();
    if std::process::Command::new(&target).args(&args).arg("--installed").spawn().is_err() {
        return false;
    }
    true
}

fn copy_over(from: &Path, to: &Path) -> std::io::Result<()> {
    let tmp = to.with_extension("exe.new");
    std::fs::copy(from, &tmp)?;
    match std::fs::rename(&tmp, to) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Запущены из своей папки: ярлыки (только один раз — удалённый игроком ярлык не возвращаем),
/// запись в «Установленных приложениях», версия и путь автозапуска.
pub fn settle(first: bool) {
    let (Ok(cur), Some(home)) = (std::env::current_exe(), home()) else { return };
    if !same(&cur, &home.join(EXE)) {
        return;
    }
    let _ = std::fs::write(home.join("version.txt"), VERSION);
    let mark = home.join("shortcuts.done");
    if first || !mark.exists() {
        if shortcuts(&cur).is_ok() {
            let _ = std::fs::write(&mark, VERSION);
        }
    }
    register(&cur);
    fix_autostart(&cur);
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn shortcuts(exe: &Path) -> Result<(), String> {
    let exe = exe.to_string_lossy();
    let dir = exe.rsplit_once('\\').map(|x| x.0).unwrap_or("").to_string();
    let script = format!(
        "$w=New-Object -ComObject WScript.Shell; foreach($d in {dirs}){{ $s=$w.CreateShortcut((Join-Path $d {name})); $s.TargetPath={exe}; $s.WorkingDirectory={dir}; $s.IconLocation={exe}+',0'; $s.Description='Кастомный лаунчер Arizona RP от arz-wiki.com'; $s.Save() }}",
        name = ps_quote(&format!("{NAME}.lnk")),
        dirs = lnk_dirs(),
        exe = ps_quote(&exe),
        dir = ps_quote(&dir),
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).into()) }
}

fn register(exe: &Path) {
    let Ok((k, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(uninstall_key()) else { return };
    let e = exe.to_string_lossy().to_string();
    let dir = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let _ = k.set_value("DisplayName", &NAME.to_string());
    let _ = k.set_value("DisplayVersion", &VERSION.to_string());
    let _ = k.set_value("Publisher", &"arz-wiki.com".to_string());
    let _ = k.set_value("DisplayIcon", &e);
    let _ = k.set_value("InstallLocation", &dir);
    let _ = k.set_value("URLInfoAbout", &"https://arz-wiki.com/download-arizona-rp/".to_string());
    let _ = k.set_value("UninstallString", &format!("\"{e}\" --uninstall"));
    let _ = k.set_value("NoModify", &1u32);
    let _ = k.set_value("NoRepair", &1u32);
    let size = std::fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    let _ = k.set_value("EstimatedSize", &size);
}

/// Автозапуск включали, когда лаунчер жил в «Загрузках», — переводим на установленную копию.
fn fix_autostart(exe: &Path) {
    if test_mode() {
        return;
    }
    let Ok(k) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags(crate::RUN_KEY, winreg::enums::KEY_ALL_ACCESS) else { return };
    if let Ok(v) = k.get_value::<String, _>(crate::APP_ID) {
        let want = format!("\"{}\" --tray", exe.display());
        if !v.eq_ignore_ascii_case(&want) {
            let _ = k.set_value(crate::APP_ID, &want);
        }
    }
}

/// «Установленные приложения» → «Удалить»: убираем ярлыки, автозапуск, запись и саму папку (после выхода).
/// Настройки и аккаунты в %APPDATA% остаются — на случай, если лаунчер поставят снова.
pub fn uninstall() {
    let script = format!(
        "foreach($d in {dirs}){{ Remove-Item -LiteralPath (Join-Path $d {name}) -ErrorAction SilentlyContinue }}",
        name = ps_quote(&format!("{NAME}.lnk")),
        dirs = lnk_dirs()
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(uninstall_key());
    if test_mode() {
    } else if let Ok(k) = hkcu.open_subkey_with_flags(crate::RUN_KEY, winreg::enums::KEY_ALL_ACCESS) {
        let _ = k.delete_value(crate::APP_ID);
    }
    if let Some(home) = home() {
        if std::env::current_exe().map(|c| same(&c, &home.join(EXE))).unwrap_or(false) {
            // свой exe удалить, пока он запущен, нельзя: это сделает cmd через пару секунд после выхода
            let _ = std::process::Command::new("cmd")
                .raw_arg(format!("/C ping -n 3 127.0.0.1 >nul & rmdir /S /Q \"{}\"", home.display()))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
    }
}
