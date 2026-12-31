// sender.rs — Ultra-fast 3-stage decoupled video pipeline (Zero-Freeze on 15W ULV laptops!):
// Stage 1: Network/Demux + H.264 Decode (NEVER blocks on swscale/FX -> qDrops = 0, ZERO IDR freezes!)
// Stage 2: 4-slice parallel zero-copy swscale directly into pooled BGR buffer + parallel Studio/Soundboard FX
// Stage 3: Unthrottled softcam Virtual Cam feeder + throttled WebView2 preview encoder
// Supports: Android Phone (H.264 / MJPEG), Local Windows Webcams (Media Foundation), and Native GoPro (UDP MPEG-TS 8554).

use crate::gopro;
use crate::transform::{clear_frozen_cache, get_transform_config, is_frozen, process_bgr_frame};
use crate::vc::{
    is_cam_running, push_frame, recycle_frame_buf, take_pooled_frame_buf, ProcessedFrame,
};
use base64::engine::general_purpose;
use base64::Engine as _;
use ffmpeg_next as ff;
use ffmpeg_sys_next as ffi;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Read;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use zune_jpeg::JpegDecoder;

static ACTIVE_SESSION_ID: AtomicU64 = AtomicU64::new(0);
static STREAM_CONNECTED: AtomicBool = AtomicBool::new(false);
static ACTIVE_PHONE_BASE: OnceLock<RwLock<Option<String>>> = OnceLock::new();
static PC_DEBUG_LOG: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

pub fn push_pc_log(msg: String) {
    let lock = PC_DEBUG_LOG.get_or_init(|| Mutex::new(VecDeque::with_capacity(80)));
    if let Ok(mut q) = lock.lock() {
        if q.len() >= 80 {
            q.pop_front();
        }
        q.push_back(msg);
    }
}

#[tauri::command]
pub fn get_pc_debug_log() -> String {
    let lock = PC_DEBUG_LOG.get_or_init(|| Mutex::new(VecDeque::with_capacity(80)));
    let Ok(q) = lock.lock() else {
        return String::new();
    };
    let mut out = String::from("=== ZEKAM PC DEBUG LOG ===\n");
    for line in q.iter() {
        out.push_str(line);
        out.push('\n');
    }
    out
}

pub fn is_stream_connected() -> bool {
    STREAM_CONNECTED.load(Ordering::Relaxed)
}

pub fn set_stream_connected(v: bool) {
    STREAM_CONNECTED.store(v, Ordering::Relaxed);
}

pub fn get_phone_base_url() -> Option<String> {
    ACTIVE_PHONE_BASE
        .get_or_init(|| RwLock::new(None))
        .read()
        .ok()
        .and_then(|g| g.clone())
}

fn set_phone_base_url(url: Option<String>) {
    if let Ok(mut g) = ACTIVE_PHONE_BASE.get_or_init(|| RwLock::new(None)).write() {
        *g = url;
    }
}

static HW_DECODE_ENABLED: AtomicBool = AtomicBool::new(true);
static PREVIEW_ENABLED: AtomicBool = AtomicBool::new(true);
static WINDOW_VISIBLE: AtomicBool = AtomicBool::new(true);
static WINDOW_FOCUSED: AtomicBool = AtomicBool::new(true);
static PREVIEW_FPS: AtomicU32 = AtomicU32::new(30);
static UI_RGB_POOL: OnceLock<Mutex<Option<Vec<u8>>>> = OnceLock::new();

