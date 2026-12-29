use crate::standby::StandbyRenderer;
use crate::transform::{fit_bgr_to_canvas, is_crop_fill};
use std::env;
use std::ffi::OsStr;
use std::os::raw::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const SOFTCAM_CLSID: &str = "{7CE53ADD-BFF6-4B6F-8E16-1F9C6F9189C2}";
const DSHOW_VIDEO_CAT: &str = r"CLSID\{860BB310-5D01-11d0-BD3B-00A0C911CE86}\Instance";

static CAM_RUNNING: AtomicBool = AtomicBool::new(false);
static CAM_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub struct ProcessedFrame {
    pub bgr: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

static FRAME_SIGNAL: OnceLock<(Mutex<Option<ProcessedFrame>>, Condvar)> = OnceLock::new();
static FRAME_POOL: OnceLock<Mutex<Vec<Vec<u8>>>> = OnceLock::new();

fn frame_signal() -> &'static (Mutex<Option<ProcessedFrame>>, Condvar) {
    FRAME_SIGNAL.get_or_init(|| (Mutex::new(None), Condvar::new()))
}

fn frame_pool() -> &'static Mutex<Vec<Vec<u8>>> {
    FRAME_POOL.get_or_init(|| Mutex::new(Vec::with_capacity(3)))
}

/// Reuses a pre-allocated BGR frame buffer (eliminates 373 MB/s heap churn at 1080p60!).
pub fn take_pooled_frame_buf(len: usize) -> Vec<u8> {
    if let Ok(mut pool) = frame_pool().lock() {
        while let Some(mut v) = pool.pop() {
            if v.capacity() >= len {
                v.resize(len, 0);
                return v;
            }
        }
    }
    vec![0u8; len]
}

/// Returns a used BGR frame buffer to the 3-slot pool so 3-stage pipeline never allocates!
pub fn recycle_frame_buf(buf: Vec<u8>) {
    if buf.capacity() == 0 {
        return;
    }
    if let Ok(mut pool) = frame_pool().lock() {
        if pool.len() < 3 {
            pool.push(buf);
        }
    }
}

type FnScCreateCamera = unsafe extern "C" fn(i32, i32, f32) -> *mut c_void;
type FnScWaitForConnection = unsafe extern "C" fn(*mut c_void, f32) -> bool;
type FnScSendFrame = unsafe extern "C" fn(*mut c_void, *const u8);
type FnScDeleteCamera = unsafe extern "C" fn(*mut c_void) -> bool;

struct SoftcamApi {
    create_camera: FnScCreateCamera,
    wait_for_connection: FnScWaitForConnection,
    send_frame: FnScSendFrame,
    delete_camera: FnScDeleteCamera,
}

unsafe impl Send for SoftcamApi {}
unsafe impl Sync for SoftcamApi {}

static SOFTCAM_API: OnceLock<Option<SoftcamApi>> = OnceLock::new();

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn load_softcam_api() -> Option<&'static SoftcamApi> {
    SOFTCAM_API
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Ok(exe) = env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join("softcam.dll"));
                }
            }
            candidates.push(PathBuf::from(r"C:\Program Files\Zekam\softcam.dll"));
            candidates.push(PathBuf::from(r"E:\Zekam\softcam.dll"));
            candidates.push(PathBuf::from("softcam.dll"));

            let mut module = None;
            for path in candidates {
                let wide = to_wide_null(path.as_os_str());
                if let Ok(h) = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
                    module = Some(h);
                    break;
                }
            }
            let hmod = module?;

            unsafe {
                let p_create = GetProcAddress(hmod, PCSTR(b"scCreateCamera\0".as_ptr()))?;
                let p_wait = GetProcAddress(hmod, PCSTR(b"scWaitForConnection\0".as_ptr()))?;
                let p_send = GetProcAddress(hmod, PCSTR(b"scSendFrame\0".as_ptr()))?;
                let p_del = GetProcAddress(hmod, PCSTR(b"scDeleteCamera\0".as_ptr()))?;
                Some(SoftcamApi {
                    create_camera: std::mem::transmute(p_create),
                    wait_for_connection: std::mem::transmute(p_wait),
                    send_frame: std::mem::transmute(p_send),
                    delete_camera: std::mem::transmute(p_del),
                })
            }
        })
        .as_ref()
}

pub fn is_cam_running() -> bool {
    CAM_RUNNING.load(Ordering::Relaxed)
}

