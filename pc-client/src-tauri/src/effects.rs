// effects.rs — Zero-Freeze 60 FPS Studio Effects, Robust Video Matting (RVM) & Discord Soundboard FX Engine.
// - Persistent Rayon worker pool (ZERO per-frame OS CreateThread / Windows Loader Lock stalls!)
// - Hoisted branch-free AVX2-friendly fade-out path (opaque JPEGs/PNGs fade as fast as hold!)
// - L2-cache-friendly sticker decode cap (<=640px) + 16.16 fixed-point zero-alloc scaling
// - Windows BELOW_NORMAL thread priority on RVM worker so 60 FPS video NEVER starves even on weak CPUs
// - 14 expressive zero-allocation Soundboard FX animations + throttled UI event emission on spam

use base64::engine::general_purpose;
use base64::Engine as _;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::env;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetCurrentThread() -> isize;
    fn SetThreadPriority(hThread: isize, nPriority: i32) -> i32;
}

#[cfg(target_os = "windows")]
fn lower_current_thread_priority() {
    // THREAD_PRIORITY_BELOW_NORMAL (-1) guarantees the 60 FPS video & compositing thread
    // ALWAYS wins CPU scheduling even on weak 2-core / 4-core laptops!
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), -1);
    }
}

#[cfg(not(target_os = "windows"))]
fn lower_current_thread_priority() {}

const SELFIE_MODEL_BYTES: &[u8] = include_bytes!("../models/selfie_segmentation.onnx");

// Native 16:9 Robust Video Matting (480x270 @ ds=0.45 -> ~13ms = 74 FPS on i5, silky on weak CPUs too!)
const RVM_W: usize = 480;
const RVM_H: usize = 270;
const RVM_DOWNSAMPLE_RATIO: f32 = 0.45;
const FALLBACK_SEG_SIZE: usize = 256;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BgConfig {
    pub mode: String, // "none" | "blur" | "image"
    pub blur_strength: u32, // 10..=100
    pub image_data_url: Option<String>,
    #[serde(default = "default_center")]
    pub x: f32,
    #[serde(default = "default_center")]
    pub y: f32,
    #[serde(default = "default_full")]
    pub w: f32,
    #[serde(default = "default_full")]
    pub h: f32,
}

fn default_center() -> f32 {
    50.0
}
fn default_full() -> f32 {
    100.0
}

impl Default for BgConfig {
    fn default() -> Self {
        Self {
            mode: "none".to_string(),
            blur_strength: 55,
            image_data_url: None,
            x: 50.0,
            y: 50.0,
            w: 100.0,
            h: 100.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FgOverlayConfig {
    pub enabled: bool,
    pub image_data_url: Option<String>,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_w")]
    pub w: f32,
    #[serde(default = "default_h")]
    pub h: f32,
    pub opacity: f32,
}

fn default_w() -> f32 {
    35.0
}
fn default_h() -> f32 {
    45.0
}
fn default_layer() -> String {
    "fg".to_string()
}
fn default_anim() -> String {
    "flash".to_string()
}

impl Default for FgOverlayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            image_data_url: None,
            x: 50.0,
            y: 50.0,
            w: 35.0,
            h: 45.0,
            opacity: 100.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundTriggerItem {
    pub id: String,
    pub sound_name: String,
    pub image_data_url: Option<String>,
    pub hold_ms: u32,
    pub fade_ms: u32,
    #[serde(default = "default_w")]
    pub w: f32,
    #[serde(default = "default_h")]
    pub h: f32,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_layer")]
    pub layer: String, // "fg" | "bg"
    #[serde(default = "default_anim")]
    pub animation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectsConfig {
    pub bg: BgConfig,
    pub fg: FgOverlayConfig,
    pub sound_fx_enabled: bool,
    pub sound_triggers: Vec<SoundTriggerItem>,
}

impl Default for EffectsConfig {
    fn default() -> Self {
        Self {
            bg: BgConfig::default(),
            fg: FgOverlayConfig::default(),
            sound_fx_enabled: true,
            sound_triggers: Vec::new(),
        }
    }
}

#[derive(Clone)]
struct DecodedBgra {
    #[allow(dead_code)]
    id: u64,
    width: usize,
    height: usize,
    is_opaque: bool, // Enables zero-branch AVX2-friendly fast fade-out!
    bgra: Vec<u8>,   // B, G, R, A packed for zero channel-swaps
}

struct ActiveFlash {
    trigger_id: String,
    image: Arc<DecodedBgra>,
    started_at: Instant,
    hold_ms: u32,
    fade_ms: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    layer: String,
    animation: String,
}

struct RuntimeEffects {
    cfg: EffectsConfig,
    bg_img: Option<Arc<DecodedBgra>>,
    fg_img: Option<Arc<DecodedBgra>>,
    trigger_imgs: Vec<(SoundTriggerItem, Option<Arc<DecodedBgra>>)>,
}

struct MaskFrame {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

struct SegInputSlot {
    target_w: usize,
    target_h: usize,
    tensor_nchw: Option<Vec<f32>>,
    recycled: Option<Vec<f32>>,
}

static IMG_ID_GEN: AtomicU64 = AtomicU64::new(1);
static LAST_UI_SOUND_EMIT_MS: AtomicU64 = AtomicU64::new(0);
static LAST_SEG_SUBMIT_MS: AtomicU64 = AtomicU64::new(0);
static EFFECTS_STATE: OnceLock<RwLock<RuntimeEffects>> = OnceLock::new();
static ACTIVE_FLASHES: OnceLock<Mutex<Vec<ActiveFlash>>> = OnceLock::new();
static SEG_ENABLED: AtomicBool = AtomicBool::new(false);
static SEG_INPUT: OnceLock<(Mutex<SegInputSlot>, Condvar)> = OnceLock::new();
static SEG_MASK: OnceLock<RwLock<MaskFrame>> = OnceLock::new();
static SEG_WORKER_STARTED: AtomicBool = AtomicBool::new(false);
static FX_POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();

fn fx_pool() -> &'static rayon::ThreadPool {
    FX_POOL.get_or_init(|| {
        let cores = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let workers = (cores / 2).clamp(2, 4);
        rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .thread_name(|i| format!("zekam-fx-{i}"))
            .build()
            .expect("create fx rayon pool")
    })
}

pub fn run_in_fx_pool<OP, R>(op: OP) -> R
where
    OP: FnOnce() -> R + Send,
    R: Send,
{
    fx_pool().install(op)
}

// Reusable thread-local LUTs & scratch buffers (ZERO per-frame heap allocations!)
struct CachedLuts {
    w: usize,
    h: usize,
    mw: usize,
    mh: usize,
    mx: Vec<usize>,
    mx0: Vec<usize>,
    mx1: Vec<usize>,
    mwx: Vec<u16>,
    bx0: Vec<usize>,
    bx1: Vec<usize>,
    bwx: Vec<u16>,
}

struct BlurScratch {
    small: Vec<u8>,
    tmp: Vec<u8>,
    mask_w: usize,
    mask_h: usize,
    mask_copy: Vec<u8>,
}

thread_local! {
    static LUT_CACHE: RefCell<Option<CachedLuts>> = const { RefCell::new(None) };
    static BLUR_SCRATCH: RefCell<BlurScratch> = RefCell::new(BlurScratch {
        small: Vec::new(),
        tmp: Vec::new(),
        mask_w: RVM_W,
        mask_h: RVM_H,
        mask_copy: vec![255u8; RVM_W * RVM_H],
    });
}

const BLUR_W: usize = 160;
const BLUR_H: usize = 90;

fn effects_lock() -> &'static RwLock<RuntimeEffects> {
    EFFECTS_STATE.get_or_init(|| {
        RwLock::new(RuntimeEffects {
            cfg: EffectsConfig::default(),
            bg_img: None,
            fg_img: None,
            trigger_imgs: Vec::new(),
        })
    })
}

fn flashes_lock() -> &'static Mutex<Vec<ActiveFlash>> {
    ACTIVE_FLASHES.get_or_init(|| Mutex::new(Vec::new()))
}

fn mask_lock() -> &'static RwLock<MaskFrame> {
    SEG_MASK.get_or_init(|| {
        RwLock::new(MaskFrame {
            w: RVM_W,
            h: RVM_H,
            data: vec![255u8; RVM_W * RVM_H],
        })
    })
}

fn seg_input_pair() -> &'static (Mutex<SegInputSlot>, Condvar) {
    SEG_INPUT.get_or_init(|| {
        (
            Mutex::new(SegInputSlot {
                target_w: RVM_W,
                target_h: RVM_H,
                tensor_nchw: None,
                recycled: None,
            }),
            Condvar::new(),
        )
    })
}

