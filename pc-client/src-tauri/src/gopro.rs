// gopro.rs — Native Open GoPro USB Webcam engine (Hero 8 / 9 / 10 / 11 / 12 / 13).
// Replaces the buggy official GoPro Webcam app:
// - Instant RNDIS USB Ethernet auto-discovery (172.2X.1YZ.51:8080)
// - Canonical Open GoPro v2.0 HTTP control (/gopro/webcam/start?res=12&fov=4) + ready-state wait
// - Automatic Keep-Alive heartbeat every 2.5s (prevents Hero 12 auto-sleep & freezes)
// - Live FOV switching (Linear / Wide / Narrow / SuperView), Battery telemetry, & Firewall UDP 8554 helper

use serde::Serialize;
use std::process::Command;
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const GOPRO_UDP_PORT: u16 = 8554;
const FIREWALL_RULE_NAME: &str = "Zekam GoPro UDP 8554";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoProDevice {
    pub ip: String,
    pub model: String,
    pub firmware: String,
    pub battery: Option<u32>,
    pub overheating: bool,
    pub webcam_status: i32,
}

fn http_client(timeout_ms: u64) -> Option<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_millis(timeout_ms))
        .timeout(Duration::from_millis(timeout_ms + 900))
        .build()
        .ok()
}

/// Scans local Windows network interfaces for GoPro RNDIS USB Ethernet subnets (172.20-29.100-199.X)
/// and derives the deterministic GoPro camera control IP (172.2X.1YZ.51).
fn find_gopro_candidate_ips() -> Vec<String> {
    let mut cmd = Command::new("ipconfig");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut candidates = Vec::new();

    for line in text.lines() {
        for token in line.split(|c: char| !c.is_ascii_digit() && c != '.') {
            if !token.starts_with("172.") {
                continue;
            }
            let parts: Vec<u8> = token.split('.').filter_map(|p| p.parse().ok()).collect();
            if parts.len() == 4
                && (20..=29).contains(&parts[1])
                && (100..=199).contains(&parts[2])
            {
                let cam_ip = format!("172.{}.{}.51", parts[1], parts[2]);
                if !candidates.contains(&cam_ip) {
                    candidates.push(cam_ip);
                }
            }
        }
    }
    candidates
}

fn probe_gopro(ip: &str) -> Option<GoProDevice> {
    let client = http_client(900)?;

    let status_val = client
        .get(format!("http://{ip}:8080/gopro/webcam/status"))
        .send()
        .ok()
        .filter(|r| r.status().is_success())
        .and_then(|r| r.json::<serde_json::Value>().ok())
        .or_else(|| {
            client
                .get(format!("http://{ip}:8080/gp/gpWebcam/STATUS"))
                .send()
                .ok()
                .filter(|r| r.status().is_success())
                .and_then(|r| r.json::<serde_json::Value>().ok())
        })?;

    let webcam_status = status_val
        .get("status")
        .and_then(|v| v.as_i64())
        .unwrap_or(0) as i32;

    let mut model = String::from("GoPro");
    let mut firmware = String::new();
    if let Ok(r) = client
        .get(format!("http://{ip}:8080/gopro/camera/info"))
        .send()
    {
        if let Ok(j) = r.json::<serde_json::Value>() {
            let info = j.get("info").unwrap_or(&j);
            if let Some(m) = info.get("model_name").and_then(|v| v.as_str()) {
                model = m.to_string();
            }
            if let Some(fw) = info.get("firmware_version").and_then(|v| v.as_str()) {
                firmware = fw.to_string();
            }
        }
    } else if let Ok(r) = client
        .get(format!("http://{ip}:8080/gp/gpControl/info"))
        .send()
    {
        if let Ok(j) = r.json::<serde_json::Value>() {
            if let Some(m) = j
                .get("info")
                .and_then(|i| i.get("model_name"))
                .and_then(|v| v.as_str())
            {
                model = m.to_string();
            }
        }
    }

    let mut battery = None;
    let mut overheating = false;
    if let Ok(r) = client
        .get(format!("http://{ip}:8080/gopro/camera/state"))
        .send()
    {
        if let Ok(j) = r.json::<serde_json::Value>() {
            if let Some(st) = j.get("status") {
                battery = st.get("70").and_then(|v| v.as_u64()).map(|v| v as u32);
                overheating = st.get("6").and_then(|v| v.as_u64()).unwrap_or(0) != 0;
            }
        }
    }

    Some(GoProDevice {
        ip: ip.to_string(),
        model,
        firmware,
        battery,
        overheating,
        webcam_status,
    })
}