static mut HW_PIX_FMT: ffi::AVPixelFormat = ffi::AVPixelFormat::AV_PIX_FMT_NONE;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamStats {
    pub fps: f32,
    pub width: u32,
    pub height: u32,
    pub decoder: String,
    pub frozen: bool,
    pub preview_active: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEndedPayload {
    pub reason: String,
    pub unexpected: bool,
}

pub struct UiFrame {
    pub rgb_data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn is_session_active(session_id: u64) -> bool {
    ACTIVE_SESSION_ID.load(Ordering::Relaxed) == session_id
}

pub fn should_render_preview() -> bool {
    PREVIEW_ENABLED.load(Ordering::Relaxed) && WINDOW_VISIBLE.load(Ordering::Relaxed)
}

pub fn current_preview_interval() -> Duration {
    if !WINDOW_FOCUSED.load(Ordering::Relaxed) {
        return Duration::from_millis(500);
    }
    let fps = PREVIEW_FPS.load(Ordering::Relaxed).clamp(10, 30);
    Duration::from_millis((1000 / fps) as u64)
}

pub fn set_window_visible(visible: bool) {
    WINDOW_VISIBLE.store(visible, Ordering::Relaxed);
}

pub fn set_window_focused(focused: bool) {
    WINDOW_FOCUSED.store(focused, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_preview_enabled(enabled: bool) {
    PREVIEW_ENABLED.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub fn get_preview_enabled() -> bool {
    PREVIEW_ENABLED.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn set_preview_fps(fps: u32) {
    PREVIEW_FPS.store(fps.clamp(10, 30), Ordering::Relaxed);
}

#[tauri::command]
pub fn set_hw_decode_enabled(enabled: bool) {
    HW_DECODE_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Smooth 2x2 area-averaged downscale into a crisp <=800x450 recycled RGB buffer
/// (razor-sharp preview with zero nearest-neighbor shimmer and tiny ~35 KB JPEG size!).
pub fn build_small_ui_rgb(bgr: &[u8], width: u32, height: u32) -> UiFrame {
    let sw = width as usize;
    let sh = height as usize;
    let max_w = 800usize;
    let (pw, ph) = if sw > max_w {
        let nw = max_w;
        let nh = ((sh * nw) / sw.max(1)).max(1) & !1;
        (nw, nh.max(2))
    } else {
        (sw, sh)
    };
    let need = pw * ph * 3;
    let mut rgb = UI_RGB_POOL
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .filter(|v| v.capacity() >= need)
        .unwrap_or_else(|| Vec::with_capacity(need));
    rgb.resize(need, 0);

    if pw == sw && ph == sh {
        for (dst, src) in rgb.chunks_exact_mut(3).zip(bgr.chunks_exact(3)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
        }
    } else {
        let x_step = (sw << 16) / pw.max(1);
        let y_step = (sh << 16) / ph.max(1);
        let stride = sw * 3;
        for y in 0..ph {
            let sy0 = ((y * y_step) >> 16).min(sh - 1);
            let sy1 = (sy0 + 1).min(sh - 1);
            let r0 = sy0 * stride;
            let r1 = sy1 * stride;
            let d_row = y * pw * 3;
            let mut sx_fp = 0usize;
            for x in 0..pw {
                let sx0 = (sx_fp >> 16).min(sw - 1);
                let sx1 = (sx0 + 1).min(sw - 1);
                let i00 = r0 + sx0 * 3;
                let i01 = r0 + sx1 * 3;
                let i10 = r1 + sx0 * 3;
                let i11 = r1 + sx1 * 3;
                let di = d_row + x * 3;
                rgb[di] = ((bgr[i00 + 2] as u16
                    + bgr[i01 + 2] as u16
                    + bgr[i10 + 2] as u16
                    + bgr[i11 + 2] as u16
                    + 2)
                    >> 2) as u8;
                rgb[di + 1] = ((bgr[i00 + 1] as u16
                    + bgr[i01 + 1] as u16
                    + bgr[i10 + 1] as u16
                    + bgr[i11 + 1] as u16
                    + 2)
                    >> 2) as u8;
                rgb[di + 2] = ((bgr[i00] as u16
                    + bgr[i01] as u16
                    + bgr[i10] as u16
                    + bgr[i11] as u16
                    + 2)
                    >> 2) as u8;
                sx_fp += x_step;
            }
        }
    }

    UiFrame {
        rgb_data: rgb,
        width: pw as u32,
        height: ph as u32,
    }
}

pub fn spawn_ui_encoder(app: AppHandle) -> SyncSender<UiFrame> {
    let (tx, rx) = sync_channel::<UiFrame>(1);

    thread::spawn(move || {
        let mut jpeg_buf: Vec<u8> = Vec::with_capacity(49152);

        while let Ok(frame) = rx.recv() {
            let rgb = frame.rgb_data;
            if should_render_preview() {
                jpeg_buf.clear();
                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_buf, 82);
                if enc
                    .encode(&rgb, frame.width, frame.height, image::ExtendedColorType::Rgb8)
                    .is_ok()
                {
                    let b64 = general_purpose::STANDARD.encode(&jpeg_buf);
                    let _ = app.emit("frame-update", b64);
                }
            }
            if let Ok(mut pool) = UI_RGB_POOL.get_or_init(|| Mutex::new(None)).lock() {
                *pool = Some(rgb);
            }
        }
    });

    tx
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StreamSource {
    H264,
    Mjpeg,
    Rtsp,
    Webcam,
    #[serde(rename = "gopro")]
    GoPro,
}

#[tauri::command]
pub fn start_sender(app: AppHandle, source: StreamSource, url: String) {
    let session_id = ACTIVE_SESSION_ID.fetch_add(1, Ordering::SeqCst) + 1;
    println!("sender[#{session_id}]: starting {:?} at {}", source, url);
    clear_frozen_cache();

    if matches!(source, StreamSource::H264 | StreamSource::Mjpeg | StreamSource::Rtsp) {
        if let Some(after_scheme) = url.strip_prefix("http://") {
            let host_port = after_scheme.split('/').next().unwrap_or("");
            if !host_port.is_empty() {
                set_phone_base_url(Some(format!("http://{host_port}")));
            }
        }
    } else {
        set_phone_base_url(None);
    }

    thread::spawn(move || match source {
        StreamSource::H264 | StreamSource::Rtsp => run_h264_http(app, url, session_id),
        StreamSource::Mjpeg => run_mjpeg(app, url, session_id),
        StreamSource::Webcam => crate::webcam::run_local_webcam(app, url, session_id),
        StreamSource::GoPro => run_gopro_udp(app, url, session_id),
    });
}

#[tauri::command]
pub fn stop_sender() {
    ACTIVE_SESSION_ID.fetch_add(1, Ordering::SeqCst);
    STREAM_CONNECTED.store(false, Ordering::Relaxed);
    set_phone_base_url(None);
}

fn has_any_transform() -> bool {
    if is_frozen() {
        return true;
    }
    let cfg = get_transform_config();
    cfg.flip_h
        || cfg.flip_v
        || cfg.rotation != 0
        || cfg.brightness != 0
        || cfg.contrast != 100
        || cfg.saturation != 100
}

fn decode_jpeg_to_bgr_vec(jpeg_bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = JpegDecoder::new(jpeg_bytes);
    let mut pixels = decoder.decode().ok()?;
    let (w, h) = decoder.dimensions()?;
    if pixels.len() < w * h * 3 {
        return None;
    }
    for chunk in pixels.chunks_exact_mut(3) {
        chunk.swap(0, 2);
    }
    Some((pixels, w as u32, h as u32))
}

// ==================== PARALLEL ZERO-COPY SWSCALE + STAGE-2 DECOUPLED WORKER ====================

struct SendAvFrame(*mut ffi::AVFrame);
unsafe impl Send for SendAvFrame {}

impl SendAvFrame {
    fn from_moved(src: *mut ffi::AVFrame) -> Option<Self> {
        unsafe {
            let dst = ffi::av_frame_alloc();
            if dst.is_null() {
                return None;
            }
            ffi::av_frame_move_ref(dst, src);
            Some(Self(dst))
        }
    }

    fn as_ptr(&self) -> *const ffi::AVFrame {
        self.0
    }
}

impl Drop for SendAvFrame {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                ffi::av_frame_free(&mut self.0);
            }
        }
    }
}

struct SendSwsCtx(*mut ffi::SwsContext);
unsafe impl Send for SendSwsCtx {}
unsafe impl Sync for SendSwsCtx {}

impl Drop for SendSwsCtx {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                ffi::sws_freeContext(self.0);
            }
        }
    }
}

struct ParallelSws {
    fmt: ffi::AVPixelFormat,
    w: i32,
    h: i32,
    slices: usize,
    slice_h: i32,
    ctxs: Vec<SendSwsCtx>,
}

impl ParallelSws {
    fn new(fmt: ffi::AVPixelFormat, w: i32, h: i32) -> Option<Self> {
        let can_slice = matches!(
            fmt,
            ffi::AVPixelFormat::AV_PIX_FMT_NV12
                | ffi::AVPixelFormat::AV_PIX_FMT_YUV420P
                | ffi::AVPixelFormat::AV_PIX_FMT_YUVJ420P
        ) && h >= 480
            && (h % 8 == 0);

        let slices = if can_slice {
            thread::available_parallelism()
                .map(|n| (n.get() / 2).clamp(2, 4))
                .unwrap_or(4)
        } else {
            1
        };

        let slice_h = if slices > 1 && (h as usize) % (slices * 2) == 0 {
            h / (slices as i32)
        } else {
            h
        };
        let actual_slices = if slice_h == h { 1 } else { slices };

        let mut ctxs = Vec::with_capacity(actual_slices);
        for _ in 0..actual_slices {
            let ctx = unsafe {
                ffi::sws_getContext(
                    w,
                    slice_h,
                    fmt,
                    w,
                    slice_h,
                    ffi::AVPixelFormat::AV_PIX_FMT_BGR24,
                    1i32, // SWS_FAST_BILINEAR
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                )
            };
            if ctx.is_null() {
                return None;
            }
            ctxs.push(SendSwsCtx(ctx));
        }

        Some(Self {
            fmt,
            w,
            h,
            slices: actual_slices,
            slice_h,
            ctxs,
        })
    }

    /// Zero-copy parallel YUV/NV12 -> BGR24 directly into the pooled destination Vec<u8>!
    fn convert_into(&self, frame: *const ffi::AVFrame, dst_bgr: &mut [u8]) -> bool {
        let row_bytes = (self.w as usize) * 3;
        if dst_bgr.len() < row_bytes * (self.h as usize) {
            return false;
        }
        let f = unsafe { &*frame };
        let fmt = self.fmt;
        let slice_h = self.slice_h;

        if self.slices == 1 {
            let dst_ptrs = [dst_bgr.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
            let dst_strides = [row_bytes as i32, 0, 0, 0];
            let src_ptrs = [
                f.data[0] as *const u8,
                f.data[1] as *const u8,
                f.data[2] as *const u8,
                f.data[3] as *const u8,
            ];
            let rc = unsafe {
                ffi::sws_scale(
                    self.ctxs[0].0,
                    src_ptrs.as_ptr(),
                    f.linesize.as_ptr(),
                    0,
                    self.h,
                    dst_ptrs.as_ptr(),
                    dst_strides.as_ptr(),
                )
            };
            return rc > 0;
        }

        let s0 = f.linesize[0] as isize;
        let s1 = f.linesize[1] as isize;
        let s2 = f.linesize[2] as isize;
        let p0 = f.data[0] as usize;
        let p1 = f.data[1] as usize;
        let p2 = f.data[2] as usize;
        let linesize = f.linesize;
        let chunk_bytes = (slice_h as usize) * row_bytes;
        let is_nv12 = fmt == ffi::AVPixelFormat::AV_PIX_FMT_NV12;

        crate::effects::run_in_fx_pool(|| {
            dst_bgr[..(self.h as usize) * row_bytes]
                .par_chunks_exact_mut(chunk_bytes)
                .enumerate()
                .for_each(|(idx, dst_chunk)| {
                    let y0 = (idx as isize) * (slice_h as isize);
                    let src_ptrs = if is_nv12 {
                        [
                            (p0 as isize + y0 * s0) as *const u8,
                            (p1 as isize + (y0 / 2) * s1) as *const u8,
                            ptr::null(),
                            ptr::null(),
                        ]
                    } else {
                        [
                            (p0 as isize + y0 * s0) as *const u8,
                            (p1 as isize + (y0 / 2) * s1) as *const u8,
                            (p2 as isize + (y0 / 2) * s2) as *const u8,
                            ptr::null(),
                        ]
                    };
                    let dst_ptrs = [
                        dst_chunk.as_mut_ptr(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                    ];
                    let dst_strides = [row_bytes as i32, 0, 0, 0];
                    unsafe {
                        ffi::sws_scale(
                            self.ctxs[idx].0,
                            src_ptrs.as_ptr(),
                            linesize.as_ptr(),
                            0,
                            slice_h,
                            dst_ptrs.as_ptr(),
                            dst_strides.as_ptr(),
                        );
                    }
                });
        });
        true
    }
}

struct Stage2Slot {
    latest: Option<SendAvFrame>,
    closed: bool,
}

struct Stage2Pipeline {
    slot: Arc<(Mutex<Stage2Slot>, Condvar)>,
    rendered_frames: Arc<AtomicU32>,
    max_fx_ms: Arc<AtomicU64>,
    last_w: Arc<AtomicU32>,
    last_h: Arc<AtomicU32>,
    dropped_stage2: Arc<AtomicU64>,
}

impl Stage2Pipeline {
    fn spawn(app: AppHandle, session_id: u64) -> Self {
        let slot = Arc::new((
            Mutex::new(Stage2Slot {
                latest: None,
                closed: false,
            }),
            Condvar::new(),
        ));
        let rendered_frames = Arc::new(AtomicU32::new(0));
        let max_fx_ms = Arc::new(AtomicU64::new(0));
        let last_w = Arc::new(AtomicU32::new(0));
        let last_h = Arc::new(AtomicU32::new(0));
        let dropped_stage2 = Arc::new(AtomicU64::new(0));

        let s_clone = slot.clone();
        let rf_clone = rendered_frames.clone();
        let fx_clone = max_fx_ms.clone();
        let lw_clone = last_w.clone();
        let lh_clone = last_h.clone();

        thread::spawn(move || {
            let ui_tx = spawn_ui_encoder(app);
            let mut sws: Option<ParallelSws> = None;
            let mut last_ui_push = Instant::now() - Duration::from_secs(1);

            while is_session_active(session_id) {
                let frame = {
                    let (lock, cvar) = &*s_clone;
                    let mut g = lock.lock().unwrap();
                    while g.latest.is_none() && !g.closed && is_session_active(session_id) {
                        let (ng, _) = cvar.wait_timeout(g, Duration::from_millis(80)).unwrap();
                        g = ng;
                    }
                    if let Some(f) = g.latest.take() {
                        f
                    } else if g.closed || !is_session_active(session_id) {
                        break;
                    } else {
                        continue;
                    }
                };

                let preview_on = should_render_preview();
                let vcam_on = is_cam_running();
                let want_ui_now =
                    preview_on && last_ui_push.elapsed() >= current_preview_interval();

                if !vcam_on && !want_ui_now && !is_frozen() {
                    continue;
                }

                let (width, height, fmt) = unsafe {
                    let f = &*frame.as_ptr();
                    (
                        f.width.max(0) as u32,
                        f.height.max(0) as u32,
                        std::mem::transmute::<i32, ffi::AVPixelFormat>(f.format),
                    )
                };
                if width == 0 || height == 0 {
                    continue;
                }

                let rebuild = match sws {
                    Some(ref s) => s.fmt != fmt || s.w != width as i32 || s.h != height as i32,
                    None => true,
                };
                if rebuild {
                    sws = ParallelSws::new(fmt, width as i32, height as i32);
                }
                let Some(ref converter) = sws else {
                    continue;
                };

                let t0 = Instant::now();
                let mut raw_bgr = take_pooled_frame_buf((width as usize) * (height as usize) * 3);
                if !converter.convert_into(frame.as_ptr(), &mut raw_bgr) {
                    recycle_frame_buf(raw_bgr);
                    continue;
                }
                drop(frame); // Release AVFrame immediately before FX!

                let (out_bgr, out_w, out_h) = process_bgr_frame(raw_bgr, width, height);
                let proc_ms = t0.elapsed().as_millis() as u64;
                fx_clone.fetch_max(proc_ms, Ordering::Relaxed);
                lw_clone.store(out_w, Ordering::Relaxed);
                lh_clone.store(out_h, Ordering::Relaxed);
                rf_clone.fetch_add(1, Ordering::Relaxed);

                if want_ui_now {
                    let ui_frame = build_small_ui_rgb(&out_bgr, out_w, out_h);
                    if ui_tx.try_send(ui_frame).is_ok() {
                        last_ui_push = Instant::now();
                    }
                }

                if vcam_on {
                    push_frame(ProcessedFrame {
                        bgr: out_bgr,
                        width: out_w,
                        height: out_h,
                    });
                } else {
                    recycle_frame_buf(out_bgr);
                }
            }
            drop(ui_tx);
        });

        Self {
            slot,
            rendered_frames,
            max_fx_ms,
            last_w,
            last_h,
            dropped_stage2,
        }
    }

    fn push(&self, frame: SendAvFrame) {
        let (lock, cvar) = &*self.slot;
        let mut g = lock.lock().unwrap();
        if g.latest.replace(frame).is_some() {
            self.dropped_stage2.fetch_add(1, Ordering::Relaxed);
        }
        cvar.notify_one();
    }

    fn close(&self) {
        let (lock, cvar) = &*self.slot;
        let mut g = lock.lock().unwrap();
        g.closed = true;
        g.latest = None;
        cvar.notify_all();
    }
}

// ==================== H.264 DECODER SETUP ====================

unsafe extern "C" fn get_hw_format(
    _ctx: *mut ffi::AVCodecContext,
    pix_fmts: *const ffi::AVPixelFormat,
) -> ffi::AVPixelFormat {
    let mut p = pix_fmts;
    unsafe {
        while *p != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
            if *p == HW_PIX_FMT {
                return *p;
            }
            p = p.add(1);
        }
    }
    ffi::AVPixelFormat::AV_PIX_FMT_NONE
}

unsafe fn try_attach_hw_raw(
    ctx_ptr: *mut ffi::AVCodecContext,
    decoder_codec: &ff::Codec,
    hwaccel_type: ffi::AVHWDeviceType,
) -> bool {
    let mut i = 0;
    let mut matched_fmt: Option<ffi::AVPixelFormat> = None;
    loop {
        let config = unsafe { ffi::avcodec_get_hw_config(decoder_codec.as_ptr(), i) };
        if config.is_null() {
            break;
        }
        let cfg = unsafe { *config };
        if (cfg.methods & ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32) != 0
            && cfg.device_type == hwaccel_type
        {
            matched_fmt = Some(cfg.pix_fmt);
            break;
        }
        i += 1;
    }

    let Some(fmt) = matched_fmt else {
        return false;
    };

    let mut hw_device_ctx: *mut ffi::AVBufferRef = ptr::null_mut();
    let ret = unsafe {
        ffi::av_hwdevice_ctx_create(
            &mut hw_device_ctx,
            hwaccel_type,
            ptr::null(),
            ptr::null_mut(),
            0,
        )
    };
    if ret < 0 {
        return false;
    }

    unsafe {
        HW_PIX_FMT = fmt;
        (*ctx_ptr).hw_device_ctx = ffi::av_buffer_ref(hw_device_ctx);
        (*ctx_ptr).get_format = Some(get_hw_format);
    }
    true
}

fn create_h264_decoder(use_hw: bool) -> Result<(ff::decoder::Video, bool), String> {
    let codec = ff::decoder::find(ff::codec::Id::H264)
        .ok_or_else(|| "H.264 декодер не найден".to_string())?;
    let mut ctx = ff::codec::context::Context::new_with_codec(codec);

    // Configure flags, slice-threading, AND D3D11VA BEFORE avcodec_open2 (ctx.decoder().video())!
    let hw_attached = unsafe {
        let ptr = ctx.as_mut_ptr();
        (*ptr).flags |= ffi::AV_CODEC_FLAG_LOW_DELAY as i32;
        (*ptr).flags2 |= ffi::AV_CODEC_FLAG2_FAST as i32;
        let hw = if use_hw {
            try_attach_hw_raw(ptr, &codec, ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA)
        } else {
            false
        };
        if hw {
            (*ptr).thread_count = 1;
        } else {
            (*ptr).thread_type = ffi::FF_THREAD_SLICE as i32;
            (*ptr).thread_count = thread::available_parallelism()
                .map(|n| (n.get() / 2).clamp(2, 4) as i32)
                .unwrap_or(4);
        }
        hw
    };

    let video = ctx.decoder().video().map_err(|e| e.to_string())?;
    Ok((video, hw_attached))
}

fn classify_h264_packet(buf: &[u8]) -> (bool, bool) {
    let mut has_sps = false;
    let mut has_idr = false;
    let mut i = 0usize;
    while i + 3 < buf.len() {
        if buf[i] == 0 && buf[i + 1] == 0 {
            let nal_idx = if buf[i + 2] == 1 {
                Some(i + 3)
            } else if i + 4 < buf.len() && buf[i + 2] == 0 && buf[i + 3] == 1 {
                Some(i + 4)
            } else {
                None
            };
            if let Some(ni) = nal_idx {
                if ni < buf.len() {
                    let nal_type = buf[ni] & 0x1F;
                    if nal_type == 7 {
                        has_sps = true;
                    } else if nal_type == 5 {
                        has_idr = true;
                    }
                    i = ni + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    (has_sps, has_idr)
}

struct SharedPktQueue {
    pkts: VecDeque<Vec<u8>>,
    closed: bool,
    need_idr: bool,
}

// ==================== 1. ZERO-LATENCY DIRECT H.264 ANNEX-B HTTP PATH ====================

fn run_h264_http(app: AppHandle, url: String, session_id: u64) {
    let _ = ff::init();

    let client = match reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(None)
        .tcp_nodelay(true)
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            if is_session_active(session_id) {
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: format!("HTTP ошибка: {e}"),
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let reader = match client.get(&url).send() {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            if is_session_active(session_id) {
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: format!("Сервер вернул HTTP {}", r.status()),
                        unexpected: true,
                    },
                );
            }
            return;
        }
        Err(_) => {
            if is_session_active(session_id) {
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: "Поток H.264 недоступен".to_string(),
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let queue_pair = Arc::new((
        Mutex::new(SharedPktQueue {
            pkts: VecDeque::with_capacity(8),
            closed: false,
            need_idr: false,
        }),
        Condvar::new(),
    ));
    let reader_queue = queue_pair.clone();
    let max_net_gap_ms = Arc::new(AtomicU64::new(0));
    let reader_drops = Arc::new(AtomicU64::new(0));
    let r_gap = max_net_gap_ms.clone();
    let r_drops = reader_drops.clone();
    thread::spawn(move || {
        let mut reader = reader;
        let mut len_buf = [0u8; 4];
        let mut last_pkt_at: Option<Instant> = None;
        while is_session_active(session_id) {
            if reader.read_exact(&mut len_buf).is_err() {
                break;
            }
            let pkt_len = u32::from_be_bytes(len_buf) as usize;
            if pkt_len == 0 || pkt_len > 8 * 1024 * 1024 {
                break;
            }
            let mut pkt = vec![0u8; pkt_len];
            if reader.read_exact(&mut pkt).is_err() {
                break;
            }
            let now = Instant::now();
            if let Some(prev) = last_pkt_at {
                let g = now.duration_since(prev).as_millis() as u64;
                r_gap.fetch_max(g, Ordering::Relaxed);
            }
            last_pkt_at = Some(now);
            let (is_sps, is_idr) = classify_h264_packet(&pkt);
            let (lock, cvar) = &*reader_queue;
            let mut q = lock.lock().unwrap();
            if is_sps {
                q.pkts.push_back(pkt);
            } else if q.need_idr {
                if is_idr {
                    q.need_idr = false;
                    q.pkts.push_back(pkt);
                }
            } else if q.pkts.len() >= 30 {
                r_drops.fetch_add(1, Ordering::Relaxed);
                q.pkts.retain(|p| classify_h264_packet(p).0);
                if is_idr {
                    q.pkts.push_back(pkt);
                } else {
                    q.need_idr = true;
                }
            } else {
                q.pkts.push_back(pkt);
            }
            cvar.notify_one();
        }
        let (lock, cvar) = &*reader_queue;
        lock.lock().unwrap().closed = true;
        cvar.notify_all();
    });

    let want_hw = HW_DECODE_ENABLED.load(Ordering::Relaxed);
    let (mut decoder, mut use_hw) = match create_h264_decoder(want_hw) {
        Ok(pair) => pair,
        Err(e) => {
            if is_session_active(session_id) {
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: e,
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let stage2 = Stage2Pipeline::spawn(app.clone(), session_id);
    let mut last_sps: Vec<u8> = Vec::new();
    STREAM_CONNECTED.store(true, Ordering::Relaxed);

    let mut decoded_in_sec = 0u32;
    let mut total_decoded_frames = 0u64;
    let mut packets_since_idr = 0u32;
    let mut stats_timer = Instant::now();
    let mut last_ui_hint = Instant::now() - Duration::from_secs(1);
    let mut decoded_frame = ff::util::frame::Video::empty();
    let mut sw_frame = ff::util::frame::Video::empty();
    push_pc_log(format!(
        "START session=#{session_id} url={url} hw_init={use_hw} (3-stage decoupled)"
    ));

    while is_session_active(session_id) {
        let pkt_buf = {
            let (lock, cvar) = &*queue_pair;
            let mut q = lock.lock().unwrap();
            while q.pkts.is_empty() && !q.closed && is_session_active(session_id) {
                let (nq, _) = cvar.wait_timeout(q, Duration::from_millis(80)).unwrap();
                q = nq;
            }
            if let Some(p) = q.pkts.pop_front() {
                p
            } else if q.closed || !is_session_active(session_id) {
                break;
            } else {
                continue;
            }
        };

        if !is_session_active(session_id) {
            break;
        }

        let (is_sps_pkt, is_idr_pkt) = classify_h264_packet(&pkt_buf);
        if is_sps_pkt && !is_idr_pkt {
            if !last_sps.is_empty() && last_sps != pkt_buf {
                unsafe {
                    ffi::avcodec_flush_buffers(decoder.as_mut_ptr());
                }
            }
            last_sps.clear();
            last_sps.extend_from_slice(&pkt_buf);
            continue;
        }

        let mut merged_pkt: Vec<u8>;
        let send_slice: &[u8] = if is_idr_pkt && !is_sps_pkt && !last_sps.is_empty() {
            merged_pkt = Vec::with_capacity(last_sps.len() + pkt_buf.len());
            merged_pkt.extend_from_slice(&last_sps);
            merged_pkt.extend_from_slice(&pkt_buf);
            &merged_pkt
        } else {
            if is_sps_pkt {
                if !last_sps.is_empty() && last_sps != pkt_buf {
                    unsafe {
                        ffi::avcodec_flush_buffers(decoder.as_mut_ptr());
                    }
                }
                last_sps.clear();
                last_sps.extend_from_slice(&pkt_buf);
            }
            &pkt_buf
        };

        if is_idr_pkt {
            packets_since_idr = 1;
        } else if packets_since_idr > 0 {
            packets_since_idr += 1;
        }

        let ff_pkt = ff::Packet::copy(send_slice);
        if decoder.send_packet(&ff_pkt).is_err() {
            if use_hw {
                println!("sender[#{session_id}]: D3D11VA rejected packet, switching to CPU H.264");
                if let Ok((sw_dec, _)) = create_h264_decoder(false) {
                    decoder = sw_dec;
                    use_hw = false;
                    let _ = decoder.send_packet(&ff_pkt);
                }
            }
            continue;
        }

        let mut got_frame_this_pkt = false;
        while decoder.receive_frame(&mut decoded_frame).is_ok() {
            got_frame_this_pkt = true;
            total_decoded_frames += 1;
            decoded_in_sec += 1;

            let preview_on = should_render_preview();
            let vcam_on = is_cam_running();
            let want_ui_now = preview_on && last_ui_hint.elapsed() >= current_preview_interval();

            if vcam_on || want_ui_now || is_frozen() {
                if want_ui_now {
                    last_ui_hint = Instant::now();
                }
                let frame_to_send =
                    if use_hw && decoded_frame.format() == ff::format::Pixel::D3D11 {
                        let ok = unsafe {
                            ffi::av_hwframe_transfer_data(
                                sw_frame.as_mut_ptr(),
                                decoded_frame.as_ptr(),
                                0,
                            ) >= 0
                        };
                        if !ok {
                            continue;
                        }
                        SendAvFrame::from_moved(unsafe { sw_frame.as_mut_ptr() })
                    } else {
                        SendAvFrame::from_moved(unsafe { decoded_frame.as_mut_ptr() })
                    };

                if let Some(sf) = frame_to_send {
                    stage2.push(sf);
                }
            }

            let elapsed = stats_timer.elapsed().as_secs_f32();
            if elapsed >= 1.0 {
                let rendered = stage2.rendered_frames.swap(0, Ordering::Relaxed);
                let out_fps = if is_cam_running() && rendered > 0 {
                    (rendered as f32 / elapsed * 10.0).round() / 10.0
                } else {
                    (decoded_in_sec as f32 / elapsed * 10.0).round() / 10.0
                };
                let net_gap = max_net_gap_ms.swap(0, Ordering::Relaxed);
                let drops = reader_drops.swap(0, Ordering::Relaxed);
                let s2_drops = stage2.dropped_stage2.swap(0, Ordering::Relaxed);
                let proc_peak = stage2.max_fx_ms.swap(0, Ordering::Relaxed);
                let cur_w = stage2.last_w.load(Ordering::Relaxed);
                let cur_h = stage2.last_h.load(Ordering::Relaxed);
                push_pc_log(format!(
                    "RX decFps={decoded_in_sec} outFps={out_fps} {cur_w}x{cur_h} dec={} | netGap={net_gap}ms fxPeak={proc_peak}ms qDrop={drops} s2Drop={s2_drops}",
                    if use_hw { "GPU" } else { "CPU" }
                ));
                let _ = app.emit(
                    "stream-stats",
                    StreamStats {
                        fps: out_fps,
                        width: cur_w,
                        height: cur_h,
                        decoder: if use_hw {
                            "H.264 GPU".to_string()
                        } else {
                            "H.264 CPU".to_string()
                        },
                        frozen: is_frozen(),
                        preview_active: preview_on,
                    },
                );
                decoded_in_sec = 0;
                stats_timer = Instant::now();
            }
        }

        if use_hw && !got_frame_this_pkt && total_decoded_frames == 0 && packets_since_idr >= 15 {
            println!("sender[#{session_id}]: D3D11VA produced 0 frames after {packets_since_idr} pkts — switching to CPU H.264!");
            if let Ok((sw_dec, _)) = create_h264_decoder(false) {
                decoder = sw_dec;
                use_hw = false;
                packets_since_idr = 0;
            }
        }
    }

    stage2.close();
    if is_session_active(session_id) {
        STREAM_CONNECTED.store(false, Ordering::Relaxed);
        let _ = app.emit(
            "stream-ended",
            StreamEndedPayload {
                reason: "Поток H.264 прерван".to_string(),
                unexpected: true,
            },
        );
    }
}

// ==================== 2. NATIVE GOPRO MPEG-TS OVER UDP (PORT 8554) ====================

fn create_gopro_decoder(
    params: &ff::codec::Parameters,
    use_hw: bool,
) -> Result<(ff::decoder::Video, bool), String> {
    let codec = ff::decoder::find(params.id())
        .ok_or_else(|| format!("Видеокодек GoPro ({:?}) не найден", params.id()))?;
    let mut ctx = ff::codec::context::Context::new_with_codec(codec);

    // Copy stream extradata/dimensions/profile AND configure HW/threads BEFORE avcodec_open2!
    // Do NOT force AV_CODEC_FLAG_LOW_DELAY because GoPro MPEG-TS can contain B-frames / reordering.
    let hw_attached = unsafe {
        let ptr = ctx.as_mut_ptr();
        if ffi::avcodec_parameters_to_context(ptr, params.as_ptr()) < 0 {
            return Err("Не удалось применить параметры видеопотока GoPro".to_string());
        }
        (*ptr).flags2 |= ffi::AV_CODEC_FLAG2_FAST as i32;
        let hw = if use_hw {
            try_attach_hw_raw(ptr, &codec, ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA)
        } else {
            false
        };
        if hw {
            (*ptr).thread_count = 1;
        } else {
            (*ptr).thread_type = ffi::FF_THREAD_SLICE as i32;
            (*ptr).thread_count = thread::available_parallelism()
                .map(|n| (n.get() / 2).clamp(2, 4) as i32)
                .unwrap_or(4);
        }
        hw
    };

    let video = ctx.decoder().video().map_err(|e| e.to_string())?;
    Ok((video, hw_attached))
}

fn run_gopro_udp(app: AppHandle, spec: String, session_id: u64) {
    let _ = ff::init();

    // Spec format: "<ip>|<port>"
    let mut parts = spec.split('|');
    let gopro_ip = parts.next().unwrap_or("").trim().to_string();
    let udp_port: u16 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(gopro::GOPRO_UDP_PORT);

    // Spawn GoPro Keep-Alive heartbeat thread (prevents Hero 12 auto-sleep!)
    let ka_ip = gopro_ip.clone();
    thread::spawn(move || {
        while is_session_active(session_id) {
            for _ in 0..25 {
                if !is_session_active(session_id) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            if is_session_active(session_id) && !ka_ip.is_empty() {
                gopro::send_gopro_keepalive(&ka_ip);
            }
        }
        if !ka_ip.is_empty() {
            gopro::gopro_stop_internal(&ka_ip);
        }
    });

    // CRITICAL FIX: in FFmpeg udp.c, fifo_size is in 188-byte MPEG-TS packet units!
    // 32768 * 188 = 6.1 MB circular buffer + 4 MB OS socket buffer (previous 5000000 asked for 940 MB!).
    let udp_url = format!(
        "udp://0.0.0.0:{udp_port}?overrun_nonfatal=1&fifo_size=32768&buffer_size=4194304&timeout=6000000"
    );
    let mut opts = ff::Dictionary::new();
    opts.set("fflags", "discardcorrupt+genpts");
    opts.set("probesize", "1048576");
    opts.set("analyzeduration", "1200000");
    opts.set("max_delay", "200000");

    push_pc_log(format!(
        "GOPRO UDP OPEN session=#{session_id} ip={gopro_ip} url={udp_url}"
    ));

    let mut ictx = match ff::format::input_with_dictionary(&udp_url, opts) {
        Ok(ctx) => ctx,
        Err(e) => {
            if is_session_active(session_id) {
                STREAM_CONNECTED.store(false, Ordering::Relaxed);
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: format!(
                            "Не пришёл видеопоток GoPro (UDP {udp_port}): {e}. Нажми «Разрешить UDP 8554» в окне GoPro."
                        ),
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let (video_stream_idx, stream_params) = match ictx.streams().best(ff::media::Type::Video) {
        Some(s) => (s.index(), s.parameters()),
        None => {
            if is_session_active(session_id) {
                STREAM_CONNECTED.store(false, Ordering::Relaxed);
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: "В UDP-потоке GoPro не найден видеоканал".to_string(),
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let want_hw = HW_DECODE_ENABLED.load(Ordering::Relaxed);
    let (mut decoder, mut use_hw) = match create_gopro_decoder(&stream_params, want_hw) {
        Ok(pair) => pair,
        Err(e) => {
            if is_session_active(session_id) {
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: e,
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let stage2 = Stage2Pipeline::spawn(app.clone(), session_id);
    STREAM_CONNECTED.store(true, Ordering::Relaxed);

    let mut decoded_in_sec = 0u32;
    let mut total_decoded = 0u64;
    let mut pkts_seen = 0u32;
    let mut stats_timer = Instant::now();
    let mut last_ui_hint = Instant::now() - Duration::from_secs(1);
    let mut decoded_frame = ff::util::frame::Video::empty();
    let mut sw_frame = ff::util::frame::Video::empty();

    for (stream, packet) in ictx.packets() {
        if !is_session_active(session_id) {
            break;
        }
        if stream.index() != video_stream_idx || packet.is_corrupt() {
            continue;
        }
        pkts_seen += 1;

        if decoder.send_packet(&packet).is_err() {
            if use_hw {
                if let Ok((sw_dec, _)) = create_gopro_decoder(&stream_params, false) {
                    decoder = sw_dec;
                    use_hw = false;
                    let _ = decoder.send_packet(&packet);
                }
            }
            continue;
        }

        let mut got_frame = false;
        while decoder.receive_frame(&mut decoded_frame).is_ok() {
            got_frame = true;
            total_decoded += 1;
            decoded_in_sec += 1;

            let preview_on = should_render_preview();
            let vcam_on = is_cam_running();
            let want_ui_now = preview_on && last_ui_hint.elapsed() >= current_preview_interval();

            if vcam_on || want_ui_now || is_frozen() {
                if want_ui_now {
                    last_ui_hint = Instant::now();
                }
                let frame_to_send =
                    if use_hw && decoded_frame.format() == ff::format::Pixel::D3D11 {
                        let ok = unsafe {
                            ffi::av_hwframe_transfer_data(
                                sw_frame.as_mut_ptr(),
                                decoded_frame.as_ptr(),
                                0,
                            ) >= 0
                        };
                        if !ok {
                            continue;
                        }
                        SendAvFrame::from_moved(unsafe { sw_frame.as_mut_ptr() })
                    } else {
                        SendAvFrame::from_moved(unsafe { decoded_frame.as_mut_ptr() })
                    };
                if let Some(sf) = frame_to_send {
                    stage2.push(sf);
                }
            }

            let elapsed = stats_timer.elapsed().as_secs_f32();
            if elapsed >= 1.0 {
                let rendered = stage2.rendered_frames.swap(0, Ordering::Relaxed);
                let out_fps = if is_cam_running() && rendered > 0 {
                    (rendered as f32 / elapsed * 10.0).round() / 10.0
                } else {
                    (decoded_in_sec as f32 / elapsed * 10.0).round() / 10.0
                };
                let cur_w = stage2.last_w.load(Ordering::Relaxed);
                let cur_h = stage2.last_h.load(Ordering::Relaxed);
                let _ = app.emit(
                    "stream-stats",
                    StreamStats {
                        fps: out_fps,
                        width: cur_w,
                        height: cur_h,
                        decoder: if use_hw {
                            "GoPro GPU".to_string()
                        } else {
                            "GoPro CPU".to_string()
                        },
                        frozen: is_frozen(),
                        preview_active: preview_on,
                    },
                );
                decoded_in_sec = 0;
                stats_timer = Instant::now();
            }
        }

        if use_hw && !got_frame && total_decoded == 0 && pkts_seen >= 20 {
            if let Ok((sw_dec, _)) = create_gopro_decoder(&stream_params, false) {
                decoder = sw_dec;
                use_hw = false;
            }
        }
    }

    stage2.close();
    if is_session_active(session_id) {
        STREAM_CONNECTED.store(false, Ordering::Relaxed);
        let _ = app.emit(
            "stream-ended",
            StreamEndedPayload {
                reason: "Поток GoPro завершён".to_string(),
                unexpected: true,
            },
        );
    }
}

// ==================== 3. FALLBACK MJPEG PATH ====================

fn find_marker(buffer: &[u8], marker: &[u8]) -> Option<usize> {
    if buffer.len() < marker.len() {
        return None;
    }
    buffer.windows(marker.len()).position(|w| w == marker)
}

fn read_next_jpeg(reader: &mut impl Read, buffer: &mut Vec<u8>, chunk: &mut [u8]) -> Option<Vec<u8>> {
    const HEADER_MARKER: [u8; 4] = [13, 10, 13, 10];
    let header_end = loop {
        if let Some(pos) = find_marker(buffer, &HEADER_MARKER) {
            break pos;
        }
        let n = reader.read(chunk).ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
    };

    let header_text = String::from_utf8_lossy(&buffer[0..header_end]);
    let content_length: usize = header_text.lines().find_map(|line| {
        if line.to_ascii_lowercase().starts_with("content-length:") {
            line.split(':').nth(1)?.trim().parse().ok()
        } else {
            None
        }
    })?;

    let frame_len = header_end + 4 + content_length;
    while buffer.len() < frame_len {
        let n = reader.read(chunk).ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
    }

    let jpeg = buffer[(header_end + 4)..frame_len].to_vec();
    buffer.drain(..frame_len);
    Some(jpeg)
}

fn run_mjpeg(app: AppHandle, url: String, session_id: u64) {
    let client = match reqwest::blocking::Client::builder()
        .timeout(None)
        .connect_timeout(Duration::from_secs(3))
        .tcp_nodelay(true)
        .build()
    {
        Ok(c) => c,
        Err(_) => return,
    };

    let mut reader = match client.get(&url).send() {
        Ok(r) => r,
        Err(_) => {
            if is_session_active(session_id) {
                let _ = app.emit(
                    "stream-ended",
                    StreamEndedPayload {
                        reason: "Поток MJPEG недоступен".to_string(),
                        unexpected: true,
                    },
                );
            }
            return;
        }
    };

    let mut buffer: Vec<u8> = Vec::with_capacity(262_144);
    let mut chunk = [0u8; 32768];
    let ui_tx = spawn_ui_encoder(app.clone());

    let mut frames_in_sec = 0u32;
    let mut stats_timer = Instant::now();
    let mut last_ui_direct = Instant::now();
    let mut last_w = 0u32;
    let mut last_h = 0u32;

    while is_session_active(session_id) {
        let Some(jpeg) = read_next_jpeg(&mut reader, &mut buffer, &mut chunk) else {
            break;
        };

        frames_in_sec += 1;
        let preview_on = should_render_preview();
        let vcam_on = is_cam_running();
        let transformed = has_any_transform();

        if !preview_on && !vcam_on && !is_frozen() {
            // Eco skip
        } else if !transformed && !vcam_on && preview_on {
            if last_w == 0 {
                let mut hdec = JpegDecoder::new(&jpeg);
                if hdec.decode_headers().is_ok() {
                    if let Some((dw, dh)) = hdec.dimensions() {
                        last_w = dw as u32;
                        last_h = dh as u32;
                    }
                }
            }
            let target_fps = PREVIEW_FPS.load(Ordering::Relaxed).max(10);
            if last_ui_direct.elapsed() >= Duration::from_millis((1000 / target_fps) as u64) {
                let b64 = general_purpose::STANDARD.encode(&jpeg);
                let _ = app.emit("frame-update", b64);
                last_ui_direct = Instant::now();
            }
        } else if let Some((bgr, w, h)) = decode_jpeg_to_bgr_vec(&jpeg) {
            let (out_bgr, out_w, out_h) = process_bgr_frame(bgr, w, h);
            last_w = out_w;
            last_h = out_h;

            if preview_on && last_ui_direct.elapsed() >= current_preview_interval() {
                let ui_frame = build_small_ui_rgb(&out_bgr, out_w, out_h);
                if ui_tx.try_send(ui_frame).is_ok() {
                    last_ui_direct = Instant::now();
                }
            }
            if vcam_on {
                push_frame(ProcessedFrame {
                    bgr: out_bgr,
                    width: out_w,
                    height: out_h,
                });
            }
        }

        let elapsed = stats_timer.elapsed().as_secs_f32();
        if elapsed >= 1.0 {
            let _ = app.emit(
                "stream-stats",
                StreamStats {
                    fps: (frames_in_sec as f32 / elapsed * 10.0).round() / 10.0,
                    width: last_w,
                    height: last_h,
                    decoder: "MJPEG".to_string(),
                    frozen: is_frozen(),
                    preview_active: preview_on,
                },
            );
            frames_in_sec = 0;
            stats_timer = Instant::now();
        }
    }

    drop(ui_tx);
    if is_session_active(session_id) {
        let _ = app.emit(
            "stream-ended",
            StreamEndedPayload {
                reason: "Поток MJPEG прерван".to_string(),
                unexpected: true,
            },
        );
    }
}

// ==================== 4. IN-APP HARDWARE BENCHMARK ====================

#[tauri::command]
pub async fn run_pc_benchmark() -> Result<String, String> {
    tokio::task::spawn_blocking(|| {
        let _ = ff::init();
        let cores = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let w = 1920i32;
        let h = 1080i32;
        let mut dst = vec![0u8; (w * h * 3) as usize];

        let mut nv12_ms = 0.0f64;
        if let Some(sws) = ParallelSws::new(ffi::AVPixelFormat::AV_PIX_FMT_NV12, w, h) {
            unsafe {
                let frame = ffi::av_frame_alloc();
                (*frame).format = ffi::AVPixelFormat::AV_PIX_FMT_NV12 as i32;
                (*frame).width = w;
                (*frame).height = h;
                if ffi::av_frame_get_buffer(frame, 32) >= 0 {
                    for _ in 0..4 {
                        sws.convert_into(frame, &mut dst);
                    }
                    let t0 = Instant::now();
                    for _ in 0..40 {
                        sws.convert_into(frame, &mut dst);
                    }
                    nv12_ms = t0.elapsed().as_secs_f64() * 1000.0 / 40.0;
                }
                let mut fp = frame;
                ffi::av_frame_free(&mut fp);
            }
        }

        // Parallel flip_h benchmark
        let row_bytes = (w as usize) * 3;
        let t1 = Instant::now();
        for _ in 0..30 {
            crate::effects::run_in_fx_pool(|| {
                dst.par_chunks_exact_mut(row_bytes).for_each(|row| {
                    let mut l = 0usize;
                    let mut r = (w as usize) - 1;
                    while l < r {
                        let li = l * 3;
                        let ri = r * 3;
                        row.swap(li, ri);
                        row.swap(li + 1, ri + 1);
                        row.swap(li + 2, ri + 2);
                        l += 1;
                        r -= 1;
                    }
                });
            });
        }
        let flip_ms = t1.elapsed().as_secs_f64() * 1000.0 / 30.0;
        let total = nv12_ms + flip_ms;
        let max_fps = if total > 0.05 { 1000.0 / total } else { 999.0 };
        format!(
            "CPU threads: {cores} | 1080p NV12→BGR: {nv12_ms:.2} ms | Mirror: {flip_ms:.2} ms | Budget: {total:.2} ms ({max_fps:.0} FPS max)"
        )
    })
    .await
    .map_err(|e| e.to_string())
}
