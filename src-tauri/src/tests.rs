//! Проверки на реальных данных. Запуск: cargo test --release -- --nocapture --test-threads=1
use crate::{credentials, extras, launch, mods, news, scripts, self_update, servers, settings::Settings, updater};
use std::path::PathBuf;

fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent("ARZ-Wiki-Launcher/test").build().unwrap()
}

#[test]
fn credentials_roundtrip() {
    let id = format!("selftest-{}", std::process::id());
    credentials::save(&id, "Test_Nick", "пароль-123!").unwrap();
    assert_eq!(credentials::read(&id).unwrap().as_deref(), Some("пароль-123!"));
    credentials::delete(&id);
    assert_eq!(credentials::read(&id).unwrap(), None);
}

#[test]
fn launch_args() {
    let mut s = Settings::default();
    s.opts.insert("windowed".into(), true);
    s.opts.insert("old_window".into(), true);
    s.opts.insert("hdr".into(), true);
    s.server_password = "secret".into();
    let a = launch::build_args(&s, "phoenix.arizona-rp.com", 7777, "Test_Nick");
    let line = a.join(" ");
    println!("{line}");
    assert!(line.starts_with("-c -h phoenix.arizona-rp.com -p 7777 -n Test_Nick -z secret -mem 2048"));
    assert!(a.contains(&"-old_window".into()) && !a.contains(&"-window".into()));
    assert!(a.contains(&"-allow_hdr".into()) && a.contains(&"-modern_scale".into()));
    assert!(a.contains(&"-arizona".into()) && a.contains(&"1,1,1".into()));
    assert_eq!(launch::user_id().len(), 64);
}

#[tokio::test]
async fn servers_live() {
    let l = servers::fetch(&client()).await.unwrap();
    println!("{} серверов из {}", l.servers.len(), l.source);
    assert!(l.servers.len() >= 30);
    let s = &l.servers[0];
    let p = servers::ping(s.number, s.host.clone(), s.port).await;
    println!("{} ({}): ping {:?} через {}", s.name, s.host, p.ms, p.method);
}

#[tokio::test]
async fn manifest_scan_and_download() {
    let c = client();
    let base = updater::cdn_base(0, false);
    let list = updater::manifest(&c, &base, "default").await.unwrap();
    let bytes: u64 = list.iter().map(|e| e.size).sum();
    println!("манифест: {} файлов, {:.1} ГБ", list.len(), bytes as f64 / 1e9);
    assert!(list.len() > 100 && list.iter().all(|e| e.hash.len() == 32 || e.hash.is_empty()));

    // Сверка корневых файлов: работаем с копией, оригинал игры не трогаем.
    let game = match std::env::var("ARZ_TEST_GAME_DIR") { Ok(d) => PathBuf::from(d), Err(_) => { println!("ARZ_TEST_GAME_DIR не задан — пропуск"); return; } };
    let tmp = std::env::temp_dir().join("arz-scan-test");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    if game.exists() {
        for e in list.iter().filter(|e| !e.path.contains('/') && e.size < 30_000_000) {
            let _ = std::fs::copy(game.join(&e.path), tmp.join(&e.path));
        }
    }
    let r = updater::scan(&|_| {}, &tmp, &list, true, &base);
    println!("базовые файлы: всего {}, совпало {}, отличается {}", r.total, r.ok, r.changed.len());
    for c in r.changed.iter().take(8) {
        println!("  {} — {}", c.path, c.reason);
    }

    // Докачка: самый маленький отличающийся файл, с официального CDN, в ту же временную папку.
    let small = list.iter().filter(|e| e.size > 0 && e.size < 200_000).min_by_key(|e| e.size).unwrap();
    let n = updater::download(&|_| {}, &c, &base, &tmp, &list, &[small.path.clone()]).await.unwrap();
    let got = updater::md5_file(&tmp.join(small.path.replace('/', "\\"))).unwrap();
    println!("скачан {} ({} байт), md5 {} = манифест {}", small.path, small.size, got, small.hash);
    assert_eq!(n, 1);
    assert_eq!(got, small.hash);
}

#[test]
fn self_update_signature() {
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).unwrap();
    let k = SigningKey::from_bytes(&seed);
    let pk = hex::encode(k.verifying_key().to_bytes());
    let data = b"launcher exe bytes".to_vec();
    let sha = hex::encode(Sha256::digest(&data));
    let sig = hex::encode(k.sign(&data).to_bytes());
    assert!(self_update::verify(&data, &sha, &sig, &pk).is_ok());
    let mut bad = data.clone();
    bad[0] ^= 1;
    assert!(self_update::verify(&bad, &hex::encode(Sha256::digest(&bad)), &sig, &pk).is_err(), "подменённый файл должен отклоняться");
    assert!(self_update::is_newer("0.2.1", "0.2.0") && self_update::is_newer("0.10.0", "0.9.9") && !self_update::is_newer("0.2.0", "0.2.0"));
    println!("game_count = {}", launch::game_count());
}