fn map_resolution_code(resolution: &str) -> (u32, u32) {
    if resolution.contains("480") {
        (4, 480)
    } else if resolution.contains("720") {
        (7, 720)
    } else {
        (12, 1080)
    }
}

fn map_fov_code(fov: &str) -> u32 {
    match fov.to_ascii_lowercase().as_str() {
        "wide" => 0,
        "narrow" => 2,
        "superview" => 3,
        _ => 4, // "linear" — best distortion-free webcam view
    }
}

#[tauri::command]
pub fn discover_gopro_cameras(manual_ip: Option<String>) -> Vec<GoProDevice> {
    let mut ips = find_gopro_candidate_ips();
    if let Some(mip) = manual_ip {
        let trimmed = mip.trim().to_string();
        if !trimmed.is_empty() && !ips.contains(&trimmed) {
            ips.push(trimmed);
        }
    }

    let mut found = Vec::new();
    for ip in ips {
        if let Some(dev) = probe_gopro(&ip) {
            found.push(dev);
        }
    }
    found
}

pub fn gopro_start_internal(ip: &str, resolution: &str, fov: &str) -> Result<String, String> {
    let client = http_client(2200).ok_or_else(|| "HTTP client init error".to_string())?;
    let (v2_res, legacy_res) = map_resolution_code(resolution);
    let fov_code = map_fov_code(fov);

    // Ensure clean state if GoPro Hero 12 was left in preview/low-power/stale webcam state
    if let Ok(resp) = client
        .get(format!("http://{ip}:8080/gopro/webcam/status"))
        .send()
    {
        if let Ok(j) = resp.json::<serde_json::Value>() {
            let st = j.get("status").and_then(|v| v.as_i64()).unwrap_or(0);
            if st == 2 || st == 3 {
                let _ = client
                    .get(format!("http://{ip}:8080/gopro/webcam/stop"))
                    .send();
                std::thread::sleep(Duration::from_millis(400));
            }
        }
    }

    // Canonical Open GoPro v2.0 URL first (ideal for Hero 12 Black — standard UDP 8554 MPEG-TS!),
    // with Hero 13 explicit port/protocol and legacy Hero 8 fallbacks.
    let urls = [
        format!("http://{ip}:8080/gopro/webcam/start?res={v2_res}&fov={fov_code}"),
        format!(
            "http://{ip}:8080/gopro/webcam/start?res={v2_res}&fov={fov_code}&port={GOPRO_UDP_PORT}&protocol=TS"
        ),
        format!("http://{ip}:8080/gp/gpWebcam/START?res={legacy_res}"),
    ];

    let mut last_err = String::from("Нет ответа от GoPro");
    for url in &urls {
        match client.get(url).send() {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.text().unwrap_or_default();
                let err_code = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|j| j.get("error").and_then(|v| v.as_i64()))
                    .unwrap_or(0);
                if err_code == 0 {
                    let _ = client
                        .get(format!("http://{ip}:8080/gopro/camera/keep_alive"))
                        .send();

                    // Wait up to 1.2s for GoPro Hero 12 encoder to enter HighPowerPreview (status==2)
                    // so FFmpeg opens UDP right on a clean SPS/PPS+IDR keyframe!
                    for _ in 0..6 {
                        std::thread::sleep(Duration::from_millis(180));
                        if let Ok(sr) = client
                            .get(format!("http://{ip}:8080/gopro/webcam/status"))
                            .send()
                        {
                            if let Ok(sj) = sr.json::<serde_json::Value>() {
                                let st = sj.get("status").and_then(|v| v.as_i64()).unwrap_or(0);
                                if st == 2 {
                                    break;
                                }
                            }
                        }
                    }

                    return Ok(format!("GoPro запущена ({legacy_res}p, FOV: {fov})"));
                }
                last_err = format!("GoPro вернула error={err_code}");
            }
            Ok(resp) => {
                last_err = format!("HTTP {}", resp.status());
            }
            Err(e) => {
                last_err = format!("Нет связи с GoPro ({ip}): {e}");
            }
        }
    }

    Err(format!(
        "Не удалось запустить GoPro Webcam: {last_err}. Проверь на камере: Параметры → Подключения → USB → GoPro Connect."
    ))
}

