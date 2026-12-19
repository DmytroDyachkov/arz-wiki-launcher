//! Лента arz-wiki.com: последние статьи и новые версии скриптов.
//! Сначала пробуем эндпоинт /api/arz/v1/launcher-feed (docs/site/arz-launcher-feed.php). Пока его на сайте нет —
//! разбираем карточки с публичных страниц «Статьи» и «Скрипты» раздела Arizona RP: заголовок, обложка, дата, версия.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const FEED: &str = "https://arz-wiki.com/api/arz/v1/launcher-feed";
const SITE: &str = "https://arz-wiki.com/";
const ARTICLES: &str = "https://arz-wiki.com/arz-rp/articles/";
const SCRIPTS: &str = "https://arz-wiki.com/arz-rp/scripts/";

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub url: String,
    pub date: String,
    pub version: String,
    pub image: String,
    /// Метка для новостей: «Новость», «Ивент», «Обновление».
    pub tag: String,
}

#[derive(Serialize, Clone, Default)]
pub struct Feed {
    /// Новости и обновления Arizona RP (рубрики news/events + метки обновлений).
    pub news: Vec<Item>,
    pub posts: Vec<Item>,
    pub scripts: Vec<Item>,
    /// Картинка фона лаунчера с нашего сервера (arz-wiki.com/launcher/media/...). Пусто — берём обложку свежей новости.
    pub background: String,
    /// Сезонная тема: "auto" (снег зимой), "snow", "none".
    pub theme: String,
    pub source: String,
    pub error: String,
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Object(o)) => o.get("rendered").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

fn item(v: &Value) -> Item {
    Item {
        id: s(v, "id"),
        title: html_unescape(&s(v, "title")),
        url: { let u = s(v, "url"); if u.is_empty() { s(v, "link") } else { u } },
        date: s(v, "date"),
        version: s(v, "version"),
        image: s(v, "image"),
        tag: s(v, "tag"),
    }
}

fn html_unescape(t: &str) -> String {
    t.replace("&#8211;", "–").replace("&#8212;", "—").replace("&#171;", "«").replace("&#187;", "»")
        .replace("&quot;", "\"").replace("&#039;", "'").replace("&nbsp;", " ").replace("&laquo;", "«").replace("&raquo;", "»")
        .replace("&#8230;", "…").replace("&#038;", "&").replace("&amp;", "&")
}

/// Кусок строки между двумя метками.
fn between<'a>(t: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = t.find(a)? + a.len();
    let j = t[i..].find(b)? + i;
    Some(&t[i..j])
}

/// Первая дата вида «18.12.2026» в подсказке title="…" → «2026-12-18».
fn card_date(card: &str) -> String {
    let mut rest = card;
    while let Some(i) = rest.find("title=\"") {
        rest = &rest[i + 7..];
        let d: Vec<char> = rest.chars().take(10).collect();
        if d.len() == 10 && d[2] == '.' && d[5] == '.' && d.iter().enumerate().all(|(i, c)| i == 2 || i == 5 || c.is_ascii_digit()) {
            let s: String = d.iter().collect();
            return format!("{}-{}-{}", &s[6..10], &s[3..5], &s[0..2]);
        }
    }
    String::new()
}

/// Карточки со страницы сайта. class — «arz-pc» (статьи) или «arz-sc» (скрипты).
pub fn parse_cards(html: &str, class: &str) -> Vec<Item> {
    let start = format!("<article class=\"{class}");
    html.split(start.as_str())
        .skip(1)
        .filter_map(|c| {
            let card = c.split("</article>").next()?;
            // и у статей, и у скриптов после __title идёт ссылка с заголовком
            let t = &card[card.find(&format!("{class}__title"))?..];
            let href = between(t, "href=\"", "\"")?;
            let after = &t[t.find(href)? + href.len()..];
            let title = html_unescape(between(after, ">", "</a>")?.trim());
            if !href.starts_with(SITE) || title.is_empty() {
                return None;
            }
            let img = between(card, "<img", ">").and_then(|i| between(i, "src=\"", "\"")).filter(|u| u.starts_with(SITE)).unwrap_or("");
            let version = between(card, "__ver\">", "<").unwrap_or("").trim().trim_start_matches('v').to_string();
            Some(Item {
                id: href.trim_end_matches('/').rsplit('/').next().unwrap_or(href).to_string(),
                title,
                url: format!("{href}?utm_source=launcher&utm_medium=arz-wiki-launcher"),
                date: card_date(card),
                version,
                image: img.to_string(),
                tag: String::new(),
            })
        })
        .collect()
}