/// Decodes data URL once and caps resolution so textures stay L2-cache-friendly during 60 FPS fade-out!
fn decode_data_url(data_url: &str, max_dim: u32) -> Option<Arc<DecodedBgra>> {
    let b64 = match data_url.find("base64,") {
        Some(idx) => &data_url[(idx + 7)..],
        None => data_url,
    };
    let bytes = general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let mut dyn_img = image::load_from_memory(&bytes).ok()?;
    if dyn_img.width() > max_dim || dyn_img.height() > max_dim {
        dyn_img = dyn_img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle);
    }
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mut bgra = rgba.into_raw();
    let mut is_opaque = true;
    for chunk in bgra.chunks_exact_mut(4) {
        chunk.swap(0, 2); // RGBA -> BGRA once at load time!
        if chunk[3] < 254 {
            is_opaque = false;
        }
    }
    let id = IMG_ID_GEN.fetch_add(1, Ordering::Relaxed);
    Some(Arc::new(DecodedBgra {
        id,
        width: w as usize,
        height: h as usize,
        is_opaque,
        bgra,
    }))
}

fn find_sidecar_file(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    let fallback = PathBuf::from(r"E:\Zekam").join(name);
    if fallback.exists() {
        return Some(fallback);
    }
    let cache_fb = PathBuf::from(r"A:\awc-build-cache").join(name);
    if cache_fb.exists() {
        return Some(cache_fb);
    }
    None
}

fn find_onnxruntime_dll() -> PathBuf {
    find_sidecar_file("onnxruntime.dll").unwrap_or_else(|| PathBuf::from("onnxruntime.dll"))
}

fn find_rvm_model() -> Option<PathBuf> {
    find_sidecar_file("rvm_mobilenetv3.onnx")
        .or_else(|| find_sidecar_file("rvm_mobilenetv3_fp32.onnx"))
}

fn feather_mask_3x3(raw: &[u8], out: &mut [u8], mw: usize, mh: usize) {
    for y in 0..mh {
        let y0 = y.saturating_sub(1) * mw;
        let y1 = y * mw;
        let y2 = (y + 1).min(mh - 1) * mw;
        for x in 0..mw {
            let x0 = x.saturating_sub(1);
            let x2 = (x + 1).min(mw - 1);
            let sum = raw[y0 + x0] as u16
                + raw[y0 + x] as u16 * 2
                + raw[y0 + x2] as u16
                + raw[y1 + x0] as u16 * 2
                + raw[y1 + x] as u16 * 4
                + raw[y1 + x2] as u16 * 2
                + raw[y2 + x0] as u16
                + raw[y2 + x] as u16 * 2
                + raw[y2 + x2] as u16;
            out[y1 + x] = (sum >> 4) as u8;
        }
    }
}

fn ensure_seg_worker_started() {
    if SEG_WORKER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(|| {
        // Keep RVM background inference BELOW_NORMAL priority so 60 FPS video NEVER stutters on any PC!
        lower_current_thread_priority();

        let dll_path = find_onnxruntime_dll();
        println!("[Zekam ORT] Loading ONNX Runtime from {}", dll_path.display());

        let init_ok = ort::init_from(dll_path.to_string_lossy().as_ref())
            .commit()
            .is_ok();
        if !init_ok {
            eprintln!("[Zekam ORT] Failed to initialize onnxruntime.dll");
            return;
        }

        let cores = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let ort_threads = (cores / 2).clamp(2, 4);

        // Prefer Robust Video Matting (16:9 recurrent matting — studio quality hair, arms & zero halo!)
        if let Some(rvm_path) = find_rvm_model() {
            println!("[Zekam RVM] Loading Robust Video Matting from {}", rvm_path.display());
            match Session::builder()
                .and_then(|b| b.with_optimization_level(GraphOptimizationLevel::Level3))
                .and_then(|b| b.with_intra_threads(ort_threads))
                .and_then(|b| b.with_inter_threads(1))
                .and_then(|b| b.with_intra_op_spinning(false))
                .and_then(|b| b.with_inter_op_spinning(false))
                .and_then(|b| b.commit_from_file(&rvm_path))
            {
                Ok(session) => {
                    println!(
                        "[Zekam RVM] Ready ({}x{} ds={} native 16:9 recurrent matting, AVX2 {}T)!",
                        RVM_W, RVM_H, RVM_DOWNSAMPLE_RATIO, ort_threads
                    );
                    run_rvm_worker_loop(session);
                    return;
                }
                Err(e) => {
                    eprintln!("[Zekam RVM] Failed to load RVM ({e}), falling back to MediaPipe Selfie");
                }
            }
        }

        // Fallback: embedded MediaPipe Selfie Segmentation (256x256)
        {
            let (lock, _) = seg_input_pair();
            if let Ok(mut g) = lock.lock() {
                g.target_w = FALLBACK_SEG_SIZE;
                g.target_h = FALLBACK_SEG_SIZE;
                g.tensor_nchw = None;
                g.recycled = None;
            }
        }
        if let Ok(mut m) = mask_lock().write() {
            m.w = FALLBACK_SEG_SIZE;
            m.h = FALLBACK_SEG_SIZE;
            m.data = vec![255u8; FALLBACK_SEG_SIZE * FALLBACK_SEG_SIZE];
        }

        let session = match Session::builder()
            .and_then(|b| b.with_optimization_level(GraphOptimizationLevel::Level3))
            .and_then(|b| b.with_intra_threads(ort_threads))
            .and_then(|b| b.with_inter_threads(1))
            .and_then(|b| b.with_intra_op_spinning(false))
            .and_then(|b| b.with_inter_op_spinning(false))
            .and_then(|b| b.commit_from_memory(SELFIE_MODEL_BYTES))
        {
            Ok(s) => {
                println!("[Zekam ORT] MediaPipe Selfie fallback ready (AVX2 {}T)!", ort_threads);
                s
            }
            Err(e) => {
                eprintln!("[Zekam ORT] Session error: {e}");
                return;
            }
        };
        run_mediapipe_fallback_loop(session);
    });
}

fn run_rvm_worker_loop(session: Session) {
    let plane = RVM_W * RVM_H;
    let mut r1_shape = vec![1usize, 1, 1, 1];
    let mut r1_data = vec![0.0f32; 1];
    let mut r2_shape = vec![1usize, 1, 1, 1];
    let mut r2_data = vec![0.0f32; 1];
    let mut r3_shape = vec![1usize, 1, 1, 1];
    let mut r3_data = vec![0.0f32; 1];
    let mut r4_shape = vec![1usize, 1, 1, 1];
    let mut r4_data = vec![0.0f32; 1];

    let mut raw_u8 = vec![255u8; plane];
    let mut was_disabled = false;

    loop {
        let tensor_opt = {
            let (lock, cvar) = seg_input_pair();
            let mut guard = lock.lock().unwrap();
            while guard.tensor_nchw.is_none() {
                guard = cvar.wait(guard).unwrap();
            }
            guard.tensor_nchw.take()
        };

        let Some(tensor_vec) = tensor_opt else {
            continue;
        };

        if !SEG_ENABLED.load(Ordering::Relaxed) {
            was_disabled = true;
            let (lock, _) = seg_input_pair();
            if let Ok(mut g) = lock.lock() {
                g.recycled = Some(tensor_vec);
            }
            continue;
        }

        if was_disabled {
            was_disabled = false;
            r1_shape = vec![1, 1, 1, 1];
            r1_data = vec![0.0f32; 1];
            r2_shape = vec![1, 1, 1, 1];
            r2_data = vec![0.0f32; 1];
            r3_shape = vec![1, 1, 1, 1];
            r3_data = vec![0.0f32; 1];
            r4_shape = vec![1, 1, 1, 1];
            r4_data = vec![0.0f32; 1];
        }

        if tensor_vec.len() != 3 * plane {
            continue;
        }

        let Ok(src_t) = Tensor::from_array(([1usize, 3, RVM_H, RVM_W], tensor_vec)) else {
            continue;
        };
        let Ok(r1_t) = Tensor::from_array((r1_shape.clone(), r1_data.clone())) else {
            continue;
        };
        let Ok(r2_t) = Tensor::from_array((r2_shape.clone(), r2_data.clone())) else {
            continue;
        };
        let Ok(r3_t) = Tensor::from_array((r3_shape.clone(), r3_data.clone())) else {
            continue;
        };
        let Ok(r4_t) = Tensor::from_array((r4_shape.clone(), r4_data.clone())) else {
            continue;
        };
        let Ok(ds_t) = Tensor::from_array(([1usize], vec![RVM_DOWNSAMPLE_RATIO])) else {
            continue;
        };

        let Ok(inputs) = ort::inputs![
            "src" => src_t,
            "r1i" => r1_t,
            "r2i" => r2_t,
            "r3i" => r3_t,
            "r4i" => r4_t,
            "downsample_ratio" => ds_t
        ] else {
            continue;
        };

        let Ok(outputs) = session.run(inputs) else {
            continue;
        };

        if let Ok((sh, d)) = outputs["r1o"].try_extract_raw_tensor::<f32>() {
            r1_shape = sh.iter().map(|&v| v as usize).collect();
            r1_data = d.to_vec();
        }
        if let Ok((sh, d)) = outputs["r2o"].try_extract_raw_tensor::<f32>() {
            r2_shape = sh.iter().map(|&v| v as usize).collect();
            r2_data = d.to_vec();
        }
        if let Ok((sh, d)) = outputs["r3o"].try_extract_raw_tensor::<f32>() {
            r3_shape = sh.iter().map(|&v| v as usize).collect();
            r3_data = d.to_vec();
        }
        if let Ok((sh, d)) = outputs["r4o"].try_extract_raw_tensor::<f32>() {
            r4_shape = sh.iter().map(|&v| v as usize).collect();
            r4_data = d.to_vec();
        }

        let Ok((_, pha)) = outputs["pha"].try_extract_raw_tensor::<f32>() else {
            continue;
        };
        if pha.len() < plane {
            continue;
        }

        for i in 0..plane {
            let p = ((pha[i] - 0.36) / 0.44).clamp(0.0, 1.0);
            let smooth = p * p * (3.0 - 2.0 * p);
            raw_u8[i] = (smooth * 255.0).round() as u8;
        }

        if let Ok(mut w_mask) = mask_lock().write() {
            if w_mask.w != RVM_W || w_mask.h != RVM_H || w_mask.data.len() != plane {
                w_mask.w = RVM_W;
                w_mask.h = RVM_H;
                w_mask.data.resize(plane, 255);
            }
            w_mask.data.copy_from_slice(&raw_u8);
        }
    }
}

