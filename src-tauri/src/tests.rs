//! Проверки на реальных данных. Запуск: cargo test --release -- --nocapture --test-threads=1
use crate::{credentials, extras, launch, news, scripts, self_update, servers, settings::Settings, updater};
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