pub fn push_frame(frame: ProcessedFrame) {
    if CAM_RUNNING.load(Ordering::Relaxed) {
        let (lock, cvar) = frame_signal();
        let old = {
            let mut g = lock.lock().unwrap();
            let prev = g.replace(frame);
            cvar.notify_one();
            prev
        };
        if let Some(dropped) = old {
            recycle_frame_buf(dropped.bgr);
        }
    } else {
        recycle_frame_buf(frame.bgr);
    }
}

pub fn stop_cam_internal() {
    CAM_RUNNING.store(false, Ordering::Relaxed);
    let (lock, cvar) = frame_signal();
    {
        let mut g = lock.lock().unwrap();
        *g = None;
        cvar.notify_all();
    }
    if let Some(handle) = CAM_THREAD.lock().unwrap().take() {
        let _ = handle.join();
    }
    if let Ok(mut pool) = frame_pool().lock() {
        pool.clear();
        pool.shrink_to_fit();
    }
}

#[tauri::command]
pub fn init_cam(on: bool, height: u32, width: u32, fps: Option<f32>) {
    let target_fps = fps.unwrap_or(60.0).clamp(15.0, 120.0);
    let safe_w = width.max(320);
    let safe_h = height.max(240);
    println!("Cam Init on={on} {safe_w}x{safe_h} @ {target_fps} FPS (unthrottled scSendFrame)");

    if on {
        if CAM_RUNNING.load(Ordering::Relaxed) {
            stop_cam_internal();
        }
        CAM_RUNNING.store(true, Ordering::Relaxed);
        let handle = thread::spawn(move || {
            start_cam(safe_h, safe_w, target_fps);
        });
        *CAM_THREAD.lock().unwrap() = Some(handle);
    } else {
        stop_cam_internal();
    }
}

fn start_cam(height: u32, width: u32, _fps: f32) {
    let Some(api) = load_softcam_api() else {
        println!("softcam.dll not found — cannot start virtual camera");
        CAM_RUNNING.store(false, Ordering::Relaxed);
        return;
    };

    // CRITICAL X280 / LOW-END OPTIMIZATION:
    // Passing frame_rate = 0.0 disables softcam's internal Sleep(16.67ms) timer limiter!
    // Benchmarked on ThinkPad X280 (i5-8350U): 60.0 -> 16.67-18.85ms blocking Sleep (timer aliasing drops FPS to ~20);
    // 0.0 -> 0.81ms non-blocking memcpy (1238 FPS max), paced cleanly by the real camera stream!
    let cam = unsafe { (api.create_camera)(width as i32, height as i32, 0.0) };
    if cam.is_null() {
        println!("scCreateCamera returned null!");
        CAM_RUNNING.store(false, Ordering::Relaxed);
        return;
    }

    let mut waited = 0;
    while CAM_RUNNING.load(Ordering::Relaxed) && waited < 60 {
        if unsafe { (api.wait_for_connection)(cam, 0.25) } {
            break;
        }
        waited += 1;
    }

    let expected_len = (width * height * 3) as usize;
    let mut bgr_canvas: Vec<u8> = Vec::new();
    let mut standby: Option<StandbyRenderer> = None;
    let started_at = Instant::now();
    let mut last_real_frame: Option<Instant> = None;
    let mut last_standby_tick = Instant::now() - Duration::from_secs(1);

    let (lock, cvar) = frame_signal();

    while CAM_RUNNING.load(Ordering::Relaxed) {
        let frame = {
            let mut guard = lock.lock().unwrap();
            if guard.is_none() && CAM_RUNNING.load(Ordering::Relaxed) {
                let connected = crate::sender::is_stream_connected();
                let wait_dur = if connected {
                    Duration::from_millis(120)
                } else {
                    Duration::from_millis(66)
                };
                let (g, _) = cvar.wait_timeout(guard, wait_dur).unwrap();
                guard = g;
            }
            guard.take()
        };

        if !CAM_RUNNING.load(Ordering::Relaxed) {
            if let Some(f) = frame {
                recycle_frame_buf(f.bgr);
            }
            break;
        }

        if let Some(frame) = frame {
            last_real_frame = Some(Instant::now());
            if standby.is_some() {
                standby = None;
            }
            if frame.width == width && frame.height == height && frame.bgr.len() == expected_len {
                unsafe { (api.send_frame)(cam, frame.bgr.as_ptr()) };
            } else {
                if bgr_canvas.len() != expected_len {
                    bgr_canvas.resize(expected_len, 0);
                }
                fit_bgr_to_canvas(
                    &frame.bgr,
                    frame.width,
                    frame.height,
                    &mut bgr_canvas,
                    width,
                    height,
                    is_crop_fill(),
                );
                unsafe { (api.send_frame)(cam, bgr_canvas.as_ptr()) };
            }
            recycle_frame_buf(frame.bgr);
            continue;
        }

        let connected = crate::sender::is_stream_connected();
        let idle = !connected
            && match last_real_frame {
                None => true,
                Some(t) => t.elapsed() >= Duration::from_millis(800),
            };
        if idle && last_standby_tick.elapsed() >= Duration::from_millis(66) {
            let renderer = standby.get_or_insert_with(|| StandbyRenderer::new(width, height));
            let bgr = renderer.render_frame(started_at.elapsed().as_secs_f32());
            unsafe { (api.send_frame)(cam, bgr.as_ptr()) };
            last_standby_tick = Instant::now();
        }
    }

    unsafe { (api.delete_camera)(cam) };
    println!("Virtual cam loop stopped");
}