async fn page_cards(client: &reqwest::Client, url: &str, class: &str) -> Result<Vec<Item>, String> {
    let r = client.get(url).timeout(Duration::from_secs(12)).send().await.map_err(|e| e.to_string())?;
    let t = r.error_for_status().map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
    Ok(parse_cards(&t, class))
}

pub async fn fetch(client: &reqwest::Client) -> Feed {
    let get = |u: String| client.get(u).timeout(Duration::from_secs(8)).send();
    // ARZ_LAUNCHER_FEED — подмена адреса для проверки на локальном сервере.
    let feed_url = std::env::var("ARZ_LAUNCHER_FEED").unwrap_or_else(|_| FEED.to_string());
    if let Ok(r) = get(feed_url.clone()).await {
        if r.status().is_success() {
            if let Ok(v) = r.json::<Value>().await {
                let list = |k: &str| v.get(k).and_then(|x| x.as_array()).map(|a| a.iter().map(item).collect()).unwrap_or_default();
                return Feed { news: list("news"), posts: list("posts"), scripts: list("scripts"), background: s(&v, "background"), theme: s(&v, "theme"), source: feed_url, error: String::new() };
            }
        }
    }
    let (a, s) = futures_util::future::join(page_cards(client, ARTICLES, "arz-pc"), page_cards(client, SCRIPTS, "arz-sc")).await;
    let error = a.as_ref().err().or(s.as_ref().err()).cloned().unwrap_or_default();
    Feed { news: a.unwrap_or_default(), scripts: s.unwrap_or_default(), source: ARTICLES.into(), error, ..Default::default() }
}

/// Инструменты и калькуляторы Arizona RP — рубрика «Инструменты» на сайте.
pub async fn tools(client: &reqwest::Client) -> Result<Vec<Item>, String> {
    page_cards(client, "https://arz-wiki.com/arz-rp/cat_articles/tools/", "arz-pc").await
}

/// Страница каталога с повтором: сайт отвечает 429, если спрашивать слишком часто.
async fn page_cards_retry(client: &reqwest::Client, url: &str, class: &str) -> Result<Vec<Item>, String> {
    let mut last = String::new();
    for attempt in 0..3u64 {
        match page_cards(client, url, class).await {
            Ok(v) => return Ok(v),
            Err(e) => last = e,
        }
        tokio::time::sleep(Duration::from_millis(1500 * (attempt + 1))).await;
    }
    Err(last)
}

/// Весь каталог скриптов раздела Arizona RP: первая страница говорит, сколько страниц всего, остальные качаем по 2 сразу.
pub async fn scripts_catalog(client: &reqwest::Client) -> Result<Vec<Item>, String> {
    use futures_util::StreamExt;
    let r = client.get(SCRIPTS).timeout(Duration::from_secs(15)).send().await.map_err(|e| e.to_string())?;
    let first = r.error_for_status().map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
    let mut pages = 1u32;
    for part in first.split("/scripts/page/").skip(1) {
        let n: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        pages = pages.max(n.parse().unwrap_or(1));
    }
    let mut all = parse_cards(&first, "arz-sc");
    let rest: Vec<Result<Vec<Item>, String>> = futures_util::stream::iter(2..=pages.min(60))
        .map(|n| async move { page_cards_retry(client, &format!("{SCRIPTS}page/{n}/"), "arz-sc").await })
        .buffer_unordered(2)
        .collect()
        .await;
    for r in rest {
        all.extend(r?);
    }
    Ok(all)
}

