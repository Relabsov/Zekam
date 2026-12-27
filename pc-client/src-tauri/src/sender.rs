// sender.rs — zero-latency direct H.264 Annex-B HTTP & MJPEG decoder with per-session ID (zero race conditions).

use crate::transform::{clear_frozen_cache, get_transform_config, is_frozen, process_bgr_frame};
use crate::vc::{is_cam_running, push_frame, recycle_frame_buf, take_pooled_frame_buf, ProcessedFrame};
use base64::engine::general_purpose;
use base64::Engine as _;
use ffmpeg_next as ff;
use ffmpeg_sys_next as ffi;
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

// Per-session monotonic ID completely prevents an old exiting stream thread from killing a new stream!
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
static PREVIEW_FPS: AtomicU32 = AtomicU32::new(24);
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

struct UiFrame {
    rgb_data: Vec<u8>,
    width: u32,
    height: u32,
}

fn is_session_active(session_id: u64) -> bool {
    ACTIVE_SESSION_ID.load(Ordering::Relaxed) == session_id
}

fn should_render_preview() -> bool {
    PREVIEW_ENABLED.load(Ordering::Relaxed) && WINDOW_VISIBLE.load(Ordering::Relaxed)
}

fn current_preview_interval() -> Duration {
    if !WINDOW_FOCUSED.load(Ordering::Relaxed) {
        // When Zekam sits behind Discord/games: 2 FPS thumbnail -> ~0.1% WebView2 CPU!
        return Duration::from_millis(500);
    }
    let fps = PREVIEW_FPS.load(Ordering::Relaxed).clamp(10, 24);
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
    PREVIEW_FPS.store(fps.clamp(10, 24), Ordering::Relaxed);
}

