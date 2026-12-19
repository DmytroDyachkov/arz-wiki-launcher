//! Список серверов Arizona RP и пинг.
//! Онлайн берём из того же API, что и официальный лаунчер: api.arizona-five.com/launcher/servers
//! (резерв — arizona-ping.react.group). Пинг — SA-MP query (UDP), если не ответил — обычный ping.exe.
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

const API_MAIN: &str = "https://api.arizona-five.com/launcher/servers";
const API_MIRROR: &str = "https://arizona-ping.react.group/desktop/ping/Arizona/ping.json";

#[derive(Serialize, Clone, Debug)]
pub struct Server {
    pub number: u32,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub online: u32,
    pub maxplayers: u32,
    pub queue: u32,
    pub password: bool,
    pub additional_ips: Vec<String>,
    /// Логотип сервера с CDN Аризоны (только https).
    pub icon: String,
    /// Множители из API: больше 1 — идёт акция («x2 донат», «x4 PayDay»).
    pub donate: f64,
    pub experience: f64,
    /// Метка API «рекомендуем» (обычно новый сервер).
    pub recommended: bool,
    /// Онлайн за сутки: (unix-время, игроков), точка раз в час.
    pub plot: Vec<(u64, u32)>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ServerList {
    pub servers: Vec<Server>,
    pub source: String,
}

pub fn parse_list(v: &Value) -> Vec<Server> {
    let arr = v
        .get("arizona")
        .or_else(|| v.get("query"))
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<Server> = arr
        .iter()
        .filter_map(|s| {
            let n = |k: &str| s.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
            let f = |k: &str| s.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
            Some(Server {
                number: n("number") as u32,
                name: s.get("name")?.as_str()?.to_string(),
                host: s.get("ip")?.as_str()?.to_string(),
                port: n("port").max(1) as u16,
                online: n("online") as u32,
                maxplayers: n("maxplayers") as u32,
                queue: n("queue") as u32,
                password: s.get("password").and_then(|x| x.as_bool()).unwrap_or(false),
                additional_ips: s
                    .get("additionalIps")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|i| i.as_str().map(String::from)).collect())
                    .unwrap_or_default(),
                icon: s.get("icon").and_then(|x| x.as_str()).filter(|u| u.starts_with("https://")).unwrap_or("").to_string(),
                donate: f("donateMultiplier"),
                experience: f("experienceMultiplier"),
                recommended: s.get("recomend").and_then(|x| x.as_bool()).unwrap_or(false),
                plot: s
                    .get("plotPoints")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|p| Some((p.get("time")?.as_u64()?, p.get("online")?.as_u64()? as u32))).collect())
                    .unwrap_or_default(),
            })
        })
        .collect();
    out.sort_by_key(|s| s.number);
    out
}

pub async fn fetch(client: &reqwest::Client) -> Result<ServerList, String> {
    let mut last_err = String::new();
    // ARZ_LAUNCHER_SERVERS — подмена адреса для проверки акций и обрыва сети.
    let own = std::env::var("ARZ_LAUNCHER_SERVERS").ok();
    let urls = match &own {
        Some(u) => vec![u.as_str()],
        None => vec![API_MAIN, API_MIRROR],
    };
    for url in urls {
        match client.get(url).timeout(Duration::from_secs(8)).send().await {
            Ok(r) => match r.json::<Value>().await {
                Ok(v) => {
                    let servers = parse_list(&v);
                    if !servers.is_empty() {
                        return Ok(ServerList { servers, source: url.to_string() });
                    }
                    last_err = format!("{url}: пустой список");
                }
                Err(e) => last_err = format!("{url}: {e}"),
            },
            Err(e) => last_err = format!("{url}: {e}"),
        }
    }
    Err(last_err)
}

#[derive(Serialize, Clone, Debug)]
pub struct PingResult {
    pub number: u32,
    pub ms: Option<u32>,
    /// "samp" — ответ на SA-MP query, "icmp" — обычный ping, "none" — не ответил.
    pub method: String,
}

async fn samp_ping(host: &str, port: u16) -> Option<u32> {
    use tokio::net::UdpSocket;
    let addr = tokio::net::lookup_host((host, port)).await.ok()?.find(|a| a.is_ipv4())?;
    let ip = match addr.ip() {
        std::net::IpAddr::V4(v4) => v4.octets(),
        _ => return None,
    };
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let mut pkt = b"SAMP".to_vec();
    pkt.extend_from_slice(&ip);
    pkt.extend_from_slice(&port.to_le_bytes());
    pkt.push(b'p');
    let nonce: [u8; 4] = (Instant::now().elapsed().subsec_nanos() ^ 0x5a17_c3e1).to_le_bytes();
    pkt.extend_from_slice(&nonce);
    let start = Instant::now();
    sock.send_to(&pkt, addr).await.ok()?;
    let mut buf = [0u8; 64];
    let res = tokio::time::timeout(Duration::from_millis(1200), sock.recv_from(&mut buf)).await;
    match res {
        Ok(Ok((n, _))) if n >= 11 && &buf[..4] == b"SAMP" => Some(start.elapsed().as_millis() as u32),
        _ => None,
    }
}

/// Обычный ICMP-пинг через IcmpSendEcho (без запуска ping.exe).
fn icmp_ping(host: &str) -> Option<u32> {
    use std::net::ToSocketAddrs;
    use windows_sys::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};
    let ip = (host, 0).to_socket_addrs().ok()?.find_map(|a| match a.ip() {
        std::net::IpAddr::V4(v4) => Some(v4),
        _ => None,
    })?;
    unsafe {
        let h = IcmpCreateFile();
        if h.is_null() || h as isize == -1 {
            return None;
        }
        let data = *b"arz-wiki-ping";
        let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 64];
        let n = IcmpSendEcho(
            h,
            u32::from_ne_bytes(ip.octets()),
            data.as_ptr() as *const _,
            data.len() as u16,
            std::ptr::null(),
            reply.as_mut_ptr() as *mut _,
            reply.len() as u32,
            1000,
        );
        IcmpCloseHandle(h);
        if n == 0 {
            return None;
        }
        let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        (r.Status == 0).then_some(r.RoundTripTime)
    }
}

pub async fn ping(number: u32, host: String, port: u16) -> PingResult {
    if let Some(ms) = samp_ping(&host, port).await {
        return PingResult { number, ms: Some(ms), method: "samp".into() };
    }
    let h = host.clone();
    let ms = tokio::task::spawn_blocking(move || icmp_ping(&h)).await.ok().flatten();
    PingResult { number, method: if ms.is_some() { "icmp".into() } else { "none".into() }, ms }
}
