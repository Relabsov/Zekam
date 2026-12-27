use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpStream;

const DISCOVERY_PORT: u16 = 45678;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveredPhone {
    pub name: String,
    pub ip: String,
    pub port: u16,
}

#[derive(Deserialize)]
struct BeaconPacket {
    app: String,
    name: String,
    ip: String,
    port: u16,
}

static DISCOVERED_CACHE: Mutex<Option<Vec<DiscoveredPhone>>> = Mutex::new(None);

#[tauri::command]
pub fn get_discovered_phones() -> Vec<DiscoveredPhone> {
    DISCOVERED_CACHE
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_default()
}

fn detect_lan_prefixes() -> Vec<[u8; 3]> {
    let mut prefixes: Vec<[u8; 3]> = Vec::new();

    // Primary local LAN IP via UDP route lookup (no packets sent)
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.168.1.1:80").is_ok() || sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(SocketAddr::V4(v4)) = sock.local_addr() {
                let o = v4.ip().octets();
                if (o[0] == 192 && o[1] == 168) || o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) {
                    prefixes.push([o[0], o[1], o[2]]);
                }
            }
        }
    }

    // Also parse Windows `ipconfig` IPv4 addresses in case VPN is default route!
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("ipconfig")
            .creation_flags(0x08000000)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(idx) = line.rfind(':') {
                    let candidate = line[(idx + 1)..].trim();
                    if let Ok(ip) = candidate.parse::<Ipv4Addr>() {
                        let o = ip.octets();
                        let is_lan = (o[0] == 192 && o[1] == 168)
                            || (o[0] == 10 && o[1] != 0)
                            || (o[0] == 172 && (16..=31).contains(&o[1]));
                        if is_lan {
                            let p = [o[0], o[1], o[2]];
                            if !prefixes.contains(&p) {
                                prefixes.push(p);
                            }
                        }
                    }
                }
            }
        }
    }

    if prefixes.is_empty() {
        prefixes.push([192, 168, 1]);
        prefixes.push([192, 168, 0]);
    }
    prefixes
}

/// Active parallel /24 LAN TCP scanner on port 8080 (~350ms total, bypasses Windows Firewall & VPN!).
#[tauri::command]
pub async fn scan_wifi_phones(app: AppHandle) -> Vec<DiscoveredPhone> {
    let prefixes = detect_lan_prefixes();
    let mut handles = Vec::new();

    for p in prefixes.into_iter().take(2) {
        for host in 1u8..=254u8 {
            let ip = Ipv4Addr::new(p[0], p[1], p[2], host);
            let addr = SocketAddr::from((ip, 8080));
            handles.push(tokio::spawn(async move {
                let conn = tokio::time::timeout(
                    Duration::from_millis(280),
                    TcpStream::connect(addr),
                )
                .await;
                if let Ok(Ok(stream)) = conn {
                    drop(stream);
                    // Verify it's actually Zekam via GET /features
                    let ip_str = ip.to_string();
                    let url = format!("http://{ip_str}:8080/features");
                    let client = reqwest::Client::builder()
                        .timeout(Duration::from_millis(600))
                        .build()
                        .ok()?;
                    let resp = client.get(&url).send().await.ok()?;
                    let body = resp.text().await.ok()?;
                    if body.contains("\"lenses\"") || body.contains("\"resolutions\"") {
                        return Some(DiscoveredPhone {
                            name: format!("Zekam • .{host}"),
                            ip: ip_str,
                            port: 8080,
                        });
                    }
                }
                None
            }));
        }
    }

    let mut found: Vec<DiscoveredPhone> = Vec::new();
    for h in handles {
        if let Ok(Some(phone)) = h.await {
            if !found.iter().any(|x| x.ip == phone.ip) {
                found.push(phone);
            }
        }
    }

    // Merge with any UDP-discovered devices (keeping friendly model names from UDP if available)
    {
        let mut cache = DISCOVERED_CACHE.lock().unwrap();
        let existing = cache.clone().unwrap_or_default();
        for f in &mut found {
            if let Some(ex) = existing.iter().find(|x| x.ip == f.ip) {
                f.name = ex.name.clone();
            }
        }
        *cache = Some(found.clone());
    }
    let _ = app.emit("wifi-devices-updated", found.clone());
    found
}

pub fn start_udp_discovery(app: AppHandle) {
    thread::spawn(move || {
        let Ok(socket) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else {
            return;
        };
        let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = socket.set_broadcast(true);

        let seen: Arc<Mutex<HashMap<String, (DiscoveredPhone, Instant)>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let mut buf = [0u8; 1024];

        loop {
            let mut changed = false;
            if let Ok((len, src_addr)) = socket.recv_from(&mut buf) {
                if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                    if let Ok(pkt) = serde_json::from_str::<BeaconPacket>(text) {
                        if pkt.app == "zekam" {
                            let ip = if pkt.ip.contains('.') {
                                pkt.ip
                            } else {
                                src_addr.ip().to_string()
                            };
                            let phone = DiscoveredPhone {
                                name: pkt.name,
                                ip: ip.clone(),
                                port: pkt.port,
                            };
                            let mut map = seen.lock().unwrap();
                            if !map.contains_key(&ip) {
                                changed = true;
                            }
                            map.insert(ip, (phone, Instant::now()));
                        }
                    }
                }
            }

            if changed {
                let list: Vec<DiscoveredPhone> = {
                    let mut map = seen.lock().unwrap();
                    map.retain(|_, (_, ts)| ts.elapsed() < Duration::from_secs(10));
                    let mut v: Vec<DiscoveredPhone> =
                        map.values().map(|(p, _)| p.clone()).collect();
                    v.sort_by(|a, b| a.ip.cmp(&b.ip));
                    v
                };
                *DISCOVERED_CACHE.lock().unwrap() = Some(list.clone());
                let _ = app.emit("wifi-devices-updated", list);
            }
        }
    });
}