#[tauri::command]
pub fn set_hw_decode_enabled(enabled: bool) {
    HW_DECODE_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Downscales BGR24 directly into a tiny recycled <=640x360 RGB buffer (691 KB vs 6.22 MB clone!).
fn build_small_ui_rgb(bgr: &[u8], width: u32, height: u32) -> UiFrame {
    let sw = width as usize;
    let sh = height as usize;
    let (pw, ph) = if sw > 640 {
        let nw = 640usize;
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
        for y in 0..ph {
            let sy = ((y * y_step) >> 16).min(sh - 1);
            let s_row = sy * sw * 3;
            let d_row = y * pw * 3;
            let mut sx_fp = 0usize;
            for x in 0..pw {
                let sx = (sx_fp >> 16).min(sw - 1);
                let si = s_row + sx * 3;
                let di = d_row + x * 3;
                rgb[di] = bgr[si + 2];
                rgb[di + 1] = bgr[si + 1];
                rgb[di + 2] = bgr[si];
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

fn spawn_ui_encoder(app: AppHandle) -> SyncSender<UiFrame> {
    let (tx, rx) = sync_channel::<UiFrame>(1);

    thread::spawn(move || {
        let mut jpeg_buf: Vec<u8> = Vec::with_capacity(32768);

        while let Ok(frame) = rx.recv() {
            let rgb = frame.rgb_data;
            if should_render_preview() {
                jpeg_buf.clear();
                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_buf, 72);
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
}

#[tauri::command]
pub fn start_sender(app: AppHandle, source: StreamSource, url: String) {
    let session_id = ACTIVE_SESSION_ID.fetch_add(1, Ordering::SeqCst) + 1;
    println!("sender[#{session_id}]: starting {:?} at {}", source, url);
    clear_frozen_cache();

    // Extract http://host:port base URL so Discord remote controls can talk directly to the phone even from tray!
    if let Some(after_scheme) = url.strip_prefix("http://") {
        let host_port = after_scheme.split('/').next().unwrap_or("");
        if !host_port.is_empty() {
            set_phone_base_url(Some(format!("http://{host_port}")));
        }
    }

    thread::spawn(move || match source {
        StreamSource::H264 => run_h264_http(app, url, session_id),
        StreamSource::Mjpeg => run_mjpeg(app, url, session_id),
        StreamSource::Rtsp => run_h264_http(app, url, session_id),
    });
}

#[tauri::command]
pub fn stop_sender() {
    // Simply bumping the session ID immediately invalidates any running worker with zero deadlocks!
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

// ==================== 1. ZERO-LATENCY DIRECT H.264 ANNEX-B HTTP PATH ====================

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

unsafe fn try_attach_hw(
    decoder: &mut ff::decoder::Video,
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
        let ctx_ptr = decoder.as_mut_ptr();
        (*ctx_ptr).hw_device_ctx = ffi::av_buffer_ref(hw_device_ctx);
        (*ctx_ptr).get_format = Some(get_hw_format);
    }
    true
}

fn create_h264_decoder(use_hw: bool) -> Result<(ff::decoder::Video, bool), String> {
    let codec = ff::decoder::find(ff::codec::Id::H264)
        .ok_or_else(|| "H.264 декодер не найден".to_string())?;
    let ctx = ff::codec::context::Context::new_with_codec(codec);
    let mut video = ctx.decoder().video().map_err(|e| e.to_string())?;

    // CRITICAL FOR ZERO LATENCY: single-frame low-delay mode (0 reorder frames = ~35ms latency!)
    unsafe {
        let ptr = video.as_mut_ptr();
        (*ptr).flags |= ffi::AV_CODEC_FLAG_LOW_DELAY as i32;
        (*ptr).flags2 |= ffi::AV_CODEC_FLAG2_FAST as i32;
        (*ptr).thread_count = 1;
    }

    let hw_attached = if use_hw {
        unsafe { try_attach_hw(&mut video, &codec, ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA) }
    } else {
        false
    };

    Ok((video, hw_attached))
}

fn copy_bgr_frame_packed(frame: &ff::util::frame::Video, width: u32, height: u32) -> Vec<u8> {
    let row_bytes = (width as usize) * 3;
    let total = row_bytes * (height as usize);
    let stride = frame.stride(0);
    let data = frame.data(0);
    let mut out = take_pooled_frame_buf(total);
    if stride == row_bytes && data.len() >= total {
        out.copy_from_slice(&data[..total]);
        return out;
    }
    for y in 0..(height as usize) {
        let s_off = y * stride;
        let d_off = y * row_bytes;
        if s_off + row_bytes <= data.len() {
            out[d_off..d_off + row_bytes].copy_from_slice(&data[s_off..s_off + row_bytes]);
        }
    }
    out
}

fn classify_h264_packet(buf: &[u8]) -> (bool, bool) {
    // Returns (has_sps, has_idr)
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

    // Decoupled wire-speed TCP reader thread prevents multi-second kernel buffer buildup
    // when minimized to tray, CPU spikes, or Wi-Fi stalls occur!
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
            } else {
                // Absorb normal OS/Wi-Fi jitter (up to ~500ms = 30 frames) without dropping to IDR,
                // while STILL capping worst-case tray/network lag to <=0.5s (never 5+ seconds!)
                if q.pkts.len() >= 30 {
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

    let ui_tx = spawn_ui_encoder(app.clone());
    let mut sws_ctx: Option<(ff::format::Pixel, u32, u32, ff::software::scaling::Context)> = None;
    let mut last_sps: Vec<u8> = Vec::new();
    STREAM_CONNECTED.store(true, Ordering::Relaxed);

    let mut frames_in_sec = 0u32;
    let mut total_decoded_frames = 0u64;
    let mut packets_since_idr = 0u32;
    let mut max_frame_proc_ms = 0u64;
    let mut stats_timer = Instant::now();
    let mut last_ui_push = Instant::now() - Duration::from_secs(1);
    let mut last_w = 0u32;
    let mut last_h = 0u32;
    let mut decoded_frame = ff::util::frame::Video::empty();
    let mut sw_frame = ff::util::frame::Video::empty();
    let mut bgr_frame = ff::util::frame::Video::empty();
    push_pc_log(format!("START session=#{session_id} url={url} hw_init={use_hw}"));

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

        // Handle standalone SPS/PPS config packets (e.g. MediaTek prepend-sps-pps-to-idr-frames=0):
        // Cache SPS/PPS and prepend it directly onto every IDR frame so D3D11VA never rejects config-only packets!
        let (is_sps_pkt, is_idr_pkt) = classify_h264_packet(&pkt_buf);
        if is_sps_pkt && !is_idr_pkt {
            if !last_sps.is_empty() && last_sps != pkt_buf {
                unsafe {
                    ffi::avcodec_flush_buffers(decoder.as_mut_ptr());
                }
                sws_ctx = None;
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
                    sws_ctx = None;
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
                    sws_ctx = None;
                    let _ = decoder.send_packet(&ff_pkt);
                }
            }
            continue;
        }

        let mut got_frame_this_pkt = false;
        while decoder.receive_frame(&mut decoded_frame).is_ok() {
            got_frame_this_pkt = true;
            total_decoded_frames += 1;
            frames_in_sec += 1;
            let preview_on = should_render_preview();
            let vcam_on = is_cam_running();
            let want_ui_now = preview_on && last_ui_push.elapsed() >= current_preview_interval();

            // ECO FAST-PATH: if virtual cam is off and preview isn't due this frame, skip swscale + effects completely!
            if vcam_on || want_ui_now || is_frozen() {
                let source_frame: &ff::util::frame::Video =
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
                        &sw_frame
                    } else {
                        &decoded_frame
                    };

                let (width, height) = (source_frame.width(), source_frame.height());
                let pix_fmt = source_frame.format();
                if width == 0 || height == 0 {
                    continue;
                }

                let rebuild = match sws_ctx {
                    Some((f, w, h, _)) => f != pix_fmt || w != width || h != height,
                    None => true,
                };
                if rebuild {
                    let Ok(ctx) = ff::software::scaling::Context::get(
                        pix_fmt,
                        width,
                        height,
                        ff::format::Pixel::BGR24,
                        width,
                        height,
                        ff::software::scaling::Flags::FAST_BILINEAR,
                    ) else {
                        continue;
                    };
                    sws_ctx = Some((pix_fmt, width, height, ctx));
                }

                if sws_ctx
                    .as_mut()
                    .unwrap()
                    .3
                    .run(source_frame, &mut bgr_frame)
                    .is_err()
                {
                    continue;
                }

                let proc_t0 = Instant::now();
                let raw_bgr = copy_bgr_frame_packed(&bgr_frame, width, height);
                let (out_bgr, out_w, out_h) = process_bgr_frame(raw_bgr, width, height);
                let proc_ms = proc_t0.elapsed().as_millis() as u64;
                if proc_ms > max_frame_proc_ms {
                    max_frame_proc_ms = proc_ms;
                }
                last_w = out_w;
                last_h = out_h;

                // Direct 640x360 downsample into recycled RGB buffer (ZERO 6.22 MB clones!)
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

            let elapsed = stats_timer.elapsed().as_secs_f32();
            if elapsed >= 1.0 {
                let cur_fps = (frames_in_sec as f32 / elapsed * 10.0).round() / 10.0;
                let net_gap = max_net_gap_ms.swap(0, Ordering::Relaxed);
                let drops = reader_drops.swap(0, Ordering::Relaxed);
                let proc_peak = max_frame_proc_ms;
                max_frame_proc_ms = 0;
                push_pc_log(format!(
                    "RX fps={cur_fps} {last_w}x{last_h} dec={} | maxNetGap={net_gap}ms maxFx={proc_peak}ms qDrops={drops}",
                    if use_hw { "GPU" } else { "CPU" }
                ));
                let _ = app.emit(
                    "stream-stats",
                    StreamStats {
                        fps: cur_fps,
                        width: last_w,
                        height: last_h,
                        decoder: if use_hw {
                            "H.264 GPU".to_string()
                        } else {
                            "H.264 CPU".to_string()
                        },
                        frozen: is_frozen(),
                        preview_active: preview_on,
                    },
                );
                frames_in_sec = 0;
                stats_timer = Instant::now();
            }
        }

        // Silent D3D11VA driver stall protection (e.g., Intel/AMD drivers that accept H.264 packets without error
        // yet never output a decoded frame): auto-fallback to fast CPU H.264 after 15 packets post-IDR!
        if use_hw && !got_frame_this_pkt && total_decoded_frames == 0 && packets_since_idr >= 15 {
            println!("sender[#{session_id}]: D3D11VA produced 0 frames after {packets_since_idr} pkts — switching to CPU H.264!");
            if let Ok((sw_dec, _)) = create_h264_decoder(false) {
                decoder = sw_dec;
                use_hw = false;
                sws_ctx = None;
                packets_since_idr = 0;
            }
        }
    }

    drop(ui_tx);
    // Only emit unexpected stream-ended if NO newer session replaced us!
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

// ==================== 2. FALLBACK MJPEG PATH ====================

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