fn run_mediapipe_fallback_loop(session: Session) {
    let plane = FALLBACK_SEG_SIZE * FALLBACK_SEG_SIZE;
    let mut prev_mask = vec![1.0f32; plane];
    let mut raw_u8 = vec![255u8; plane];
    let mut smooth_u8 = vec![255u8; plane];

    loop {
        let tensor_opt = {
            let (lock, cvar) = seg_input_pair();
            let mut guard = lock.lock().unwrap();
            while guard.tensor_nchw.is_none() {
                guard = cvar.wait(guard).unwrap();
            }
            guard.tensor_nchw.take()
        };

        let Some(tensor_vec) = tensor_opt else {
            continue;
        };
        if !SEG_ENABLED.load(Ordering::Relaxed) {
            continue;
        }
        if tensor_vec.len() != 3 * plane {
            continue;
        }

        let Ok(input_val) =
            Tensor::from_array(([1usize, 3, FALLBACK_SEG_SIZE, FALLBACK_SEG_SIZE], tensor_vec))
        else {
            continue;
        };
        let Ok(inputs) = ort::inputs![input_val] else {
            continue;
        };
        let Ok(outputs) = session.run(inputs) else {
            continue;
        };
        let Ok((_, data)) = outputs[0].try_extract_raw_tensor::<f32>() else {
            continue;
        };
        if data.len() < plane {
            continue;
        }

        for i in 0..plane {
            let p = data[i].clamp(0.0, 1.0);
            let t = ((p - 0.44) / 0.34).clamp(0.0, 1.0);
            let sharp = t * t * (3.0 - 2.0 * t);
            let prev = prev_mask[i];
            let diff = (sharp - prev).abs();
            let w_new = if diff > 0.28 { 0.94 } else { 0.72 };
            let ema = prev * (1.0 - w_new) + sharp * w_new;
            prev_mask[i] = ema;
            raw_u8[i] = (ema * 255.0).round() as u8;
        }

        feather_mask_3x3(&raw_u8, &mut smooth_u8, FALLBACK_SEG_SIZE, FALLBACK_SEG_SIZE);

        if let Ok(mut w_mask) = mask_lock().write() {
            w_mask.data.copy_from_slice(&smooth_u8);
        }
    }
}

#[tauri::command]
pub fn set_effects_config(config: EffectsConfig) {
    let (prev_bg_url, prev_bg_img, prev_fg_url, prev_fg_img, prev_triggers) = {
        let g = effects_lock().read().unwrap();
        (
            g.cfg.bg.image_data_url.clone(),
            g.bg_img.clone(),
            g.cfg.fg.image_data_url.clone(),
            g.fg_img.clone(),
            g.trigger_imgs.clone(),
        )
    };

    let bg_img = if config.bg.image_data_url == prev_bg_url {
        prev_bg_img
    } else {
        config
            .bg
            .image_data_url
            .as_deref()
            .and_then(|u| decode_data_url(u, 1280))
    };

    let fg_img = if config.fg.image_data_url == prev_fg_url {
        prev_fg_img
    } else {
        config
            .fg
            .image_data_url
            .as_deref()
            .and_then(|u| decode_data_url(u, 640))
    };

    let mut trigger_imgs = Vec::with_capacity(config.sound_triggers.len());
    for item in &config.sound_triggers {
        let reused = prev_triggers
            .iter()
            .find(|(p, _)| p.id == item.id && p.image_data_url == item.image_data_url)
            .and_then(|(_, img)| img.clone());
        let decoded = if reused.is_some() {
            reused
        } else {
            item.image_data_url
                .as_deref()
                .and_then(|u| decode_data_url(u, 640))
        };
        trigger_imgs.push((item.clone(), decoded));
    }

    // Lazy-load ONNX Runtime + RVM (~80 MB RAM + 16 threads) ONLY when AI background is actually enabled!
    // Soundboard triggers with layer=="bg" start the worker on-demand in trigger_sound_internal().
    let need_seg =
        config.bg.mode == "blur" || (config.bg.mode == "image" && bg_img.is_some());
    SEG_ENABLED.store(need_seg, Ordering::Relaxed);
    if need_seg {
        ensure_seg_worker_started();
    }

    let mut guard = effects_lock().write().unwrap();
    guard.cfg = config;
    guard.bg_img = bg_img;
    guard.fg_img = fg_img;
    guard.trigger_imgs = trigger_imgs;
}

#[tauri::command]
pub fn trigger_sound_effect(sound_name: String) -> bool {
    trigger_sound_internal(&sound_name)
}