pub fn gopro_stop_internal(ip: &str) {
    let Some(client) = http_client(1200) else {
        return;
    };
    let _ = client
        .get(format!("http://{ip}:8080/gopro/webcam/stop"))
        .send();
    let _ = client
        .get(format!("http://{ip}:8080/gopro/webcam/exit"))
        .send();
    let _ = client
        .get(format!("http://{ip}:8080/gp/gpWebcam/STOP"))
        .send();
}

pub fn send_gopro_keepalive(ip: &str) {
    if let Some(client) = http_client(900) {
        let _ = client
            .get(format!("http://{ip}:8080/gopro/camera/keep_alive"))
            .send();
    }
}

#[tauri::command]
pub fn gopro_start_webcam(ip: String, resolution: String, fov: String) -> Result<String, String> {
    gopro_start_internal(ip.trim(), &resolution, &fov)
}

#[tauri::command]
pub fn gopro_stop_webcam(ip: String) {
    if !ip.trim().is_empty() {
        gopro_stop_internal(ip.trim());
    }
}

#[tauri::command]
pub fn gopro_set_fov(ip: String, resolution: String, fov: String) -> Result<String, String> {
    gopro_start_internal(ip.trim(), &resolution, &fov)
}

#[tauri::command]
pub fn gopro_check_firewall() -> bool {
    #[cfg(target_os = "windows")]
    {
        let out = Command::new("netsh")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "advfirewall",
                "firewall",
                "show",
                "rule",
                &format!("name={FIREWALL_RULE_NAME}"),
            ])
            .output();
        return out.map(|o| o.status.success()).unwrap_or(false);
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

#[tauri::command]
pub fn gopro_allow_firewall() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let args = format!(
            "advfirewall firewall add rule name=\"{FIREWALL_RULE_NAME}\" dir=in action=allow protocol=UDP localport={GOPRO_UDP_PORT}"
        );
        let direct = Command::new("netsh")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "advfirewall",
                "firewall",
                "add",
                "rule",
                &format!("name={FIREWALL_RULE_NAME}"),
                "dir=in",
                "action=allow",
                "protocol=UDP",
                &format!("localport={GOPRO_UDP_PORT}"),
            ])
            .status();

        if direct.map(|s| s.success()).unwrap_or(false) {
            return Ok("Порт UDP 8554 для GoPro разрешён в брандмауэре ✓".to_string());
        }

        let ps = format!(
            "Start-Process netsh.exe -ArgumentList '{}' -Verb RunAs -WindowStyle Hidden -Wait",
            args.replace('\'', "''")
        );
        let status = Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-Command", &ps])
            .status()
            .map_err(|e| format!("Ошибка UAC: {e}"))?;

        if status.success() && gopro_check_firewall() {
            Ok("Порт UDP 8554 для GoPro разрешён в брандмауэре ✓".to_string())
        } else {
            Err("Не удалось добавить правило брандмауэра (нужны права администратора)".to_string())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok("OK".to_string())
    }
}