#[tokio::test]
async fn self_update_check_live() {
    // На сайте update.json ещё нет: ожидаем «обновлений нет» без ошибки (404) или сетевую ошибку через VPN.
    let r = self_update::check(&client()).await;
    println!("текущая {}, доступно {:?}, ошибка «{}»", r.current, r.available.map(|u| u.version), r.error);
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_all_timing() {
    let l = servers::fetch(&client()).await.unwrap();
    let t = std::time::Instant::now();
    let futs = l.servers.iter().map(|s| servers::ping(s.number, s.host.clone(), s.port));
    let r = futures_util::future::join_all(futs).await;
    let ok = r.iter().filter(|p| p.ms.is_some()).count();
    println!("пинг {} серверов за {:?}, ответили {}", r.len(), t.elapsed(), ok);
}

#[tokio::test(flavor = "multi_thread")]
async fn ping_one_timing() {
    for h in ["tucson.arizona-rp.com", "space.arizona-rp.com"] {
        let t = std::time::Instant::now();
        let p = servers::ping(1, h.into(), 7777).await;
        println!("{h}: {:?} {} за {:?}", p.ms, p.method, t.elapsed());
    }
}

#[test]
fn official_news_parse() {
    let v = serde_json::json!([
        {"gameId": "rodina", "news": [{"title": "не то"}]},
        {"gameId": "arizona", "multipliers": {"donate": 2, "experience": 0}, "news": [
            {"title": "Зима", "imageUrl": "https://cdn.example/a.webp", "url": "https://arizona-rp.com/posts/zima", "date": "1 декабря 2026", "description": "Снег"},
            {"title": "Чужая ссылка", "imageUrl": "http://plain.example/a.webp", "url": "https://evil.example/x", "date": "", "description": ""}
        ]}
    ]);
    let o = crate::news::parse_official(&v);
    assert_eq!(o.news.len(), 2);
    assert_eq!(o.news[0].title, "Зима");
    assert_eq!(o.news[0].url, "https://arizona-rp.com/posts/zima");
    assert_eq!(o.donate, 2.0);
    assert_eq!(o.news[1].url, "https://arizona-rp.com/", "ссылка не на официальный сайт заменяется на главную");
    assert!(o.news[1].image.is_empty(), "картинка не по https отбрасывается");
    assert!(!crate::news::parse_official(&serde_json::json!([])).error.is_empty());
}

#[test]
fn server_bonus_and_icon() {
    let v = serde_json::json!({"arizona": [
        {"number": 2, "name": "Tucson", "ip": "t.example", "port": 7777, "online": 5, "maxplayers": 1000,
         "icon": "https://cdn.example/2.webp", "donateMultiplier": 2, "experienceMultiplier": 4, "plotPoints": [{"online": 7, "time": 100}]},
        {"number": 1, "name": "Phoenix", "ip": "p.example", "port": 7777, "icon": "javascript:alert(1)"}
    ]});
    let l = servers::parse_list(&v);
    assert_eq!((l[0].number, l[0].icon.as_str(), l[0].experience), (1, "", 0.0));
    assert_eq!((l[1].donate, l[1].experience, l[1].plot.clone()), (2.0, 4.0, vec![(100, 7)]));
}

#[test]
fn site_cards_parse() {
    let html = r#"<article class="arz-pc arz-pc--thumb"><a class="arz-pc__img" href="https://arz-wiki.com/a/"><img width="320" src="https://arz-wiki.com/u/a.webp"></a>
        <a class="arz-pc__title" href="https://arz-wiki.com/arz-rp/articles/set/">Сет &#171;Масона&#187;</a><span class="arz-pc__date" title="18.12.2026 21:51">14 часов</span></article>
        <article class="arz-pc"><a class="arz-pc__title" href="https://evil.example/">Чужое</a></article>"#;
    let c = crate::news::parse_cards(html, "arz-pc");
    assert_eq!(c.len(), 1, "чужая ссылка отбрасывается");
    assert_eq!((c[0].title.as_str(), c[0].date.as_str(), c[0].image.as_str()), ("Сет «Масона»", "2026-12-18", "https://arz-wiki.com/u/a.webp"));
}

#[tokio::test]
async fn site_feed_live() {
    let f = crate::news::fetch(&client()).await;
    println!("статей {}, скриптов {}, ошибка «{}»; {:?}", f.news.len(), f.scripts.len(), f.error, f.scripts.first().map(|s| (&s.title, &s.version, &s.date, &s.image)));
    assert!(f.news.len() > 5 && f.news.iter().take(5).all(|n| !n.image.is_empty() && !n.date.is_empty()));
    assert!(f.scripts.len() > 5);
}

#[test]
fn scripts_match() {
    assert_eq!(scripts::call_arg("script_name('Item Dump')\nscript_version_number(8)\nscript_version \"1.1.1\"", "script_version"), "1.1.1");
    assert_eq!(scripts::call_arg("script_name(\"Mimgui Scoreboard [by MTG MODS]\")", "script_name"), "Mimgui Scoreboard [by MTG MODS]");
    assert_eq!(scripts::ver_in("MapIcons2.1"), "2.1");
    assert_eq!(scripts::ver_in("Chat-Calculator v3"), "3");
    assert_eq!(scripts::ver_in("GTA 6 map"), "");
    assert_eq!(scripts::norm("[ARZ] CEF HUD Editor v2.0"), "cefhudeditor");
    assert_eq!(scripts::newer("1.3", "1.2.0"), Some(true));
    assert_eq!(scripts::newer("1.2", "1.2.0"), Some(false));
    assert_eq!(scripts::newer("", "1.0"), None);
    let item = |t: &str, v: &str| news::Item { title: t.into(), version: v.into(), url: "https://arz-wiki.com/x/".into(), ..Default::default() };
    let cat = vec![item("Звонки из таба в 1 клик — Mimgui ScoreBoard", "1.3"), item("SA 3D Map v1.0 — объёмная карта штата", ""), item("Item Dump — выгрузка предметов", "1.0")];
    let local = vec![
        scripts::LocalScript { file: "Mimgui_ScoreBoard.lua".into(), name: "Mimgui Scoreboard [by MTG MODS]".into(), version: "1.2.0".into(), off: false },
        scripts::LocalScript { file: "[ARZ-Wiki] Item Dump.lua".into(), name: "Item Dump".into(), version: "1.0".into(), off: false },
        scripts::LocalScript { file: "sa3dmap.luac".into(), name: String::new(), version: String::new(), off: false },
        scripts::LocalScript { file: "kazik.lua".into(), name: "kazik.lua".into(), version: "0.0.1".into(), off: false },
    ];
    let r = scripts::compare(&local, &cat);
    let st = |f: &str| r.iter().find(|x| x.file == f).unwrap().status.clone();
    assert_eq!(st("Mimgui_ScoreBoard.lua"), "update");
    assert_eq!(st("[ARZ-Wiki] Item Dump.lua"), "ok");
    assert_eq!(st("sa3dmap.luac"), "noversion");
    assert_eq!(st("kazik.lua"), "nosite");
    assert_eq!(r[0].status, "update");
}

#[test]
fn banners_parse() {
    let v = serde_json::json!({"items": [
        {"image": "https://arz-wiki.com/a.webp", "url": "https://t.me/arizona_wiki_chat"},
        {"title": "Без картинки", "url": "https://arz-wiki.com/"},
        {"image": "http://plain.example/a.png", "url": "http://plain.example/"},
        {"title": "Выключен", "url": "https://arz-wiki.com/", "off": true}
    ]});
    let b = news::parse_banners(&v);
    assert_eq!(b.len(), 2);
    assert!(b.iter().all(|x| x.url.starts_with("https://")));
}

#[tokio::test]
async fn scripts_catalog_live() {
    let c = news::scripts_catalog(&client()).await.unwrap();
    let with_ver = c.iter().filter(|x| !x.version.is_empty() || !scripts::ver_in(&x.title).is_empty()).count();
    println!("в каталоге {} скриптов, с версией {}", c.len(), with_ver);
    assert!(c.len() > 100);
    if let Ok(dir) = std::env::var("ARZ_TEST_GAME_DIR") {
        let l = scripts::scan_local(&PathBuf::from(dir)).unwrap();
        for s in scripts::compare(&l, &c).iter().filter(|s| s.status != "nosite") {
            println!("{:9} {:38} у вас {:10} на сайте {:8} {}", s.status, s.file, s.local, s.site, s.title);
        }
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("arz-launcher-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn zip_plan() {
    let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let rel = |v: &[&str]| extras::plan_zip(&n(v)).map(|p| p.into_iter().map(|x| x.1).collect::<Vec<_>>());
    assert_eq!(rel(&["MMT/moonloader/MMT.lua", "MMT/moonloader/lib/a.dll", "MMT/readme.txt"]).unwrap(), ["MMT.lua", "lib/a.dll"]);
    assert_eq!(rel(&["x/MMT.lua", "x/lib/a.lua", "x/other/b.lua", "x/readme.txt"]).unwrap(), ["MMT.lua", "lib/a.lua"]);
    assert_eq!(rel(&["MMT.lua", "../../evil.lua", "C:/evil.lua", "moonloader/../../evil.lua"]).unwrap(), ["MMT.lua"]);
    assert!(rel(&["readme.txt"]).is_err());
}

#[test]
fn script_install_and_toggle() {
    let g = tmp("scripts");
    let ml = g.join("moonloader");
    std::fs::create_dir_all(ml.join("config")).unwrap();
    std::fs::write(ml.join("MMT 1.8.lua"), "old").unwrap();
    std::fs::write(ml.join("config/mmt.ini"), "my settings").unwrap();
    let zip_path = g.join("mmt.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    for (n, d) in [("moonloader/MMT.lua", "new"), ("moonloader/lib/x.lua", "lib"), ("moonloader/config/mmt.ini", "default")] {
        z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, d.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    let r = extras::install_script(&g, "MMT 1.8.lua", &zip_path, "t1").unwrap();
    let rd = |p: &std::path::Path| std::fs::read_to_string(p).unwrap();
    assert_eq!(rd(&ml.join("MMT.lua")), "new");
    assert_eq!(rd(&ml.join("config/mmt.ini")), "my settings");
    assert!(!ml.join("MMT 1.8.lua").exists());
    assert_eq!(rd(&std::path::Path::new(&r.backup).join("MMT 1.8.lua")), "old");
    // тот же файл из браузера с номером копии
    let lua = g.join("MMT (2).lua");
    std::fs::write(&lua, "newer").unwrap();
    extras::install_script(&g, "MMT.lua", &lua, "t2").unwrap();
    assert_eq!(rd(&ml.join("MMT.lua")), "newer");
    // выключить и включить
    extras::script_toggle(&g, "MMT.lua", false).unwrap();
    assert!(!ml.join("MMT.lua").exists());
    let l = scripts::scan_local(&g).unwrap();
    assert!(l.len() == 1 && l[0].off && l[0].file == "MMT.lua");
    extras::script_toggle(&g, "MMT.lua", true).unwrap();
    assert!(ml.join("MMT.lua").exists());
    assert!(extras::script_toggle(&g, "..\\x.lua", false).is_err());
    // «Загрузки»: новые файлы видны, старые нет
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    assert_eq!(extras::new_downloads(&g, now - 60_000).len(), 2);
    assert_eq!(extras::new_downloads(&g, now + 60_000).len(), 0);
    std::fs::remove_dir_all(&g).unwrap();
}

#[test]
fn build_copy_works() {
    use std::sync::atomic::AtomicBool;
    let g = tmp("copy");
    let src = g.join("game");
    std::fs::create_dir_all(src.join("cef/cache")).unwrap();
    std::fs::create_dir_all(src.join("data")).unwrap();
    std::fs::write(src.join("gta_sa.exe"), "exe").unwrap();
    std::fs::write(src.join("data/a.dat"), "data").unwrap();
    std::fs::write(src.join("cef/cache/x"), "cache").unwrap();
    let no = AtomicBool::new(false);
    let dst = g.join(extras::folder_name("Зимняя: 2026?"));
    assert!(dst.ends_with("Зимняя 2026"));
    extras::copy_build(&src, &dst, &no, &|_, _, _| {}).unwrap();
    assert!(dst.join("gta_sa.exe").exists() && dst.join("data/a.dat").exists() && !dst.join("cef").exists());
    assert!(extras::copy_build(&src, &dst, &no, &|_, _, _| {}).is_err()); // папка занята
    assert!(dst.join("gta_sa.exe").exists()); // и не тронута
    assert!(extras::copy_build(&src, &src.join("inside"), &no, &|_, _, _| {}).is_err());
    let d2 = g.join("cancelled");
    assert!(extras::copy_build(&src, &d2, &AtomicBool::new(true), &|_, _, _| {}).is_err());
    assert!(!d2.exists() && src.join("gta_sa.exe").exists());
    std::fs::remove_dir_all(&g).unwrap();
}

#[test]
fn diagnose_game() {
    assert_eq!(extras::diagnose("", 0)[0].level, "bad");
    let e = extras::log_errors("[10:00] (error)\tMMT.lua: bad argument\n[10:01] (system)\tok\n[10:02] (error)\tMMT.lua: again");
    assert_eq!(e, ["MMT.lua"]);
    if let Ok(dir) = std::env::var("ARZ_TEST_GAME_DIR") {
        for c in extras::diagnose(&dir, 0) {
            println!("{:4} {} — {}", c.level, c.title, c.text);
        }
    }
}

#[tokio::test]
async fn tools_live() {
    let t = news::tools(&client()).await.unwrap();
    println!("инструментов: {}", t.len());
    assert!(t.len() >= 10 && t.iter().all(|x| x.url.starts_with("https://arz-wiki.com/")));
}

// ---------- 0.6.0 ----------
fn fresh(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Настоящая установка, но из нескольких файлов: обрыв посреди большого файла, продолжение, варианты текстур.
#[tokio::test]
async fn install_stop_and_resume() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (c, base) = (client(), updater::cdn_base(0, false));
    let all = updater::manifest(&c, &base, "default").await.unwrap();
    let find = |p: &str| all.iter().find(|e| e.path == p).unwrap_or_else(|| panic!("нет {p}")).clone();
    let trees = find("models/trees.img");
    use updater::Kind;
    assert_eq!((trees.src.as_str(), trees.kind), ("models/trees.img_default", Kind::File));
    assert_eq!((find("gta_sa.exe").kind, find("core.asi").kind, find("arizona/LauncherLimits.ini").kind), (Kind::Check, Kind::Check, Kind::Check));
    assert_eq!(find("crashes.cfg").kind, Kind::Res);
    let mut list: Vec<updater::Entry> = all.iter().filter(|e| e.size < 20_000).take(25).cloned().collect();
    list.extend([find("gta_sa.exe"), trees, find("crashes.cfg"), find("$fastman92limitAdjuster.asi")]);
    let dir = fresh("arz-install-test").join("Arizona RP");
    let stop = AtomicBool::new(false);
    let emit = |p: updater::Progress| if p.done > 12_000_000 { stop.store(true, Ordering::Relaxed) };
    let e = updater::install(&emit, &c, &base, &dir, &list, &stop).await.unwrap_err();
    assert_eq!(e, updater::STOPPED);
    assert!(!dir.join("gta_sa.exe").exists() && dir.join(updater::MARK).exists(), "незаконченная установка не похожа на игру");
    assert!(updater::install_dir(&dir.to_string_lossy()).is_ok(), "свою папку можно продолжить");
    let (left, have) = updater::install_left(&dir, &list);
    println!("после остановки: осталось {} из {}, готово {} байт", left.len(), list.len(), have);
    // испорченный недокачанный файл должен перекачаться
    std::fs::write(dir.join("gta_sa.exe.arzpart"), vec![7u8; 5000]).unwrap();
    let top = std::sync::Mutex::new((0u64, 0u64));
    updater::install(&|p| { *top.lock().unwrap() = (p.done, p.total) }, &c, &base, &dir, &list, &AtomicBool::new(false)).await.unwrap();
    for e in &list {
        assert_eq!(updater::md5_file(&dir.join(&e.path)).unwrap(), e.hash, "{}", e.path);
    }
    let t = *top.lock().unwrap();
    assert_eq!(t.0, t.1, "счётчик дошёл до конца");
    assert!(!dir.join(updater::MARK).exists() && updater::install_left(&dir, &list).0.is_empty());
    assert!(updater::install_dir(&dir.to_string_lossy()).is_err(), "готовую игру не перезаписываем");
}

/// Полная установка игры: 10 ГБ, запускается отдельно (ARZ_TEST_INSTALL=папка, cargo test install_full -- --ignored).
#[tokio::test]
#[ignore]
async fn install_full() {
    let dir = updater::install_dir(&std::env::var("ARZ_TEST_INSTALL").unwrap()).unwrap();
    let (c, base) = (client(), updater::cdn_base(0, false));
    let list = updater::manifest(&c, &base, "default").await.unwrap();
    let t = std::time::Instant::now();
    let n = updater::install(&|_| {}, &c, &base, &dir, &list, &Default::default()).await.unwrap();
    println!("скачано файлов {n} из {} за {} с", list.len(), t.elapsed().as_secs());
    let r = updater::scan(&|_| {}, &dir, &list, false, &base);
    assert!(r.changed.is_empty(), "{:?}", r.changed);
    for c in extras::diagnose(&dir.to_string_lossy(), 0) { println!("{} {} — {}", c.level, c.title, c.text); }
}

#[test]
fn install_dir_rules() {
    for bad in ["", "D:\\", "Games", "D:\\Игры\\Arizona", "C:\\Program Files\\Arizona", "D:\\a\\..\\b", "C:\\Windows\\x"] {
        assert!(updater::install_dir(bad).is_err(), "{bad}");
    }
    assert!(updater::install_dir("D:\\Games\\no-such-folder-arz\\").is_ok());
    let d = fresh("arz-install-busy");
    assert!(updater::install_dir(&d.to_string_lossy()).is_ok());
    std::fs::write(d.join("x.txt"), b"1").unwrap();
    assert!(updater::install_dir(&d.to_string_lossy()).is_err());
}

#[test]
fn safe_launch_and_sets() {
    let g = fresh("arz-safe-test");
    let ml = g.join("moonloader");
    std::fs::create_dir_all(&ml).unwrap();
    for f in ["MoonLoader.asi", "SAMPFUNCS.asi", "cleo.asi"] { std::fs::write(g.join(f), b"x").unwrap(); }
    assert_eq!(launch::scripts_hide(&g).unwrap(), 2);
    assert!(!g.join("MoonLoader.asi").exists() && g.join("cleo.asi").exists());
    launch::scripts_restore_idle(&[g.to_string_lossy().to_string()]);
    assert!(!g.join("MoonLoader.asi").exists(), "первую минуту не возвращаем: игра ещё запускается");
    assert_eq!(launch::scripts_restore(&g), 2);
    assert!(g.join("MoonLoader.asi").exists() && g.join("SAMPFUNCS.asi").exists());

    for f in ["a.lua", "b.lua", "c.lua.off"] { std::fs::write(ml.join(f), b"--").unwrap(); }
    assert_eq!(extras::apply_set(&g, Some(&["B.lua".into(), "c.lua".into()])).unwrap(), (2, 1));
    assert!(ml.join("a.lua.off").exists() && ml.join("b.lua").exists() && ml.join("c.lua").exists());
    assert_eq!(extras::apply_set(&g, None).unwrap(), (3, 0));
    assert_eq!(extras::apply_set(&g, Some(&[])).unwrap(), (0, 3));
}

#[test]
fn shots_get_tags() {
    use crate::sessions::{tag, Session, Sessions};
    let shot = |time, dir: &str| extras::Shot { path: String::new(), name: String::new(), time, kind: "f8".into(), dir: dir.into(), nick: String::new(), server: String::new(), build: String::new() };
    let ses = |start, end, nick: &str, dir: &str| Session { pid: 1, start, end, nick: nick.into(), server: "Tucson".into(), build: "Зимняя".into(), dir: dir.into() };
    let list = [ses(1_000_000, 2_000_000, "Aa_Bb", "D:\\g1"), ses(1_500_000, 3_000_000, "Cc_Dd", "D:\\g2")];
    let mut s = [shot(1_200_000, ""), shot(1_700_000, ""), shot(1_700_000, "D:\\g2\\"), shot(9_000_000, "")];
    tag(&mut s, &list);
    assert_eq!((s[0].nick.as_str(), s[0].server.as_str(), s[0].build.as_str()), ("Aa_Bb", "Tucson", "Зимняя"));
    assert_eq!((s[1].nick.as_str(), s[1].server.as_str()), ("", "Tucson"), "два ника сразу — ник не угадываем");
    assert_eq!(s[2].nick, "Cc_Dd");
    assert_eq!(s[3].server, "");
    // журнал переживает перезапуск лаунчера
    let p = fresh("arz-ses-test").join("sessions.json");
    Sessions::load(p.clone()).add(ses(5, 5, "Aa_Bb", "D:\\g1"));
    Sessions::load(p.clone()).tick(&[1], 90_000);
    assert_eq!(Sessions::load(p).list.lock().unwrap()[0].end, 90_000);
}

#[test]
fn settings_move_to_new_pc() {
    use crate::settings::*;
    use crate::transfer;
    let g = fresh("arz-move-test");
    std::fs::write(g.join("gta_sa.exe"), b"x").unwrap();
    let b = |id: &str, name: &str, dir: &str| Build { id: id.into(), name: name.into(), dir: dir.into(), sets: vec![ScriptSet { name: "Капт".into(), files: vec!["a.lua".into()] }], ..Default::default() };
    let a = |id: &str, nick: &str, build: &str| Account { id: id.into(), nick: nick.into(), server: 5, build: build.into(), has_password: true, ..Default::default() };
    let old = Settings { nick: "Aa_Bb".into(), server_password: "secret".into(), accounts: vec![a("1", "Aa_Bb", "b1"), a("2", "Cc_Dd", "b2")], builds: vec![b("b1", "Основная", &g.to_string_lossy()), b("b2", "Летняя", "Z:\\нет")], favorites: vec![3], ..Default::default() };
    let f = g.join("s.json");
    std::fs::write(&f, serde_json::to_vec(&transfer::export(&old, [("snow".to_string(), false)].into())).unwrap()).unwrap();
    let txt = std::fs::read_to_string(&f).unwrap();
    assert!(!txt.contains("secret") && !txt.contains("\"has_password\":true"), "пароли в файл не попадают");
    let p = transfer::read(&f).unwrap();
    assert_eq!(p.ui.get("snow"), Some(&false));
    let mut s = Settings { accounts: vec![a("9", "Aa_Bb", "")], favorites: vec![1], ..Default::default() };
    let mut n = 0;
    let r = transfer::merge(&mut s, p.settings, &mut || { n += 1; format!("n{n}") });
    assert_eq!(r, transfer::Report { accounts: 1, builds: 1, skipped: vec!["Летняя".into()] });
    assert_eq!((s.accounts.len(), s.accounts[0].has_password, s.accounts[0].build.as_str()), (2, true, "n1"));
    assert_eq!((s.accounts[1].has_password, s.accounts[1].build.as_str()), (false, ""));
    assert_eq!((s.favorites.clone(), s.builds[0].sets.len()), (vec![1, 3], 1));
    std::fs::write(&f, b"{\"a\":1}").unwrap();
    assert!(transfer::read(&f).is_err());
}

// ---------- 0.6.2: check / res / delete как у официального лаунчера ----------
#[tokio::test]
async fn scan_check_res_delete() {
    use updater::{Entry, Kind};
    let dir = fresh("arz-scan-kinds");
    let md5 = |b: &[u8]| { use md5::Digest; hex::encode(md5::Md5::digest(b)) };
    let e = |path: &str, body: &[u8], kind: Kind| Entry { path: path.into(), src: path.into(), size: body.len() as u64, hash: md5(body), date_change: 1, kind };
    std::fs::create_dir_all(dir.join("arizona")).unwrap();
    std::fs::create_dir_all(dir.join("data/maps")).unwrap();
    std::fs::write(dir.join("core.asi"), b"old core").unwrap();          // check: другой хеш — обновить
    std::fs::write(dir.join("arizona/LauncherLimits.ini"), b"limit=111").unwrap(); // check, тот же размер
    std::fs::write(dir.join("crashes.cfg"), b"my own settings").unwrap(); // res: свой файл игрока не трогаем
    std::fs::write(dir.join("data/maps/old.ipl"), b"x").unwrap();       // delete: старый файл карты
    let list = vec![
        e("core.asi", b"new core", Kind::Check),
        e("arizona/LauncherLimits.ini", b"limit=255", Kind::Check),
        e("crashes.cfg", b"default", Kind::Res),
        e("mouse.png", b"png", Kind::Res),
        Entry { path: "data/maps/old.ipl".into(), src: "data/maps/old.ipl".into(), size: 0, hash: String::new(), date_change: 0, kind: Kind::Delete },
        Entry { path: "data/maps/gone.ipl".into(), src: "data/maps/gone.ipl".into(), size: 0, hash: String::new(), date_change: 0, kind: Kind::Delete },
    ];
    let r = updater::scan(&|_| {}, &dir, &list, false, "test");
    let got: Vec<(&str, &str)> = r.changed.iter().map(|c| (c.path.as_str(), c.reason.as_str())).collect();
    println!("{got:?}");
    assert_eq!(got, vec![("core.asi", "другой хеш"), ("arizona/LauncherLimits.ini", "другой хеш"), ("mouse.png", "нет файла"), ("data/maps/old.ipl", "старый файл, удалить")]);
    assert_eq!(r.ok, 2);
    let base = only_root(updater::scan(&|_| {}, &dir, &list, true, "test"));
    assert_eq!(base, vec!["core.asi", "mouse.png"]);
    // удаление идёт без сети
    let n = updater::download(&|_| {}, &client(), "http://127.0.0.1:9", &dir, &list, &["data/maps/old.ipl".to_string()]).await.unwrap();
    assert_eq!(n, 1);
    assert!(!dir.join("data/maps/old.ipl").exists());
    // при установке с нуля записи delete не качаются
    let (left, _) = updater::install_left(&dir, &list);
    assert!(left.iter().all(|e| e.kind != Kind::Delete));
    let _ = std::fs::remove_dir_all(&dir);
}

fn only_root(r: updater::ScanReport) -> Vec<String> {
    r.changed.into_iter().map(|c| c.path).collect()
}

// ---------- 0.6.3: журнал MoonLoader, вылеты, моды, файл сборки, каталог ----------
#[test]
fn ml_log_parse() {
    let t = "[08:25:33.196446] (system)\tLoading script 'D:\\Games\\arizona\\moonloader\\[JF] Vice City Dollar.lua'...\n\
[08:25:38.496348] (debug)\tNew script: 1B4CCD44\n\
[08:25:38.669450] (error)\tVice City Dollar: ...arizona\\moonloader\\[JF] Vice City Dollar.lua:508: stack index 3, expected number, received nil\n\
stack traceback:\n\
\t[C]: in function '__newindex'\n\
[08:25:38.672016] (error)\tVice City Dollar: Script died due to an error. (1B4CCD44)\n\
[08:25:39.000000] (system)\tLoading script 'D:\\Games\\arizona\\moonloader\\ok.lua'...\n\
[08:25:39.100000] (system)\tGood Script: Loaded successfully.\n\
[08:26:00.000000] (error)\tskachka.lua: attempt to index nil value\n";
    let l = mods::parse_ml(t);
    assert_eq!(l.loaded, 1);
    assert_eq!(l.scripts.len(), 2);
    let v = &l.scripts[0];
    assert_eq!((v.name.as_str(), v.errors, v.died), ("Vice City Dollar", 1, true));
    assert_eq!(v.file, "", "файл не загрузился — имени файла в строке «Loaded» нет");
    assert!(v.first.contains(":508:") && v.first.contains("stack traceback"));
    assert_eq!(l.scripts[1].file, "skachka.lua");
}

#[test]
fn crash_parse() {
    let off: std::collections::HashSet<String> = mods::OFFICIAL_ASI.iter().map(|s| s.to_string()).collect();
    let t = "Crash at: 0x004C87B6: c0000005\nTrace 0: 4c87b6 -> gta_sa.exe::CVehicleModelInfo::LoadEnvironmentMaps\nTrace 1: 5b8f30 -> gta_sa.exe::CVehicleModelInfo::SetupCommonData\n";
    let c = mods::parse_crash(t, &off, &|_| true);
    assert_eq!(c.frames.len(), 2);
    assert!(c.suspects.is_empty() && c.action == "files" && c.hint.contains("машин") && c.reason.contains("нарушение"));
    let t2 = "Crash at: 0x006FE144: c0000005\nTrace 0: 6fe144 -> gta_sa.exe::CCustomRoadsignMgr::Initialise\nTrace 1: 0x6A967A78 in core.asi + 0x57A78\nTrace 2: 0x10001234 in skygfx.asi + 0x1234\n";
    let c = mods::parse_crash(t2, &off, &|m| m == "skygfx.asi");
    assert_eq!(c.suspects, vec!["skygfx.asi"]);
    assert_eq!(c.action, "mods");
    let t3 = "Crash at: 0x1: c0000005\nTrace 0: 0x2 in MoonLoader.asi + 0x10\n";
    assert_eq!(mods::parse_crash(t3, &off, &|_| true).action, "safe");
}

#[test]
fn root_mods_toggle() {
    let dir = fresh("arz-root-mods");
    for f in ["core.asi", "MoonLoader.asi", "skygfx.asi", "#AntiAFK.asi", "readme.txt"] {
        std::fs::write(dir.join(f), b"x").unwrap();
    }
    let off: std::collections::HashSet<String> = mods::OFFICIAL_ASI.iter().map(|s| s.to_string()).collect();
    let names = |d: &std::path::Path| mods::root_mods(d, &off).into_iter().map(|m| (m.file, m.on)).collect::<Vec<_>>();
    assert_eq!(names(&dir), vec![("#AntiAFK.asi".to_string(), true), ("skygfx.asi".to_string(), true)]);
    mods::mod_toggle(&dir, "skygfx.asi", false).unwrap();
    assert!(dir.join("skygfx.asi.arzoff").exists() && !dir.join("skygfx.asi").exists());
    assert_eq!(names(&dir)[1], ("skygfx.asi".to_string(), false));
    mods::mod_toggle(&dir, "skygfx.asi", true).unwrap();
    assert!(dir.join("skygfx.asi").exists());
    assert!(mods::mod_toggle(&dir, "..\\x.asi", false).is_err() && mods::mod_toggle(&dir, "MoonLoader.asi", false).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_file_roundtrip() {
    use updater::{Entry, Kind};
    let src = fresh("arz-export-src");
    let put = |p: &str, b: &[u8]| { let f = src.join(p); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, b).unwrap(); };
    put("gta_sa.exe", b"official");
    put("data/weapon.dat", b"modded weapons");
    put("moonloader/MyScript.lua", b"script_name('x')");
    put("moonloader/config/autologin.ini", b"password=secret");
    put("moonloader/moonloader.log", b"log");
    put("cef/cache/a.bin", b"cache");
    put("skygfx.asi", b"mod");
    let e = |p: &str| Entry { path: p.into(), src: p.into(), size: 1, hash: String::new(), date_change: 0, kind: Kind::File };
    let list = vec![e("gta_sa.exe"), e("data/weapon.dat")];
    let changed: std::collections::HashSet<String> = ["data/weapon.dat".to_string()].into();
    let mut plan: Vec<String> = mods::export_plan(&src, &list, &changed, false, true).into_iter().map(|p| p.path).collect();
    plan.sort();
    assert_eq!(plan, vec!["data/weapon.dat", "moonloader/MyScript.lua", "skygfx.asi"], "без конфигов с паролями, логов и кеша");
    let with_cfg = mods::export_plan(&src, &list, &changed, true, false);
    assert!(with_cfg.iter().any(|p| p.path == "moonloader/config/autologin.ini") && !with_cfg.iter().any(|p| p.path == "data/weapon.dat"));
    let picks = mods::export_plan(&src, &list, &changed, false, true);
    let out = fresh("arz-export-out").join("Моя сборка.arzbuild");
    let meta = mods::Meta { format: 1, name: "Моя сборка".into(), author: "Tester".into(), ..Default::default() };
    let stop = std::sync::atomic::AtomicBool::new(false);
    mods::export_zip(&src, &picks, &meta, &out, &stop, &|_, _| {}).unwrap();
    let info = mods::import_info(&out).unwrap();
    assert_eq!((info.meta.name.as_str(), info.files, info.scripts, info.programs.clone()), ("Моя сборка", 3, 1, vec!["skygfx.asi".to_string()]));
    let dst = fresh("arz-import-dst");
    std::fs::write(dst.join("gta_sa.exe"), b"official").unwrap();
    assert_eq!(mods::import_unpack(&out, &dst, &stop, &|_, _| {}, None).unwrap(), 3);
    assert_eq!(std::fs::read(dst.join("data/weapon.dat")).unwrap(), b"modded weapons");
    assert!(dst.join("moonloader/MyScript.lua").exists() && !dst.join("arzbuild.json").exists());
    // архив с выходом из папки не принимаем
    let bad = fresh("arz-export-bad").join("bad.arzbuild");
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file(mods::META, o).unwrap();
        std::io::Write::write_all(&mut z, br#"{"format":1,"name":"x"}"#).unwrap();
        z.start_file("../evil.asi", o).unwrap();
        std::io::Write::write_all(&mut z, b"x").unwrap();
        z.finish().unwrap();
    }
    assert!(mods::import_info(&bad).is_err());
    assert!(mods::import_info(&src.join("gta_sa.exe")).is_err(), "не zip");
    for d in ["arz-export-src", "arz-export-out", "arz-import-dst", "arz-export-bad"] {
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(d));
    }
}

#[tokio::test]
async fn catalog_live() {
    assert!(mods::valid_repo("user/my-build") && !mods::valid_repo("a/b/c") && !mods::valid_repo("../x") && !mods::valid_repo("a/.."));
    let l = mods::catalog(&client()).await.unwrap();
    println!("сборок в каталоге: {}", l.len());
    assert!(l.iter().all(|x| mods::valid_repo(&x.repo) || mods::ok_file(&x.file)));
    // в репозитории лаунчера файла .arzbuild нет — должна быть понятная ошибка, а не паника
    let e = mods::latest_asset(&client(), "DmytroDyachkov/arz-wiki-launcher").await.unwrap_err();
    assert!(e.contains(".arzbuild"), "{e}");
    // скачивание выпуска с GitHub (через редирект на objects.githubusercontent.com)
    let a = mods::Asset { url: "https://github.com/DmytroDyachkov/arz-wiki-launcher/releases/download/v0.6.2/update.json".into(), name: "update.json".into(), size: 1000, tag: "v0.6.2".into() };
    let to = fresh("arz-cat-dl").join("x.arzbuild");
    let last = std::sync::Mutex::new(0u64);
    mods::download(&client(), &a, &to, &|d, _| *last.lock().unwrap() = d).await.unwrap();
    let body = std::fs::read_to_string(&to).unwrap();
    assert!(body.contains("\"version\"") && *last.lock().unwrap() == body.len() as u64);
    let _ = std::fs::remove_dir_all(to.parent().unwrap());
}

#[test]
fn plain_zip_import() {
    use std::io::Write;
    let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(mods::zip_prefix(&n(&["Моя сборка/moonloader/a.lua", "Моя сборка/skygfx.asi"])), "Моя сборка/");
    assert_eq!(mods::zip_prefix(&n(&["a/b/moonloader/a.lua", "a/b/cleo/x.cs"])), "a/b/");
    assert_eq!(mods::zip_prefix(&n(&["moonloader/a.lua"])), "", "папку игры не отрезаем");
    assert_eq!(mods::zip_prefix(&n(&["moonloader/a.lua", "skygfx.asi"])), "");

    let d = fresh("arz-plain-zip");
    let file = d.join("Зимняя сборка.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    for (p, b) in [("Сборка/moonloader/a.lua", "script"), ("Сборка/skygfx.asi", "mod"), ("Сборка/gta_sa.exe", "old client"), ("Сборка/moonloader/moonloader.log", "log"), ("Сборка/models/gta3.img", "textures")] {
        z.start_file(p, o).unwrap();
        z.write_all(b.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    let i = mods::import_info(&file).unwrap();
    assert!(i.plain && i.files == 3 && i.skipped == 2 && i.scripts == 1, "{i:?}");
    assert_eq!(i.programs, vec!["skygfx.asi".to_string()]);
    assert_eq!(i.meta.name, "Зимняя сборка");
    let game = d.join("game");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("gta_sa.exe"), "new client").unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    assert_eq!(mods::import_unpack(&file, &game, &cancel, &|_, _| {}, None).unwrap(), 3);
    assert_eq!(std::fs::read_to_string(game.join("moonloader/a.lua")).unwrap(), "script");
    assert_eq!(std::fs::read_to_string(game.join("models/gta3.img")).unwrap(), "textures");
    assert_eq!(std::fs::read_to_string(game.join("gta_sa.exe")).unwrap(), "new client", "клиент Аризоны из архива не берём");
    assert!(!game.join("moonloader/moonloader.log").exists() && !game.join("Сборка").exists());

    // архив с путём наружу отклоняем
    let bad = d.join("bad.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
    z.start_file("../evil.asi", o).unwrap();
    z.write_all(b"x").unwrap();
    z.finish().unwrap();
    assert!(mods::import_info(&bad).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn catalog_list_parse() {
    let v: serde_json::Value = serde_json::from_str(r#"{"builds":[
        {"name":"Зимняя","author":"Vasya","description":"снег","file":"https://github.com/a/b/releases/download/v1/w.zip","image":"https://raw.githubusercontent.com/a/b/main/p.png","size":123,"tags":["зима","слабый ПК"]},
        {"name":"Из репозитория","repo":"user/my-build"},
        {"name":"Плохая ссылка","file":"http://evil.example/x.zip"},
        {"name":"","file":"https://github.com/a/b/x.zip"},
        {"name":"Чужой диск","file":"https://disk.yandex.ru/d/xxx"}
    ]}"#).unwrap();
    let l = mods::parse_list(&v);
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(l[0].id == "list:0" && l[0].owner == "Vasya" && l[0].size == 123 && l[0].tags.len() == 2 && l[0].repo.is_empty());
    assert!(l[1].file.is_empty() && l[1].repo == "user/my-build" && l[1].image.contains("opengraph") && l[1].url == "https://github.com/user/my-build");
    assert!(mods::ok_file("https://arz-wiki.com/launcher/builds/a.zip") && !mods::ok_file("https://github.com/") && !mods::ok_file("https://github.com.evil.ru/a.zip"));
}

/// Точка отката: установка модов поверх сборки возвращается назад целиком.
#[test]
fn snapshot_rollback() {
    use crate::care;
    use std::io::Write;
    let d = fresh("arz-snap");
    let game = d.join("game");
    std::fs::create_dir_all(game.join("moonloader")).unwrap();
    std::fs::write(game.join("moonloader/a.lua"), "old script").unwrap();
    std::fs::write(game.join("keep.asi"), "mine").unwrap();
    let file = d.join("mods.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    for (p, b) in [("moonloader/a.lua", "new script"), ("moonloader/lib/x.lua", "lib"), ("new.asi", "mod")] {
        z.start_file(p, o).unwrap();
        z.write_all(b.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut snap = care::SnapWriter::new(&game, "Установка «Тест»", 1000);
    assert_eq!(mods::import_unpack(&file, &game, &cancel, &|_, _| {}, Some(&mut snap)).unwrap(), 3);
    assert!(snap.finish().unwrap());
    assert_eq!(std::fs::read_to_string(game.join("moonloader/a.lua")).unwrap(), "new script");
    let l = care::snaps(&game);
    assert!(l.len() == 1 && l[0].id == "1000" && l[0].replaced == 1 && l[0].added == 2 && l[0].size > 0, "{l:?}");
    assert!(care::restore(&game, "../1000").is_err() && care::restore(&game, "7").is_err());
    assert_eq!(care::restore(&game, "1000").unwrap(), (1, 2));
    assert_eq!(std::fs::read_to_string(game.join("moonloader/a.lua")).unwrap(), "old script");
    assert!(!game.join("new.asi").exists() && !game.join("moonloader/lib").exists() && game.join("keep.asi").exists());
    assert!(care::snaps(&game).is_empty() && !game.join(care::BACKUP_DIR).exists());
    // держим только три точки, откатить можно только свежую
    for t in [1u64, 2, 3, 4] {
        std::fs::write(game.join("keep.asi"), format!("v{t}")).unwrap();
        let mut s = care::SnapWriter::new(&game, "x", t);
        s.before_write("keep.asi").unwrap();
        std::fs::write(game.join("keep.asi"), "after").unwrap();
        s.finish().unwrap();
    }
    let ids: Vec<String> = care::snaps(&game).into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["4", "3", "2"]);
    assert!(care::restore(&game, "3").is_err());
    care::restore(&game, "4").unwrap();
    assert_eq!(std::fs::read_to_string(game.join("keep.asi")).unwrap(), "v4");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn builds_compare() {
    use crate::care;
    let d = fresh("arz-compare");
    let (a, b) = (d.join("a"), d.join("b"));
    for g in [&a, &b] {
        std::fs::create_dir_all(g.join("moonloader")).unwrap();
        std::fs::create_dir_all(g.join("cleo")).unwrap();
        std::fs::write(g.join("same.asi"), "1").unwrap();
        std::fs::write(g.join("bass.dll"), "lib").unwrap();
    }
    std::fs::write(a.join("moonloader/helper.lua"), "script_name('Helper')\nscript_version('1.0')").unwrap();
    std::fs::write(b.join("moonloader/helper.lua"), "script_name('Helper')\nscript_version('2.0')").unwrap();
    std::fs::write(a.join("only_a.asi.arzoff"), "x").unwrap();
    std::fs::write(b.join("cleo/radar.cs"), "xx").unwrap();
    std::fs::create_dir_all(b.join("modloader/Snow/models")).unwrap();
    std::fs::write(b.join("modloader/Snow/models/a.txd"), "12345").unwrap();
    let la = care::mod_list(&a);
    assert!(la.iter().any(|m| m.rel == "only_a.asi" && m.off) && !la.iter().any(|m| m.rel == "bass.dll"), "{la:?}");
    let r = care::compare(&la, &care::mod_list(&b));
    let got: Vec<(String, String)> = r.rows.iter().map(|x| (x.rel.clone(), x.kind.clone())).collect();
    assert_eq!(got, [("cleo/radar.cs", "b"), ("modloader/Snow/", "b"), ("moonloader/helper.lua", "diff"), ("only_a.asi", "a")].map(|(x, y)| (x.to_string(), y.to_string())));
    let h = r.rows.iter().find(|x| x.kind == "diff").unwrap();
    assert!(h.ver_a == "1.0" && h.ver_b == "2.0" && r.same == 1 && r.rows[1].size_b == 5, "{r:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn junk_scan_clean() {
    use crate::care;
    let d = fresh("arz-junk");
    let (game, cache) = (d.join("game"), d.join("cache"));
    for p in ["moonloader", "cef/cache/a", "crashlog", "models", "_arzwiki_backup/5/files"] {
        std::fs::create_dir_all(game.join(p)).unwrap();
    }
    std::fs::create_dir_all(&cache).unwrap();
    for (p, b) in [("arizona.log", "12"), ("moonloader/moonloader.log", "123"), ("cef/!CEFLOG.1.2.txt", "1"), ("crashlog/c.txt", "1234"), ("cef/cache/a/data_0", "12345"),
        ("models/gta3.img.arzpart", "123456"), ("_arzwiki_backup/5/info.json", "{}"), ("gta_sa.exe", "game"), ("moonloader/a.lua", "s"), ("cef/libcef.dll", "lib"), ("moonloader/notes.txt", "t")] {
        std::fs::write(game.join(p), b).unwrap();
    }
    std::fs::write(cache.join("list_0.zip"), "1234567").unwrap();
    let s = care::junk_scan(&game, &cache);
    let got: Vec<(&str, usize, u64, bool)> = s.iter().map(|j| (j.key.as_str(), j.files, j.size, j.on)).collect();
    assert_eq!(got, [("logs", 4, 10, true), ("cef", 1, 5, true), ("parts", 1, 6, true), ("backup", 1, 2, false), ("dl", 1, 7, true)]);
    assert_eq!(care::junk_clean(&game, &cache, &["logs".into(), "cef".into(), "parts".into(), "dl".into(), "nope".into()]), (7, 28));
    for keep in ["gta_sa.exe", "moonloader/a.lua", "cef/libcef.dll", "moonloader/notes.txt", "_arzwiki_backup/5/info.json"] {
        assert!(game.join(keep).exists(), "{keep}");
    }
    assert!(!game.join("cef/cache/a").exists() && !game.join("arizona.log").exists() && !cache.join("list_0.zip").exists());
    assert_eq!(care::junk_clean(&game, &cache, &["backup".into()]), (1, 2));
    assert!(!game.join(care::BACKUP_DIR).exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn game_cfg_patch() {
    use crate::care;
    let text = "fontsize=0\r\naudioproxyoff=0\r\nmulticore=1\r\nfpslimit=0\r\nfontface=Arial\r\n";
    let v = care::parse_cfg(text);
    assert!(v["fpslimit"] == 0 && v["multicore"] == 1 && !v.contains_key("audioproxyoff"));
    let set: std::collections::BTreeMap<String, i32> = [("fpslimit", 500), ("pagesize", 15), ("fontsize", -9)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let out = care::patch_cfg(text, &set).unwrap();
    assert_eq!(out, "fontsize=-3\r\naudioproxyoff=0\r\nmulticore=1\r\nfpslimit=90\r\nfontface=Arial\r\npagesize=15\r\n");
    assert!(care::patch_cfg(text, &[("exec".to_string(), 1)].into_iter().collect()).is_err());
    assert!(care::patch_cfg(text, &[("fpslimit".to_string(), 0)].into_iter().collect()).unwrap().contains("fpslimit=0"));

    let mut set_file = vec![0u8; 2900];
    set_file[0] = 6;
    set_file[0xB2F..0xB33].copy_from_slice(&1.2f32.to_le_bytes());
    assert!(care::patch_draw(&set_file[..2899], 50).is_none() && care::patch_draw(&vec![0u8; 2900], 50).is_none());
    let new = care::patch_draw(&set_file, 100).unwrap();
    assert_eq!(f32::from_le_bytes(new[0xB2F..0xB33].try_into().unwrap()), care::DRAW_MAX);
    assert!(new[..0xB2F] == set_file[..0xB2F] && new[0xB33..] == set_file[0xB33..]);
    assert_eq!(care::draw_pct(1.2), 31);
    assert_eq!(care::draw_pct(care::draw_value(31)), 31);

    let d = fresh("arz-gamecfg");
    let samp = d.join("GTA San Andreas User Files/SAMP");
    std::fs::create_dir_all(&samp).unwrap();
    assert!(!care::cfg_read(&d).found && care::cfg_write(&d, &set, None).is_err());
    std::fs::write(samp.join("sa-mp.cfg"), b"fontface=\xD8\xF0\xE8\xF4\xF2\r\nfpslimit=60\r\n").unwrap();
    std::fs::write(d.join("GTA San Andreas User Files/arizona.set"), &set_file).unwrap();
    care::cfg_write(&d, &set, Some(0)).unwrap();
    let raw = std::fs::read(samp.join("sa-mp.cfg")).unwrap();
    assert!(raw.starts_with(b"fontface=\xD8\xF0\xE8\xF4\xF2\r\nfpslimit=90\r\n"), "русские буквы в файле не портим");
    let c = care::cfg_read(&d);
    assert!(c.found && c.values["fpslimit"] == 90 && c.values["pagesize"] == 15 && c.draw == Some(0), "{c:?}");
    assert!(d.join("GTA San Andreas User Files/arizona.set.arzwiki.bak").exists());
    let _ = std::fs::remove_dir_all(&d);
}

// ---------- файл, брошенный на сборку ----------
/// Раскладка по именам: «откуда → куда» и открытые вопросы.
fn lay(names: &[&str], ans: &[(&str, &str)]) -> (Vec<String>, crate::drop::Layout) {
    let n: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    let a = ans.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let l = crate::drop::layout(&n, "My Mod.zip", "", &a).unwrap();
    let mut d: Vec<String> = l.files.iter().map(|f| f.1.clone()).collect();
    d.sort();
    (d, l)
}

#[test]
fn drop_layouts() {
    let no_ask = |names: &[&str], want: &[&str]| {
        let (d, l) = lay(names, &[]);
        assert_eq!(d, want, "{names:?}");
        assert!(l.choices.is_empty(), "лишний вопрос: {names:?} {:?}", l.choices);
    };
    // одиночные файлы
    no_ask(&["a.lua"], &["moonloader/a.lua"]);
    no_ask(&["a.LUAC"], &["moonloader/a.LUAC"]);
    no_ask(&["a.cs"], &["cleo/a.cs"]);
    no_ask(&["a.cleo"], &["cleo/a.cleo"]);
    no_ask(&["a.ASI"], &["a.ASI"]);
    no_ask(&["a.sf"], &["SAMPFUNCS/a.sf"]);
    // архивы сайта: скрипт и сборщик arz-wiki, это не два варианта
    no_ask(&["SletTmer.lua", "importantjua.luac"], &["moonloader/SletTmer.lua", "moonloader/importantjua.luac"]);
    no_ask(&["keyboard.lua", "config/keyboards.json", "importantjua.luac"], &["moonloader/config/keyboards.json", "moonloader/importantjua.luac", "moonloader/keyboard.lua"]);
    no_ask(&["AnimationMenu.lua", "resource/AnimationMenu/animations.csv", "lib/anim_piemenu.lua"], &["moonloader/AnimationMenu.lua", "moonloader/lib/anim_piemenu.lua", "moonloader/resource/AnimationMenu/animations.csv"]);
    no_ask(&["bullethole.asi", "bullethole.ini", "bullethole.png", "bullethole_weapon.json", "readme.txt", "screen.png", "moonloader/importantjua.luac"],
        &["bullethole.asi", "bullethole.ini", "bullethole.png", "bullethole_weapon.json", "moonloader/importantjua.luac"]);
    no_ask(&["cleo/SpinnerFist/1.png", "cleo/SpinnerFist.cs", "ВХуд.png"], &["cleo/SpinnerFist.cs", "cleo/SpinnerFist/1.png"]);
    no_ask(&["AutoComplete.sf", "[AC]Commands.ini"], &["SAMPFUNCS/AutoComplete.sf", "SAMPFUNCS/[AC]Commands.ini"]);
    no_ask(&["sampfuncs/m.sf", "SAMPFUNCS/p.png"], &["SAMPFUNCS/m.sf", "SAMPFUNCS/p.png"]);
    no_ask(&["OrcOutFit.asi", "OrcOutFit/Objects/a.dff"], &["OrcOutFit.asi", "OrcOutFit/Objects/a.dff"]);
    no_ask(&["PhoneAppsSystem.lua", "PhoneApps/app_store.lua", "images/a.webp"], &["moonloader/PhoneApps/app_store.lua", "moonloader/PhoneAppsSystem.lua", "moonloader/images/a.webp"]);
    no_ask(&["CLEO/hudhook.cs", "hqhud/weapons/ak47.png"], &["cleo/hudhook.cs", "hqhud/weapons/ak47.png"]);
    no_ask(&["cleo/Danger.cs", "models/txd/DANGER.txd"], &["cleo/Danger.cs", "models/txd/DANGER.txd"]);
    // обёртки снимаем, структуру внутри сохраняем, обратные косые понимаем
    no_ask(&["Taxord/taxord.lua", "Taxord/Readme.txt"], &["moonloader/taxord.lua"]);
    no_ask(&["Manual siren/cleo/a.cs", "Manual siren/cleo/a.ini"], &["cleo/a.cs", "cleo/a.ini"]);
    no_ask(&["FixV7/#Fix.asi", "FixV7/cleo/r.cs", "FixV7/moonloader/fourslua.luac", "как поставить.txt"], &["#Fix.asi", "cleo/r.cs", "moonloader/fourslua.luac"]);
    no_ask(&["MoonLoader\\lib\\x.lua", "moonloader\\y.lua"], &["moonloader/lib/x.lua", "moonloader/y.lua"]);
    no_ask(&["S.lua", "moonloader/S.lua"], &["moonloader/S.lua"]);
    no_ask(&["a/b/moonloader/z.lua", "a/b/docs/x.md"], &["moonloader/z.lua"]);
}

#[test]
fn drop_asks_when_unclear() {
    // папки-варианты
    let n = ["Версия 1/autoquit.lua", "Версия 2/autoquit v2.lua", "importantjua.luac"];
    let (d, l) = lay(&n, &[]);
    assert_eq!((l.choices.len(), l.choices[0].answered, l.choices[0].options.len()), (1, false, 2));
    assert_eq!(d, ["moonloader/autoquit.lua", "moonloader/importantjua.luac"]);
    let id = l.choices[0].id.clone();
    let (d, l) = lay(&n, &[(&id, "Версия 2")]);
    assert!(l.choices[0].answered && d == ["moonloader/autoquit v2.lua", "moonloader/importantjua.luac"], "{d:?}");
    // похожие файлы рядом
    let (d, l) = lay(&["chathider R1.lua", "chathider R3.lua"], &[]);
    assert!(l.choices.len() == 1 && d == ["moonloader/chathider R1.lua"], "{d:?}");
    let id = l.choices[0].id.clone();
    assert_eq!(lay(&["chathider R1.lua", "chathider R3.lua"], &[(&id, "*")]).0.len(), 2);
    assert_eq!(lay(&["cleo/FPSUnlock.cs", "cleo/FPSUnlock_03DL.cs"], &[]).1.choices.len(), 1);
    assert_eq!(lay(&["exitTime.asi", "exitTime.sf", "exitTime.cleo"], &[]).0, ["exitTime.asi"]);
    // разные скрипты одного набора вопросов не вызывают
    let (d, l) = lay(&["FermaHelp.lua", "MinedHelper.lua"], &[]);
    assert!(l.choices.is_empty() && d.len() == 2);
    // непонятные файлы
    let (d, l) = lay(&["ped.ifp"], &[]);
    assert!(l.choices[0].pick == "modloader" && !l.choices[0].answered && d == ["modloader/My Mod/ped.ifp"], "{d:?}");
    let (d, l) = lay(&["d3d9.dll", "ReShade.ini"], &[]);
    assert!(d.is_empty() && l.choices[0].pick.is_empty(), "без ответа ничего не ставим");
    let id = l.choices[0].id.clone();
    assert_eq!(lay(&["d3d9.dll", "ReShade.ini"], &[(&id, "root")]).0, ["ReShade.ini", "d3d9.dll"]);
    let (d, l) = lay(&["modloader/Taser/a.dff", "Звук выстрела (по желанию)/s.wav"], &[]);
    assert!(l.choices.len() == 1 && l.choices[0].pick == "no" && d == ["modloader/Taser/a.dff"]);
}

#[test]
fn drop_path_safety() {
    use crate::drop::{clean, layout};
    for bad in ["../a.lua", "moonloader/../../a.lua", "..\\a.lua", "/etc/a.lua", "\\\\srv\\a.lua", "C:\\Windows\\a.lua", "a/.. /b.lua", "x.lua:stream"] {
        assert!(clean(bad).is_err(), "{bad}");
        assert!(layout(&["ok.lua".into(), bad.into()], "p", "", &Default::default()).is_err(), "{bad}");
    }
    for skip in ["con.lua", "moonloader/NUL", "com1.asi", "a?.lua", "x<y.lua", "a\u{1}.lua", ". ."] {
        assert_eq!(clean(skip), Ok(None), "{skip}");
    }
    assert_eq!(clean("./gta_sa.exe. ").unwrap().unwrap(), "gta_sa.exe");
    let (d, l) = lay(&["mod.asi", "gta_sa.exe", "gta_sa.exe.", "samp.dll", "core.asi", "setup.exe", "run.bat", "x/fix.reg", "moonloader/evil.exe"], &[]);
    assert_eq!(d, ["mod.asi"]);
    assert_eq!(l.notes.len(), 8, "про каждый пропущенный файл сказано");
}

fn zip_of(path: &std::path::Path, files: &[(&str, &str)]) {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (n, d) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

fn script(name: &str, ver: &str) -> String {
    format!("script_name('{name}')\nscript_version('{ver}')\n")
}

#[test]
fn drop_install_replace_rollback() {
    use crate::{care, drop};
    let d = fresh("arz-drop");
    let (g, tmp) = (d.join("game"), d.join("tmp"));
    std::fs::create_dir_all(g.join("moonloader/config")).unwrap();
    let w = |p: &str, s: &str| std::fs::write(g.join(p), s).unwrap();
    let r = |p: &str| std::fs::read_to_string(g.join(p)).unwrap_or_default();
    w("gta_sa.exe", "game");
    w("moonloader/helper.lua.off", &script("Helper", "1.2"));
    w("moonloader/helper.luac", "old bytecode");
    w("moonloader/Binder v1.lua", &script("Binder", "1.0"));
    w("moonloader/config/helper.ini", "my settings");
    w("moonloader/importantjua.luac.off", "jua");
    let none = Default::default();
    let (mut ans, client) = (drop::Answers::new(), std::collections::HashSet::from(["bass.dll".to_string()]));

    // архив с сайта: отключённая копия и .luac рядом не остаются вторым экземпляром, настройки целы
    let a = d.join("helper.zip");
    zip_of(&a, &[("helper.lua", &script("Helper", "1.3")), ("config/helper.ini", "default"), ("lib/new.lua", "x"), ("importantjua.luac", "jua2"), ("bass.dll", "b"), ("readme.txt", "r")]);
    let p = drop::plan(&g, &[a.clone()], &ans, &client, &tmp);
    let row = p.packs[0].rows.iter().find(|x| x.dest == "moonloader/helper.lua").unwrap();
    assert_eq!((row.old.as_str(), row.new.as_str(), row.state.as_str(), row.down, p.ask), ("1.2", "1.3", "replace", false, false), "{p:?}");
    let done = drop::install(&g, &[a.clone()], &ans, &client, &tmp, 1000).unwrap();
    assert_eq!((done.written, done.folder.as_str()), (3, "moonloader"));
    assert!(r("moonloader/helper.lua").contains("1.3") && r("moonloader/lib/new.lua") == "x");
    assert!(!g.join("moonloader/helper.lua.off").exists() && !g.join("moonloader/helper.luac").exists(), "второго экземпляра нет");
    assert_eq!(r("moonloader/config/helper.ini"), "my settings");
    assert!(g.join("moonloader/importantjua.luac.off").exists() && !g.join("moonloader/importantjua.luac").exists(), "отключённое игроком обратно не включаем");
    assert!(g.join("moonloader/lib/bass.dll").exists() && !g.join("bass.dll").exists());
    assert!(!g.join("readme.txt").exists() && !g.join("moonloader/readme.txt").exists());
    // повторная установка ничего не меняет и точку отката не плодит
    assert_eq!(drop::install(&g, &[a.clone()], &ans, &client, &tmp, 1500).unwrap().written, 0);
    assert_eq!(care::snaps(&g).len(), 1);
    // откат
    care::restore(&g, "1000").unwrap();
    assert!(r("moonloader/helper.lua.off").contains("1.2") && r("moonloader/helper.luac") == "old bytecode");
    assert!(!g.join("moonloader/helper.lua").exists() && !g.join("moonloader/lib").exists());

    // то же название в другом файле: спрашиваем, «оставить оба» работает; более старая версия тоже вопрос
    let b = d.join("Binder v0_9.lua");
    std::fs::write(&b, script("Binder", "0.9")).unwrap();
    let p = drop::plan(&g, &[b.clone()], &ans, &none, &tmp);
    assert!(p.ask && p.packs[0].rows[0].down && p.packs[0].choices.len() == 1, "{p:?}");
    ans.insert(p.packs[0].choices[0].id.clone(), "no".into());
    let p = drop::plan(&g, &[b.clone()], &ans, &none, &tmp);
    assert!(!p.ask && p.packs[0].rows[0].remove.is_empty(), "{p:?}");
    ans.clear();
    drop::install(&g, &[b.clone()], &ans, &none, &tmp, 2000).unwrap();
    assert!(!g.join("moonloader/Binder v1.lua").exists() && g.join("moonloader/Binder v0_9.lua").exists());
    care::restore(&g, "2000").unwrap();

    // файл клиента из списка игры не заменяем, даже если он лежит в корне рядом с плагином
    let c = d.join("plug.zip");
    zip_of(&c, &[("plug.asi", "p"), ("bass.dll", "evil")]);
    w("bass.dll", "game bass");
    w("plug.asi.arzoff", "old");
    let done = drop::install(&g, &[c, b], &ans, &client, &tmp, 3000).unwrap();
    assert!(r("bass.dll") == "game bass" && r("plug.asi") == "p" && !g.join("plug.asi.arzoff").exists() && done.folder.is_empty());
    assert_eq!(care::snaps(&g).len(), 1, "несколько файлов сразу — одна точка отката");
    care::restore(&g, "3000").unwrap();
    assert_eq!(r("plug.asi.arzoff"), "old");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn drop_locked_file_undo() {
    use crate::{care, drop};
    use std::os::windows::fs::OpenOptionsExt;
    let d = fresh("arz-drop-lock");
    let g = d.join("game");
    std::fs::create_dir_all(g.join("moonloader")).unwrap();
    std::fs::write(g.join("moonloader/a.lua"), "old a").unwrap();
    std::fs::write(g.join("moonloader/b.lua"), "old b").unwrap();
    let z = d.join("m.zip");
    zip_of(&z, &[("moonloader/a.lua", "new a"), ("moonloader/b.lua", "new b"), ("moonloader/lib/c.lua", "c")]);
    // файл открыт другой программой и закрыт для всех остальных
    let hold = std::fs::OpenOptions::new().read(true).share_mode(1).open(g.join("moonloader/b.lua")).unwrap();
    let e = drop::install(&g, &[z], &Default::default(), &Default::default(), &d.join("t"), 5).unwrap_err();
    assert!(e.contains("moonloader/b.lua") && e.contains("запущена игра") && e.contains("как была"), "{e}");
    std::mem::drop(hold);
    assert_eq!(std::fs::read_to_string(g.join("moonloader/a.lua")).unwrap(), "old a");
    assert_eq!(std::fs::read_to_string(g.join("moonloader/b.lua")).unwrap(), "old b");
    assert!(!g.join("moonloader/lib").exists() && care::snaps(&g).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn drop_bad_inputs() {
    use crate::drop;
    let d = fresh("arz-drop-bad");
    let g = d.join("game");
    std::fs::create_dir_all(g.join("moonloader")).unwrap();
    std::fs::write(g.join("gta_sa.exe"), "g").unwrap();
    let put = |n: &str, b: &[u8]| { let p = d.join(n); std::fs::write(&p, b).unwrap(); p };
    let err = |p: PathBuf| { let r = drop::plan(&g, &[p], &Default::default(), &Default::default(), &d.join("t")); r.packs[0].error.clone() };
    assert!(err(put("x.zip", b"not a zip")).contains("повреждён"));
    assert!(err(put("x.rar", b"Rar!\x1a\x07\x01\x00garbage")).contains("Распакуйте"));
    assert!(err(put("setup.exe", b"MZ")).contains("программа"));
    assert!(err(put("noext", b"1")).contains("не умеет"));
    assert!(err(put("photo.png", b"1")).contains("Не нашёл"));
    assert!(err(g.clone()).contains("папка с игрой"));
    let evil = d.join("evil.zip");
    zip_of(&evil, &[("a.lua", "a"), ("../../evil.lua", "e")]);
    assert!(err(evil.clone()).contains("опасный путь"));
    assert!(drop::install(&g, &[evil], &Default::default(), &Default::default(), &d.join("t"), 1).is_err() && !d.join("evil.lua").exists());
    // распакованная папка тоже годится
    std::fs::create_dir_all(d.join("Mod/lib")).unwrap();
    std::fs::write(d.join("Mod/m.lua"), "m").unwrap();
    std::fs::write(d.join("Mod/lib/l.lua"), "l").unwrap();
    drop::install(&g, &[d.join("Mod")], &Default::default(), &Default::default(), &d.join("t"), 2).unwrap();
    assert!(g.join("moonloader/lib/l.lua").exists() && g.join("moonloader/m.lua").exists());
    // хвосты скачивания в имени одиночного файла
    let one = put("Rent Helper_1738499773_id_84141 (1).lua", b"r");
    drop::install(&g, &[one], &Default::default(), &Default::default(), &d.join("t"), 3).unwrap();
    assert!(g.join("moonloader/Rent Helper.lua").exists());
    let _ = std::fs::remove_dir_all(&d);
}

/// Настоящие архивы сайта: ARZ_DROP_DIR — папка с ними. Печатает раскладку и ставит каждый в пустую поддельную игру.
#[test]
#[ignore]
fn drop_real_archives() {
    use crate::drop;
    fn files(d: &std::path::Path, v: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() { files(&e.path(), v) } else { v.push(e.path()) }
        }
    }
    let mut v = vec![];
    files(std::path::Path::new(&std::env::var("ARZ_DROP_DIR").unwrap()), &mut v);
    v.sort();
    for f in v {
        let d = fresh("arz-drop-real");
        std::fs::create_dir_all(d.join("game/moonloader")).unwrap();
        let p = drop::plan(&d.join("game"), &[f.clone()], &Default::default(), &Default::default(), &d.join("t"));
        let k = &p.packs[0];
        println!("## {} {}", k.name, k.error);
        for r in k.rows.iter().take(9) { println!("   {} {} [{} {}]", r.state, r.dest, r.name, r.new) }
        for c in &k.choices { println!("   ? {} => {} {:?}", c.title, c.pick, c.options.iter().map(|o| &o.id).collect::<Vec<_>>()) }
        for n in k.notes.iter().take(5) { println!("   - {}: {}", n.file, n.why) }
        if k.error.is_empty() && k.choices.iter().all(|c| !c.pick.is_empty()) {
            match drop::install(&d.join("game"), &[f], &Default::default(), &Default::default(), &d.join("t"), 1) { Ok(x) => println!("   = поставлено {}", x.written), Err(e) => println!("   = {e}") }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Оглавления всех архивов каталога: ARZ_DROP_LIST — json [[имя, [файлы]]]. Печатает строку на архив.
#[test]
#[ignore]
fn drop_whole_catalog() {
    let v: Vec<(String, Vec<String>)> = serde_json::from_slice(&std::fs::read(std::env::var("ARZ_DROP_LIST").unwrap()).unwrap()).unwrap();
    for (n, f) in v {
        match crate::drop::layout(&f, &n, "", &Default::default()) {
            Ok(l) => println!("{n}\t{}\t{}\t{}", l.files.iter().filter(|x| !x.2).map(|x| x.1.clone()).take(6).collect::<Vec<_>>().join(" ; "),
                l.choices.iter().map(|c| format!("{}={}", c.title, c.pick)).collect::<Vec<_>>().join(" ; "), l.notes.iter().take(4).map(|x| format!("{} ({})", x.file, x.why)).collect::<Vec<_>>().join(" ; ")),
            Err(e) => println!("{n}\tОШИБКА {e}\t\t"),
        }
    }
}