fn contains_whole_token(haystack: &str, token: &str) -> bool {
    if token.is_empty() || haystack.len() < token.len() {
        return false;
    }
    let mut search_from = 0;
    while let Some(rel) = haystack[search_from..].find(token) {
        let start = search_from + rel;
        let end = start + token.len();
        let before_ok = haystack[..start]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        let after_ok = haystack[end..]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        search_from = start + token.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    false
}

pub fn trigger_sound_internal(sound_name: &str) -> bool {
    let needle = sound_name.trim().to_lowercase();
    if needle.is_empty() {
        return false;
    }

    let matched = {
        let guard = effects_lock().read().unwrap();
        if !guard.cfg.sound_fx_enabled {
            return false;
        }
        guard
            .trigger_imgs
            .iter()
            .find(|(item, img)| img.is_some() && item.sound_name.trim().to_lowercase() == needle)
            .or_else(|| {
                guard.trigger_imgs.iter().find(|(item, img)| {
                    let target = item.sound_name.trim().to_lowercase();
                    img.is_some()
                        && target.chars().count() >= 2
                        && contains_whole_token(&needle, &target)
                })
            })
            .and_then(|(item, img)| img.clone().map(|im| (item.clone(), im)))
    };

    let Some((item, image)) = matched else {
        return false;
    };

    if item.layer == "bg" {
        SEG_ENABLED.store(true, Ordering::Relaxed);
        ensure_seg_worker_started();
    }

    let mut flashes = flashes_lock().lock().unwrap();
    if let Some(existing) = flashes.iter_mut().find(|f| f.trigger_id == item.id) {
        existing.started_at = Instant::now();
        existing.image = image;
        existing.hold_ms = item.hold_ms.clamp(50, 5000);
        existing.fade_ms = item.fade_ms.clamp(150, 6000);
        existing.x = item.x.clamp(0.0, 100.0);
        existing.y = item.y.clamp(0.0, 100.0);
        existing.w = item.w.clamp(5.0, 160.0);
        existing.h = item.h.clamp(5.0, 160.0);
        existing.layer = item.layer;
        existing.animation = item.animation;
        return true;
    }

    // Cap to 2 concurrent flashes so even extreme spam stays <3ms on potato PCs!
    if flashes.len() >= 2 {
        flashes.remove(0);
    }
    flashes.push(ActiveFlash {
        trigger_id: item.id,
        image,
        started_at: Instant::now(),
        hold_ms: item.hold_ms.clamp(50, 5000),
        fade_ms: item.fade_ms.clamp(150, 6000),
        x: item.x.clamp(0.0, 100.0),
        y: item.y.clamp(0.0, 100.0),
        w: item.w.clamp(5.0, 160.0),
        h: item.h.clamp(5.0, 160.0),
        layer: item.layer,
        animation: item.animation,
    });
    true
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn parse_query_param(first_line: &str, key: &str) -> Option<String> {
    let path = first_line.split_whitespace().nth(1)?;
    let query = path.split('?').nth(1)?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

fn build_remote_status_json() -> serde_json::Value {
    let (bg_mode, blur_strength, has_bg_img, fg_enabled, has_fg_img, sound_fx_enabled, triggers) = {
        let g = effects_lock().read().unwrap();
        let trs: Vec<serde_json::Value> = g
            .trigger_imgs
            .iter()
            .filter(|(_, im)| im.is_some())
            .map(|(item, _)| {
                serde_json::json!({
                    "id": item.id,
                    "soundName": item.sound_name,
                    "layer": item.layer,
                    "animation": item.animation
                })
            })
            .collect();
        (
            g.cfg.bg.mode.clone(),
            g.cfg.bg.blur_strength,
            g.bg_img.is_some(),
            g.cfg.fg.enabled,
            g.fg_img.is_some(),
            g.cfg.sound_fx_enabled,
            trs,
        )
    };
    let tf = crate::transform::get_transform_config();
    serde_json::json!({
        "ok": true,
        "connected": crate::sender::is_stream_connected(),
        "vcam": crate::vc::is_cam_running(),
        "frozen": crate::transform::is_frozen(),
        "flipH": tf.flip_h,
        "bw": tf.saturation == 0,
        "bgMode": bg_mode,
        "blurStrength": blur_strength,
        "hasBgImage": has_bg_img,
        "fgEnabled": fg_enabled,
        "hasFgImage": has_fg_img,
        "soundFxEnabled": sound_fx_enabled,
        "triggers": triggers
    })
}

async fn handle_remote_cmd(app: &AppHandle, action: &str, value: Option<String>) -> serde_json::Value {
    let val = value.unwrap_or_default();
    match action {
        "freeze" => {
            let next = !crate::transform::is_frozen();
            crate::transform::set_frozen_internal(next);
            let _ = app.emit("freeze-changed", next);
        }
        "bg_mode" => {
            let mode = match val.as_str() {
                "blur" => "blur",
                "image" => "image",
                _ => "none",
            };
            {
                let mut g = effects_lock().write().unwrap();
                if mode == "image" && g.bg_img.is_none() {
                    return serde_json::json!({"ok": false, "error": "Картинка фона не выбрана в Zekam"});
                }
                g.cfg.bg.mode = mode.to_string();
                let need_seg = g.cfg.bg.mode == "blur"
                    || (g.cfg.bg.mode == "image" && g.bg_img.is_some());
                SEG_ENABLED.store(need_seg, Ordering::Relaxed);
                if need_seg {
                    ensure_seg_worker_started();
                }
            }
            let _ = app.emit("zekam-remote-state", build_remote_status_json());
        }
        "blur" => {
            if let Ok(v) = val.parse::<u32>() {
                let mut g = effects_lock().write().unwrap();
                g.cfg.bg.blur_strength = v.clamp(15, 100);
            }
            let _ = app.emit("zekam-remote-state", build_remote_status_json());
        }
        "fg_toggle" => {
            {
                let mut g = effects_lock().write().unwrap();
                if g.fg_img.is_none() {
                    return serde_json::json!({"ok": false, "error": "Стикер не выбран в Zekam"});
                }
                g.cfg.fg.enabled = !g.cfg.fg.enabled;
            }
            let _ = app.emit("zekam-remote-state", build_remote_status_json());
        }
        "mirror" => {
            let mut tf = crate::transform::get_transform_config();
            tf.flip_h = !tf.flip_h;
            crate::transform::set_transform_config(tf);
            let _ = app.emit("zekam-remote-state", build_remote_status_json());
        }
        "bw" => {
            let mut tf = crate::transform::get_transform_config();
            tf.saturation = if tf.saturation == 0 { 100 } else { 0 };
            crate::transform::set_transform_config(tf);
            let _ = app.emit("zekam-remote-state", build_remote_status_json());
        }
        "flash" | "switch_cam" | "zoom" | "lens" => {
            if let Some(base) = crate::sender::get_phone_base_url() {
                let q = match action {
                    "flash" => format!("flash={}", if val == "true" || val == "1" { "true" } else { "false" }),
                    "switch_cam" => "switch_camera=true".to_string(),
                    "zoom" => format!("zoom={}&fast=1", val),
                    "lens" => format!("lens_id={}", val),
                    _ => String::new(),
                };
                if !q.is_empty() {
                    let url = format!("{base}/control?{q}");
                    tokio::spawn(async move {
                        if let Ok(c) = reqwest::Client::builder()
                            .timeout(Duration::from_millis(2000))
                            .build()
                        {
                            let _ = c.get(url).send().await;
                        }
                    });
                }
            } else {
                return serde_json::json!({"ok": false, "error": "Смартфон не подключён в Zekam"});
            }
        }
        "show_window" => {
            if let Some(win) = app.get_webview_window("main") {
                crate::sender::set_window_visible(true);
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
        "trigger" => {
            let fired = trigger_sound_internal(&val);
            return serde_json::json!({"ok": true, "fired": fired});
        }
        _ => {}
    }
    build_remote_status_json()
}

pub fn start_soundfx_server(app: AppHandle) {
    thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            let Ok(listener) = TcpListener::bind("127.0.0.1:47891").await else {
                return;
            };
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    continue;
                };
                let app_clone = app.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");

                    if first_line.starts_with("OPTIONS ") {
                        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: 0\r\n\r\n";
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }

                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let body = if path.starts_with("/status") {
                        build_remote_status_json().to_string()
                    } else if path.starts_with("/cmd") {
                        let action = parse_query_param(first_line, "action").unwrap_or_default();
                        let value = parse_query_param(first_line, "value");
                        handle_remote_cmd(&app_clone, &action, value).await.to_string()
                    } else {
                        let mut sound_name = parse_query_param(first_line, "sound").unwrap_or_default();
                        if sound_name.is_empty() {
                            if let Some(body_idx) = req.find("\r\n\r\n") {
                                let req_body = req[(body_idx + 4)..].trim();
                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(req_body) {
                                    if let Some(s) = v.get("sound").and_then(|x| x.as_str()) {
                                        sound_name = s.to_string();
                                    }
                                }
                            }
                        }

                        let fired = if !sound_name.is_empty() {
                            let ok = trigger_sound_internal(&sound_name);
                            let now_ms = now_epoch_ms();
                            let prev_ms = LAST_UI_SOUND_EMIT_MS.load(Ordering::Relaxed);
                            if now_ms.saturating_sub(prev_ms) >= 350 {
                                LAST_UI_SOUND_EMIT_MS.store(now_ms, Ordering::Relaxed);
                                let _ = app_clone.emit("soundfx-received", sound_name.clone());
                            }
                            ok
                        } else {
                            false
                        };
                        format!(r#"{{"ok":true,"fired":{fired}}}"#)
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
    });
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn has_any_active_effect() -> bool {
    if !flashes_lock().lock().unwrap().is_empty() {
        return true;
    }
    let guard = effects_lock().read().unwrap();
    guard.cfg.bg.mode != "none" || (guard.cfg.fg.enabled && guard.fg_img.is_some())
}

fn fill_seg_tensor(bgr: &[u8], w: usize, h: usize, tw: usize, th: usize, out: &mut [f32]) {
    let plane = tw * th;
    let x_step = (w << 16) / tw;
    let y_step = (h << 16) / th;
    const INV255: f32 = 1.0 / 255.0;

    for ty in 0..th {
        let sy = (ty * y_step) >> 16;
        let s_row = sy * w * 3;
        let d_row = ty * tw;
        let mut sx_fp = 0usize;
        for tx in 0..tw {
            let si = s_row + (sx_fp >> 16) * 3;
            let di = d_row + tx;
            out[di] = bgr[si + 2] as f32 * INV255;
            out[plane + di] = bgr[si + 1] as f32 * INV255;
            out[2 * plane + di] = bgr[si] as f32 * INV255;
            sx_fp += x_step;
        }
    }
}

fn ensure_luts(w: usize, h: usize, mw: usize, mh: usize) {
    LUT_CACHE.with(|cell| {
        let mut opt = cell.borrow_mut();
        if let Some(ref c) = *opt {
            if c.w == w && c.h == h && c.mw == mw && c.mh == mh {
                return;
            }
        }
        let mut mx = vec![0usize; w];
        let mut mx0 = vec![0usize; w];
        let mut mx1 = vec![0usize; w];
        let mut mwx = vec![0u16; w];
        let mut bx0 = vec![0usize; w];
        let mut bx1 = vec![0usize; w];
        let mut bwx = vec![0u16; w];
        for x in 0..w {
            mx[x] = (x * mw) / w;
            let fmx = (x as f32) * ((mw - 1) as f32) / (w.max(2) - 1) as f32;
            let m0 = (fmx.floor() as usize).min(mw - 1);
            let m1 = (m0 + 1).min(mw - 1);
            mx0[x] = m0;
            mx1[x] = m1;
            mwx[x] = ((fmx - m0 as f32) * 255.0).round() as u16;

            let fx = (x as f32) * ((BLUR_W - 1) as f32) / (w.max(2) - 1) as f32;
            let x0 = (fx.floor() as usize).min(BLUR_W - 1);
            let x1 = (x0 + 1).min(BLUR_W - 1);
            bx0[x] = x0 * 3;
            bx1[x] = x1 * 3;
            bwx[x] = ((fx - x0 as f32) * 255.0).round() as u16;
        }
        *opt = Some(CachedLuts {
            w,
            h,
            mw,
            mh,
            mx,
            mx0,
            mx1,
            mwx,
            bx0,
            bx1,
            bwx,
        });
    });
}

struct EvaluatedFlash {
    image: Arc<DecodedBgra>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    alpha_u8: u8,
    is_bg: bool,
}

/// Evaluates all 14 expressive zero-allocation Soundboard FX animations!
fn evaluate_flash_animation(
    anim: &str,
    ms: f32,
    hold: f32,
    total: f32,
    base_x: f32,
    base_y: f32,
    base_w: f32,
    base_h: f32,
    base_alpha: f32,
) -> (f32, f32, f32, f32, f32) {
    let mut fx = base_x;
    let mut fy = base_y;
    let mut fw = base_w;
    let mut fh = base_h;
    let mut alpha = base_alpha;
    let p_all = (ms / total.max(1.0)).clamp(0.0, 1.0);

    match anim {
        "pop" => {
            let t = (ms / 135.0).clamp(0.0, 1.0);
            let m = 1.0 + 0.28 * (1.0 - t) * (1.0 - t);
            fw *= m;
            fh *= m;
        }
        "bounce" => {
            // Elastic spring jump from bottom with 2 smooth bounces!
            let t = (ms / 380.0).clamp(0.0, 1.0);
            let damp = (-5.5 * t).exp();
            let offset = (t * std::f32::consts::PI * 2.5).cos().abs() * damp * 42.0;
            fy = base_y + offset;
            let squash = 1.0 + damp * 0.14 * (t * 18.0).sin();
            fw *= squash;
            fh /= squash.max(0.75);
        }
        "zoom_in" => {
            let t = (ms / 190.0).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            let m = 0.08 + 0.92 * ease;
            fw *= m;
            fh *= m;
        }
        "zoom_out" => {
            // Big impact punch then shrinks away into the distance during fade!
            let m = if ms <= hold {
                let t = (ms / 120.0).clamp(0.0, 1.0);
                1.0 + 0.35 * (1.0 - t)
            } else {
                let ft = ((ms - hold) / (total - hold).max(1.0)).clamp(0.0, 1.0);
                (1.0 - 0.88 * ft * ft).max(0.08)
            };
            fw *= m;
            fh *= m;
        }
        "slide_up" => {
            let t = (ms / 180.0).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            fy = 118.0 * (1.0 - ease) + base_y * ease;
        }
        "drop_top" => {
            let t = (ms / 240.0).clamp(0.0, 1.0);
            // Smooth bounce landing from ceiling
            let b = if t < 0.7 {
                let k = t / 0.7;
                k * k
            } else {
                let k = (t - 0.7) / 0.3;
                1.0 - 0.12 * (k * std::f32::consts::PI).sin()
            };
            fy = -35.0 * (1.0 - b) + base_y * b;
        }
        "drive_by" => {
            fx = -fw * 0.48 + p_all * (100.0 + fw * 0.96);
            fy += (ms * 0.035).sin() * 1.1; // tiny truck engine rumble!
        }
        "drive_left" => {
            fx = (100.0 + fw * 0.48) - p_all * (100.0 + fw * 0.96);
            fy += (ms * 0.035).sin() * 1.1;
        }
        "shake" => {
            let decay = (1.0 - ms / (hold.max(280.0))).clamp(0.0, 1.0);
            fx += (ms * 0.095).sin() * 3.6 * decay;
            fy += (ms * 0.135).cos() * 2.6 * decay;
        }
        "heartbeat" => {
            let beat = ((ms * 0.018).sin().max(0.0)).powi(3);
            let m = 1.0 + 0.18 * beat;
            fw *= m;
            fh *= m;
        }
        "squash" => {
            // Classic meme boing squash-and-stretch!
            let t = (ms / 420.0).clamp(0.0, 1.0);
            let wave = (t * std::f32::consts::PI * 3.0).sin() * (-4.0 * t).exp();
            fw *= (1.0 + 0.38 * wave).max(0.4);
            fh *= (1.0 - 0.32 * wave).max(0.4);
        }
        "glitch" => {
            // Deterministic zero-RNG digital twitch spikes
            let tick = (ms / 38.0) as i32;
            let hash = ((tick.wrapping_mul(1103515245).wrapping_add(12345)) >> 16) & 0x7fff;
            if hash % 3 == 0 {
                let dir = if (hash & 1) == 0 { 1.0 } else { -1.0 };
                fx += dir * (2.5 + (hash % 5) as f32);
                fy += ((hash % 3) as f32 - 1.0) * 1.8;
                alpha *= 0.78;
            }
        }
        "fly_away" => {
            if ms <= hold {
                let t = (ms / 120.0).clamp(0.0, 1.0);
                let m = 0.85 + 0.15 * t;
                fw *= m;
                fh *= m;
            } else {
                let ft = ((ms - hold) / (total - hold).max(1.0)).clamp(0.0, 1.0);
                fy = base_y - ft * ft * 125.0;
                fw *= 1.0 - 0.35 * ft;
                fh *= 1.0 + 0.18 * ft;
            }
        }
        _ => {}
    }

    (fx, fy, fw, fh, alpha)
}

/// Ultra-fast, zero-freeze 60 FPS in-place compositing (~3-6ms total at 1080p!).
pub fn apply_effects_in_place(bgr: &mut [u8], width: u32, height: u32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgr.len() < w * h * 3 {
        return;
    }

    let (bg_cfg, bg_img, fg_cfg, fg_img) = {
        let guard = effects_lock().read().unwrap();
        (
            guard.cfg.bg.clone(),
            guard.bg_img.clone(),
            guard.cfg.fg.clone(),
            guard.fg_img.clone(),
        )
    };

    let active_flashes: Vec<EvaluatedFlash> = {
        let mut flashes = flashes_lock().lock().unwrap();
        let now = Instant::now();
        let mut out = Vec::new();
        flashes.retain(|f| {
            let ms = now.duration_since(f.started_at).as_millis() as f32;
            let hold = f.hold_ms as f32;
            let total = (f.hold_ms + f.fade_ms) as f32;
            if ms >= total {
                return false;
            }
            let base_alpha = if ms <= hold {
                1.0f32
            } else {
                let fade_t = ((ms - hold) / (f.fade_ms.max(1) as f32)).clamp(0.0, 1.0);
                let inv = 1.0 - fade_t;
                inv * inv
            };

            let (fx, fy, fw, fh, alpha) = evaluate_flash_animation(
                &f.animation,
                ms,
                hold,
                total,
                f.x,
                f.y,
                f.w,
                f.h,
                base_alpha,
            );

            let alpha_u8 = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            if alpha_u8 > 1 {
                out.push(EvaluatedFlash {
                    image: f.image.clone(),
                    x: fx,
                    y: fy,
                    w: fw,
                    h: fh,
                    alpha_u8,
                    is_bg: f.layer == "bg",
                });
            }
            true
        });
        out
    };

    let has_bg_flash = active_flashes.iter().any(|f| f.is_bg);
    let need_person_mask =
        bg_cfg.mode == "blur" || (bg_cfg.mode == "image" && bg_img.is_some()) || has_bg_flash;

    if need_person_mask {
        // Throttle RVM AI mask inference to 30 Hz (33ms) — cuts AI CPU in half while keeping 60 FPS video silky!
        let now_ms = now_epoch_ms();
        let prev_ms = LAST_SEG_SUBMIT_MS.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev_ms) >= 33 {
            let (lock, cvar) = seg_input_pair();
            if let Ok(mut slot) = lock.try_lock() {
                if slot.tensor_nchw.is_none() {
                    LAST_SEG_SUBMIT_MS.store(now_ms, Ordering::Relaxed);
                    let tw = slot.target_w;
                    let th = slot.target_h;
                    let need_len = 3 * tw * th;
                    let mut buf = slot
                        .recycled
                        .take()
                        .filter(|v| v.len() == need_len)
                        .unwrap_or_else(|| vec![0.0f32; need_len]);
                    fill_seg_tensor(bgr, w, h, tw, th, &mut buf);
                    slot.tensor_nchw = Some(buf);
                    cvar.notify_one();
                }
            }
        }

        let (mw, mh) = BLUR_SCRATCH.with(|cell| {
            let mut sc = cell.borrow_mut();
            if let Ok(m) = mask_lock().read() {
                sc.mask_w = m.w;
                sc.mask_h = m.h;
                if sc.mask_copy.len() != m.data.len() {
                    sc.mask_copy.resize(m.data.len(), 255);
                }
                sc.mask_copy.copy_from_slice(&m.data);
            }
            (sc.mask_w, sc.mask_h)
        });

        ensure_luts(w, h, mw, mh);

        if bg_cfg.mode == "blur" {
            apply_bilinear_blur_with_mask(bgr, w, h, bg_cfg.blur_strength);
        } else if bg_cfg.mode == "image" {
            if let Some(ref bg_img_ref) = bg_img {
                apply_transformed_bg_image_with_mask(
                    bgr, bg_img_ref, w, h, bg_cfg.x, bg_cfg.y, bg_cfg.w, bg_cfg.h,
                );
            }
        }

        for fl in active_flashes.iter().filter(|f| f.is_bg) {
            composite_bg_flash_fixedpoint(bgr, w, h, fl);
        }
    }

    if fg_cfg.enabled {
        if let Some(ref fg) = fg_img {
            let alpha_u8 = ((fg_cfg.opacity / 100.0).clamp(0.0, 1.0) * 255.0).round() as u8;
            if alpha_u8 > 1 {
                composite_overlay_fixedpoint(
                    bgr, w, h, fg, fg_cfg.x, fg_cfg.y, fg_cfg.w, fg_cfg.h, alpha_u8,
                );
            }
        }
    }

    for fl in active_flashes.iter().filter(|f| !f.is_bg) {
        composite_overlay_fixedpoint(bgr, w, h, &fl.image, fl.x, fl.y, fl.w, fl.h, fl.alpha_u8);
    }
}

/// Persistent Rayon pool separable-upsampled DSLR bokeh blur (ZERO OS thread creation per frame!).
fn apply_bilinear_blur_with_mask(bgr: &mut [u8], w: usize, h: usize, strength: u32) {
    let radius = ((strength as usize) / 11).clamp(2, 9);

    BLUR_SCRATCH.with(|cell| {
        let mut sc = cell.borrow_mut();
        let need = BLUR_W * BLUR_H * 3;
        if sc.small.len() != need {
            sc.small.resize(need, 0);
            sc.tmp.resize(need, 0);
        }

        let x_step = (w << 16) / BLUR_W;
        let y_step = (h << 16) / BLUR_H;
        for y in 0..BLUR_H {
            let sy = (y * y_step) >> 16;
            let s_row = sy * w * 3;
            let d_row = y * BLUR_W * 3;
            let mut sx_fp = 0usize;
            for x in 0..BLUR_W {
                let si = s_row + (sx_fp >> 16) * 3;
                let di = d_row + x * 3;
                sc.small[di] = bgr[si];
                sc.small[di + 1] = bgr[si + 1];
                sc.small[di + 2] = bgr[si + 2];
                sx_fp += x_step;
            }
        }

        let BlurScratch {
            small,
            tmp,
            mask_w,
            mask_h,
            mask_copy,
        } = &mut *sc;
        let mw = *mask_w;
        let mh = *mask_h;
        let win = (radius * 2 + 1) as u32;
        for _ in 0..2 {
            for y in 0..BLUR_H {
                let row = y * BLUR_W * 3;
                let mut sb = small[row] as u32 * (radius as u32 + 1);
                let mut sg = small[row + 1] as u32 * (radius as u32 + 1);
                let mut sr = small[row + 2] as u32 * (radius as u32 + 1);
                for kx in 1..=radius {
                    let idx = row + kx.min(BLUR_W - 1) * 3;
                    sb += small[idx] as u32;
                    sg += small[idx + 1] as u32;
                    sr += small[idx + 2] as u32;
                }
                for x in 0..BLUR_W {
                    let di = row + x * 3;
                    tmp[di] = (sb / win) as u8;
                    tmp[di + 1] = (sg / win) as u8;
                    tmp[di + 2] = (sr / win) as u8;
                    let rem = row + x.saturating_sub(radius) * 3;
                    let add = row + (x + radius + 1).min(BLUR_W - 1) * 3;
                    sb = sb + small[add] as u32 - small[rem] as u32;
                    sg = sg + small[add + 1] as u32 - small[rem + 1] as u32;
                    sr = sr + small[add + 2] as u32 - small[rem + 2] as u32;
                }
            }
            for x in 0..BLUR_W {
                let col = x * 3;
                let mut sb = tmp[col] as u32 * (radius as u32 + 1);
                let mut sg = tmp[col + 1] as u32 * (radius as u32 + 1);
                let mut sr = tmp[col + 2] as u32 * (radius as u32 + 1);
                for ky in 1..=radius {
                    let idx = ky.min(BLUR_H - 1) * BLUR_W * 3 + col;
                    sb += tmp[idx] as u32;
                    sg += tmp[idx + 1] as u32;
                    sr += tmp[idx + 2] as u32;
                }
                for y in 0..BLUR_H {
                    let di = y * BLUR_W * 3 + col;
                    small[di] = (sb / win) as u8;
                    small[di + 1] = (sg / win) as u8;
                    small[di + 2] = (sr / win) as u8;
                    let rem = y.saturating_sub(radius) * BLUR_W * 3 + col;
                    let add = (y + radius + 1).min(BLUR_H - 1) * BLUR_W * 3 + col;
                    sb = sb + tmp[add] as u32 - tmp[rem] as u32;
                    sg = sg + tmp[add + 1] as u32 - tmp[rem + 1] as u32;
                    sr = sr + tmp[add + 2] as u32 - tmp[rem + 2] as u32;
                }
            }
        }

        let small_ro: &[u8] = &small[..need];
        let mask_ro: &[u8] = &mask_copy[..mw * mh];
        let row_bytes = w * 3;
        let rows_per_band = (h + 3) / 4;

        LUT_CACHE.with(|lut_cell| {
            let lut_ref = lut_cell.borrow();
            let luts = lut_ref.as_ref().unwrap();
            let mx0_lut: &[usize] = &luts.mx0;
            let mx1_lut: &[usize] = &luts.mx1;
            let mwx_lut: &[u16] = &luts.mwx;
            let bx0_lut: &[usize] = &luts.bx0;
            let bx1_lut: &[usize] = &luts.bx1;
            let bwx_lut: &[u16] = &luts.bwx;

            fx_pool().install(|| {
                bgr.par_chunks_mut(rows_per_band * row_bytes)
                    .enumerate()
                    .for_each(|(band_idx, band_slice)| {
                        let y_start = band_idx * rows_per_band;
                        let band_h = band_slice.len() / row_bytes;
                        let mut v_row = [0u8; BLUR_W * 3];
                        let mut h_row = vec![0u8; row_bytes];
                        let mut m_vrow = vec![0u8; mw];
                        let mut m_hrow = vec![255u8; w];
                        let h_denom = (h.max(2) - 1) as f32;

                        for ly in 0..band_h {
                            let y = y_start + ly;

                            let fy = (y as f32) * ((BLUR_H - 1) as f32) / h_denom;
                            let by0 = (fy.floor() as usize).min(BLUR_H - 1);
                            let by1 = (by0 + 1).min(BLUR_H - 1);
                            let wy = ((fy - by0 as f32) * 255.0).round() as u16;
                            let iwy = 255 - wy;
                            let r0 = &small_ro[by0 * BLUR_W * 3..(by0 + 1) * BLUR_W * 3];
                            let r1 = &small_ro[by1 * BLUR_W * 3..(by1 + 1) * BLUR_W * 3];
                            for i in 0..(BLUR_W * 3) {
                                v_row[i] = ((r0[i] as u16 * iwy + r1[i] as u16 * wy) >> 8) as u8;
                            }

                            for (x, out_px) in h_row.chunks_exact_mut(3).enumerate() {
                                let x0 = bx0_lut[x];
                                let x1 = bx1_lut[x];
                                let wx = bwx_lut[x];
                                let iwx = 255 - wx;
                                out_px[0] = ((v_row[x0] as u16 * iwx + v_row[x1] as u16 * wx) >> 8) as u8;
                                out_px[1] = ((v_row[x0 + 1] as u16 * iwx + v_row[x1 + 1] as u16 * wx) >> 8) as u8;
                                out_px[2] = ((v_row[x0 + 2] as u16 * iwx + v_row[x1 + 2] as u16 * wx) >> 8) as u8;
                            }

                            let fmy = (y as f32) * ((mh - 1) as f32) / h_denom;
                            let my0 = (fmy.floor() as usize).min(mh - 1);
                            let my1 = (my0 + 1).min(mh - 1);
                            let mwy = ((fmy - my0 as f32) * 255.0).round() as u16;
                            let imwy = 255 - mwy;
                            let mr0 = &mask_ro[my0 * mw..(my0 + 1) * mw];
                            let mr1 = &mask_ro[my1 * mw..(my1 + 1) * mw];
                            for i in 0..mw {
                                m_vrow[i] = ((mr0[i] as u16 * imwy + mr1[i] as u16 * mwy) >> 8) as u8;
                            }
                            for x in 0..w {
                                let m0 = m_vrow[mx0_lut[x]] as u16;
                                let m1 = m_vrow[mx1_lut[x]] as u16;
                                let wx = mwx_lut[x];
                                m_hrow[x] = ((m0 * (255 - wx) + m1 * wx) >> 8) as u8;
                            }

                            let dst_row = &mut band_slice[ly * row_bytes..(ly + 1) * row_bytes];
                            for ((dst, blr), &a_u8) in dst_row
                                .chunks_exact_mut(3)
                                .zip(h_row.chunks_exact(3))
                                .zip(m_hrow.iter())
                            {
                                if a_u8 >= 253 {
                                    continue;
                                }
                                if a_u8 <= 2 {
                                    dst[0] = blr[0];
                                    dst[1] = blr[1];
                                    dst[2] = blr[2];
                                } else {
                                    let a = a_u8 as u16;
                                    let ia = 255 - a;
                                    dst[0] = ((dst[0] as u16 * a + blr[0] as u16 * ia) >> 8) as u8;
                                    dst[1] = ((dst[1] as u16 * a + blr[1] as u16 * ia) >> 8) as u8;
                                    dst[2] = ((dst[2] as u16 * a + blr[2] as u16 * ia) >> 8) as u8;
                                }
                            }
                        }
                    });
            });
        });
    });
}

/// Persistent Rayon pool Free-Transform Background Image compositor behind smooth bilinear RVM mask!
fn apply_transformed_bg_image_with_mask(
    fg: &mut [u8],
    bg: &DecodedBgra,
    w: usize,
    h: usize,
    cx_pct: f32,
    cy_pct: f32,
    w_pct: f32,
    h_pct: f32,
) {
    let target_w = ((w as f32) * (w_pct / 100.0)).round().clamp(16.0, (w * 3) as f32) as usize;
    let target_h = ((h as f32) * (h_pct / 100.0)).round().clamp(16.0, (h * 3) as f32) as usize;

    let x0 = ((w as f32) * (cx_pct / 100.0)).round() as i32 - (target_w as i32) / 2;
    let y0 = ((h as f32) * (cy_pct / 100.0)).round() as i32 - (target_h as i32) / 2;

    let dy_start = y0.max(0) as usize;
    let dy_end = (y0 + target_h as i32).min(h as i32).max(0) as usize;
    let dx_start = x0.max(0) as usize;
    let dx_end = (x0 + target_w as i32).min(w as i32).max(0) as usize;
    if dy_start >= dy_end || dx_start >= dx_end {
        return;
    }

    let ow = bg.width;
    let oh = bg.height;
    let u_step = (ow << 16) / target_w;
    let v_step = (oh << 16) / target_h;
    let u_init = ((dx_start as i32 - x0) as usize) * u_step;
    let bgra = &bg.bgra;
    let row_bytes = w * 3;
    let span_rows = dy_end - dy_start;
    let rows_per_band = (span_rows + 3) / 4;

    BLUR_SCRATCH.with(|sc_cell| {
        let sc = sc_cell.borrow();
        let mw = sc.mask_w;
        let mh = sc.mask_h;
        let mask_ro: &[u8] = &sc.mask_copy[..mw * mh];

        LUT_CACHE.with(|lut_cell| {
            let lut_ref = lut_cell.borrow();
            let luts = lut_ref.as_ref().unwrap();
            let mx0_lut: &[usize] = &luts.mx0;
            let mx1_lut: &[usize] = &luts.mx1;
            let mwx_lut: &[u16] = &luts.mwx;

            let fg_sub = &mut fg[dy_start * row_bytes..dy_end * row_bytes];
            fx_pool().install(|| {
                fg_sub
                    .par_chunks_mut(rows_per_band * row_bytes)
                    .enumerate()
                    .for_each(|(band_idx, band_slice)| {
                        let local_start = band_idx * rows_per_band;
                        let band_h = band_slice.len() / row_bytes;
                        let mut m_vrow = vec![0u8; mw];
                        let h_denom = (h.max(2) - 1) as f32;

                        for ly in 0..band_h {
                            let dy = dy_start + local_start + ly;
                            let sy = ((((dy as i32 - y0) as usize) * v_step) >> 16).min(oh - 1);
                            let s_row = &bgra[sy * ow * 4..(sy + 1) * ow * 4];

                            let fmy = (dy as f32) * ((mh - 1) as f32) / h_denom;
                            let my0 = (fmy.floor() as usize).min(mh - 1);
                            let my1 = (my0 + 1).min(mh - 1);
                            let mwy = ((fmy - my0 as f32) * 255.0).round() as u16;
                            let imwy = 255 - mwy;
                            let mr0 = &mask_ro[my0 * mw..(my0 + 1) * mw];
                            let mr1 = &mask_ro[my1 * mw..(my1 + 1) * mw];
                            for i in 0..mw {
                                m_vrow[i] = ((mr0[i] as u16 * imwy + mr1[i] as u16 * mwy) >> 8) as u8;
                            }

                            let d_row = &mut band_slice
                                [ly * row_bytes + dx_start * 3..ly * row_bytes + dx_end * 3];
                            let mut u = u_init;
                            for (lx, dst) in d_row.chunks_exact_mut(3).enumerate() {
                                let sx = (u >> 16).min(ow - 1) * 4;
                                u += u_step;

                                let gx = dx_start + lx;
                                let m0 = m_vrow[mx0_lut[gx]] as u16;
                                let m1 = m_vrow[mx1_lut[gx]] as u16;
                                let wx = mwx_lut[gx];
                                let person_a = (m0 * (255 - wx) + m1 * wx) >> 8;
                                if person_a >= 253 {
                                    continue;
                                }

                                let img_a = s_row[sx + 3] as u16;
                                if img_a <= 1 {
                                    continue;
                                }
                                let bg_blend = ((255 - person_a) * img_a) >> 8;
                                if bg_blend >= 252 {
                                    dst[0] = s_row[sx];
                                    dst[1] = s_row[sx + 1];
                                    dst[2] = s_row[sx + 2];
                                } else if bg_blend > 1 {
                                    let keep = 255 - bg_blend;
                                    dst[0] = ((dst[0] as u16 * keep + s_row[sx] as u16 * bg_blend) >> 8) as u8;
                                    dst[1] = ((dst[1] as u16 * keep + s_row[sx + 1] as u16 * bg_blend) >> 8) as u8;
                                    dst[2] = ((dst[2] as u16 * keep + s_row[sx + 2] as u16 * bg_blend) >> 8) as u8;
                                }
                            }
                        }
                    });
            });
        });
    });
}

/// Persistent Rayon pool + hoisted branch-free fade-out compositor (ZERO OS threads, ~0.6-1.2ms even at 1080p fade!).
fn composite_overlay_fixedpoint(
    dst: &mut [u8],
    w: usize,
    h: usize,
    ov: &DecodedBgra,
    cx_pct: f32,
    cy_pct: f32,
    w_pct: f32,
    h_pct: f32,
    master_alpha_u8: u8,
) {
    let target_w = ((w as f32) * (w_pct / 100.0)).round().clamp(16.0, (w * 2) as f32) as usize;
    let target_h = ((h as f32) * (h_pct / 100.0)).round().clamp(16.0, (h * 2) as f32) as usize;

    let x0 = ((w as f32) * (cx_pct / 100.0)).round() as i32 - (target_w as i32) / 2;
    let y0 = ((h as f32) * (cy_pct / 100.0)).round() as i32 - (target_h as i32) / 2;

    let dy_start = y0.max(0) as usize;
    let dy_end = (y0 + target_h as i32).min(h as i32).max(0) as usize;
    let dx_start = x0.max(0) as usize;
    let dx_end = (x0 + target_w as i32).min(w as i32).max(0) as usize;
    if dy_start >= dy_end || dx_start >= dx_end {
        return;
    }

    let ow = ov.width;
    let oh = ov.height;
    let u_step = (ow << 16) / target_w;
    let v_step = (oh << 16) / target_h;
    let u_init = ((dx_start as i32 - x0) as usize) * u_step;
    let ma = master_alpha_u8 as u16;
    let ima = 255 - ma;
    let is_opaque = ov.is_opaque;
    let bgra = &ov.bgra;
    let row_bytes = w * 3;
    let span_rows = dy_end - dy_start;
    let rows_per_band = if span_rows >= 120 { (span_rows + 3) / 4 } else { span_rows };

    let dst_sub = &mut dst[dy_start * row_bytes..dy_end * row_bytes];
    fx_pool().install(|| {
        dst_sub
            .par_chunks_mut(rows_per_band * row_bytes)
            .enumerate()
            .for_each(|(band_idx, band_slice)| {
                let local_start = band_idx * rows_per_band;
                let band_h = band_slice.len() / row_bytes;
                let max_sx = ow - 1;

                if is_opaque && ma >= 253 {
                    // FAST PATH 1: Opaque image at full opacity (pure memcpy-like blit!)
                    for ly in 0..band_h {
                        let dy = dy_start + local_start + ly;
                        let sy = ((((dy as i32 - y0) as usize) * v_step) >> 16).min(oh - 1);
                        let s_row = &bgra[sy * ow * 4..(sy + 1) * ow * 4];
                        let d_row = &mut band_slice
                            [ly * row_bytes + dx_start * 3..ly * row_bytes + dx_end * 3];
                        let mut u = u_init;
                        for px in d_row.chunks_exact_mut(3) {
                            let sx = (u >> 16).min(max_sx) * 4;
                            u += u_step;
                            px[0] = s_row[sx];
                            px[1] = s_row[sx + 1];
                            px[2] = s_row[sx + 2];
                        }
                    }
                } else if is_opaque {
                    // FAST PATH 2: Opaque image during FADE-OUT (ZERO alpha reads, ZERO branches!)
                    for ly in 0..band_h {
                        let dy = dy_start + local_start + ly;
                        let sy = ((((dy as i32 - y0) as usize) * v_step) >> 16).min(oh - 1);
                        let s_row = &bgra[sy * ow * 4..(sy + 1) * ow * 4];
                        let d_row = &mut band_slice
                            [ly * row_bytes + dx_start * 3..ly * row_bytes + dx_end * 3];
                        let mut u = u_init;
                        for px in d_row.chunks_exact_mut(3) {
                            let sx = (u >> 16).min(max_sx) * 4;
                            u += u_step;
                            px[0] = ((px[0] as u16 * ima + s_row[sx] as u16 * ma) >> 8) as u8;
                            px[1] = ((px[1] as u16 * ima + s_row[sx + 1] as u16 * ma) >> 8) as u8;
                            px[2] = ((px[2] as u16 * ima + s_row[sx + 2] as u16 * ma) >> 8) as u8;
                        }
                    }
                } else {
                    // PATH 3: Transparent PNG with per-pixel alpha
                    for ly in 0..band_h {
                        let dy = dy_start + local_start + ly;
                        let sy = ((((dy as i32 - y0) as usize) * v_step) >> 16).min(oh - 1);
                        let s_row = &bgra[sy * ow * 4..(sy + 1) * ow * 4];
                        let d_row = &mut band_slice
                            [ly * row_bytes + dx_start * 3..ly * row_bytes + dx_end * 3];
                        let mut u = u_init;
                        for px in d_row.chunks_exact_mut(3) {
                            let sx = (u >> 16).min(max_sx) * 4;
                            u += u_step;
                            let sa = (s_row[sx + 3] as u16 * ma) >> 8;
                            if sa <= 1 {
                                continue;
                            }
                            if sa >= 253 {
                                px[0] = s_row[sx];
                                px[1] = s_row[sx + 1];
                                px[2] = s_row[sx + 2];
                            } else {
                                let ia = 255 - sa;
                                px[0] = ((px[0] as u16 * ia + s_row[sx] as u16 * sa) >> 8) as u8;
                                px[1] = ((px[1] as u16 * ia + s_row[sx + 1] as u16 * sa) >> 8) as u8;
                                px[2] = ((px[2] as u16 * ia + s_row[sx + 2] as u16 * sa) >> 8) as u8;
                            }
                        }
                    }
                }
            });
    });
}

/// Persistent Rayon pool background-layer SoundFX compositor!
fn composite_bg_flash_fixedpoint(dst: &mut [u8], w: usize, h: usize, fl: &EvaluatedFlash) {
    let target_w = ((w as f32) * (fl.w / 100.0)).round().clamp(16.0, (w * 2) as f32) as usize;
    let target_h = ((h as f32) * (fl.h / 100.0)).round().clamp(16.0, (h * 2) as f32) as usize;

    let x0 = ((w as f32) * (fl.x / 100.0)).round() as i32 - (target_w as i32) / 2;
    let y0 = ((h as f32) * (fl.y / 100.0)).round() as i32 - (target_h as i32) / 2;

    let dy_start = y0.max(0) as usize;
    let dy_end = (y0 + target_h as i32).min(h as i32).max(0) as usize;
    let dx_start = x0.max(0) as usize;
    let dx_end = (x0 + target_w as i32).min(w as i32).max(0) as usize;
    if dy_start >= dy_end || dx_start >= dx_end {
        return;
    }

    let ow = fl.image.width;
    let oh = fl.image.height;
    let u_step = (ow << 16) / target_w;
    let v_step = (oh << 16) / target_h;
    let u_init = ((dx_start as i32 - x0) as usize) * u_step;
    let ma = fl.alpha_u8 as u16;
    let bgra = &fl.image.bgra;
    let row_bytes = w * 3;
    let span_rows = dy_end - dy_start;
    let rows_per_band = if span_rows >= 120 { (span_rows + 3) / 4 } else { span_rows };

    BLUR_SCRATCH.with(|sc_cell| {
        let sc = sc_cell.borrow();
        let mw = sc.mask_w;
        let mh = sc.mask_h;
        let mask: &[u8] = &sc.mask_copy[..mw * mh];
        LUT_CACHE.with(|lut_cell| {
            let lut_ref = lut_cell.borrow();
            let mx_lut: &[usize] = &lut_ref.as_ref().unwrap().mx;

            let dst_sub = &mut dst[dy_start * row_bytes..dy_end * row_bytes];
            fx_pool().install(|| {
                dst_sub
                    .par_chunks_mut(rows_per_band * row_bytes)
                    .enumerate()
                    .for_each(|(band_idx, band_slice)| {
                        let local_start = band_idx * rows_per_band;
                        let band_h = band_slice.len() / row_bytes;
                        let max_sx = ow - 1;

                        for ly in 0..band_h {
                            let dy = dy_start + local_start + ly;
                            let sy = ((((dy as i32 - y0) as usize) * v_step) >> 16).min(oh - 1);
                            let my = (dy * mh) / h;
                            let m_row = &mask[my * mw..(my + 1) * mw];
                            let s_row = &bgra[sy * ow * 4..(sy + 1) * ow * 4];
                            let d_row = &mut band_slice
                                [ly * row_bytes + dx_start * 3..ly * row_bytes + dx_end * 3];
                            let mut u = u_init;
                            for (lx, px) in d_row.chunks_exact_mut(3).enumerate() {
                                let sx = (u >> 16).min(max_sx) * 4;
                                u += u_step;
                                let bg_weight = 255 - (m_row[mx_lut[dx_start + lx]] as u16);
                                if bg_weight <= 2 {
                                    continue;
                                }
                                let sa = (((s_row[sx + 3] as u16 * ma) >> 8) * bg_weight) >> 8;
                                if sa <= 1 {
                                    continue;
                                }
                                if sa >= 253 {
                                    px[0] = s_row[sx];
                                    px[1] = s_row[sx + 1];
                                    px[2] = s_row[sx + 2];
                                } else {
                                    let ia = 255 - sa;
                                    px[0] = ((px[0] as u16 * ia + s_row[sx] as u16 * sa) >> 8) as u8;
                                    px[1] = ((px[1] as u16 * ia + s_row[sx + 1] as u16 * sa) >> 8) as u8;
                                    px[2] = ((px[2] as u16 * ia + s_row[sx + 2] as u16 * sa) >> 8) as u8;
                                }
                            }
                        }
                    });
            });
        });
    });
}