fn find_softcam_instance_subkey() -> Option<(String, String)> {
    let query_path = format!(r"HKCR\{DSHOW_VIDEO_CAT}");
    let out = Command::new("reg")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["query", &query_path, "/s"])
        .output()
        .ok()?;

    let text = String::from_utf8_lossy(&out.stdout);
    let mut current_key = String::new();
    let mut current_friendly = String::new();
    let mut matched_clsid = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with("HKEY_CLASSES_ROOT\\") {
            if matched_clsid && !current_key.is_empty() {
                return Some((current_key, current_friendly));
            }
            current_key = line
                .strip_prefix("HKEY_CLASSES_ROOT\\")
                .unwrap_or("")
                .to_string();
            current_friendly.clear();
            matched_clsid = current_key.ends_with("AWC Virtual Cam");
        } else if line.starts_with("CLSID") && line.to_uppercase().contains(SOFTCAM_CLSID) {
            matched_clsid = true;
        } else if line.starts_with("FriendlyName") {
            if let Some(idx) = line.find("REG_SZ") {
                current_friendly = line[(idx + 6)..].trim().to_string();
            }
        }
    }

    if matched_clsid && !current_key.is_empty() {
        return Some((current_key, current_friendly));
    }
    None
}

#[tauri::command]
pub fn get_virtual_cam_name() -> String {
    if let Some((_, friendly)) = find_softcam_instance_subkey() {
        if !friendly.is_empty() {
            return friendly;
        }
    }
    "Zekam".to_string()
}

#[tauri::command]
pub fn rename_virtual_cam(new_name: String) -> Result<String, String> {
    let clean = new_name.trim().replace('"', "");
    if clean.is_empty() || clean.len() > 64 {
        return Err("Имя камеры должно быть от 1 до 64 символов".to_string());
    }

    let subkey = find_softcam_instance_subkey()
        .map(|(k, _)| k)
        .unwrap_or_else(|| format!(r"{DSHOW_VIDEO_CAT}\AWC Virtual Cam"));

    let hklm_path = format!(r"HKLM\SOFTWARE\Classes\{subkey}");
    let hkcu_path = format!(r"HKCU\Software\Classes\{subkey}");
    let clsid_hklm = format!(r"HKLM\SOFTWARE\Classes\CLSID\{SOFTCAM_CLSID}");

    let direct = Command::new("reg")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["add", &hklm_path, "/v", "FriendlyName", "/t", "REG_SZ", "/d", &clean, "/f"])
        .status();

    let hklm_ok = direct.map(|s| s.success()).unwrap_or(false);

    if hklm_ok {
        let _ = Command::new("reg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["add", &clsid_hklm, "/ve", "/t", "REG_SZ", "/d", &clean, "/f"])
            .status();
    } else {
        let escaped = clean.replace('\'', "''");
        let ps_script = format!(
            "$args1 = 'add \"{hklm_path}\" /v FriendlyName /t REG_SZ /d \"{escaped}\" /f'; \
             Start-Process reg.exe -ArgumentList $args1 -Verb RunAs -WindowStyle Hidden -Wait"
        );
        let status = Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-Command", &ps_script])
            .status()
            .map_err(|e| format!("Ошибка запуска UAC: {e}"))?;

        if !status.success() {
            return Err("Не удалось обновить имя камеры (нужно подтвердить права администратора)".to_string());
        }
    }

    let hkcu_exists = Command::new("reg")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["query", &hkcu_path])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if hkcu_exists {
        let _ = Command::new("reg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["add", &hkcu_path, "/v", "FriendlyName", "/t", "REG_SZ", "/d", &clean, "/f"])
            .status();
    }

    Ok(get_virtual_cam_name())
}