// ---------- рекламный баннер ----------
// Список баннеров лежит в репозитории лаунчера (banner.json), меняется без выпуска новой версии.
const BANNER: &str = "https://raw.githubusercontent.com/DmytroDyachkov/arz-wiki-launcher/main/banner.json";

#[derive(Serialize, Clone, Default, Debug)]
pub struct Banner {
    pub image: String,
    pub url: String,
    pub title: String,
    pub text: String,
    /// true — показать пометку «реклама».
    pub ad: bool,
}

pub fn parse_banners(v: &Value) -> Vec<Banner> {
    let https = |u: String| if u.starts_with("https://") { u } else { String::new() };
    v.get("items").and_then(|x| x.as_array()).map(|a| a.iter()
        .filter(|b| b.get("off").and_then(|x| x.as_bool()) != Some(true))
        .map(|b| Banner { image: https(s(b, "image")), url: https(s(b, "url")), title: s(b, "title"), text: s(b, "text"), ad: b.get("ad").and_then(|x| x.as_bool()).unwrap_or(false) })
        .filter(|b| !b.url.is_empty() && (!b.image.is_empty() || !b.title.is_empty()))
        .take(10)
        .collect()).unwrap_or_default()
}

pub async fn fetch_banners(client: &reqwest::Client) -> Vec<Banner> {
    let url = std::env::var("ARZ_LAUNCHER_BANNER").unwrap_or_else(|_| BANNER.to_string());
    match client.get(url).timeout(Duration::from_secs(8)).send().await {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.map(|v| parse_banners(&v)).unwrap_or_default(),
        _ => vec![],
    }
}

// ---------- официальные новости Arizona RP ----------
// Открытый API официального лаунчера (тот же, откуда берём список серверов). Картинки грузятся напрямую с их CDN, у себя не храним.
const PROJECTS: &str = "https://api.arizona-five.com/launcher/projects";
const OFFICIAL_SITE: &str = "https://arizona-rp.com/";

#[derive(Serialize, Clone, Default)]
pub struct OfficialItem {
    pub title: String,
    pub description: String,
    pub image: String,
    pub url: String,
    pub date: String,
}

#[derive(Serialize, Clone, Default)]
pub struct Official {
    pub news: Vec<OfficialItem>,
    /// Множители из API: 1 — обычный режим, 2 — «иксы».
    pub donate: f64,
    pub experience: f64,
    pub error: String,
}

pub fn parse_official(v: &Value) -> Official {
    let Some(p) = v.as_array().and_then(|a| a.iter().find(|p| p.get("gameId").and_then(|g| g.as_str()) == Some("arizona"))) else {
        return Official { error: "в ответе нет проекта arizona".into(), ..Default::default() };
    };
    let mult = |k: &str| p.get("multipliers").and_then(|m| m.get(k)).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let news = p.get("news").and_then(|n| n.as_array()).map(|a| a.iter().map(|n| {
        let url = s(n, "url");
        let image = s(n, "imageUrl");
        OfficialItem {
            title: s(n, "title"),
            description: s(n, "description"),
            // чужие адреса не принимаем: ссылка — только на официальный сайт, картинка — только https
            url: if url.starts_with(OFFICIAL_SITE) { url } else { OFFICIAL_SITE.to_string() },
            image: if image.starts_with("https://") { image } else { String::new() },
            date: s(n, "date"),
        }
    }).collect()).unwrap_or_default();
    Official { news, donate: mult("donate"), experience: mult("experience"), error: String::new() }
}

pub async fn fetch_official(client: &reqwest::Client) -> Official {
    match client.get(PROJECTS).timeout(Duration::from_secs(8)).send().await {
        Ok(r) => match r.json::<Value>().await {
            Ok(v) => parse_official(&v),
            Err(e) => Official { error: e.to_string(), ..Default::default() },
        },
        Err(e) => Official { error: e.to_string(), ..Default::default() },
    }
}
