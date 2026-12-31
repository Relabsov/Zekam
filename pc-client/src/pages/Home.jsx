import "../App.css";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Preview from "../components/preview";
import StudioEditor from "../components/StudioEditor";
import { detectInitialLang, getT } from "../i18n";

const STORAGE_KEY = "zekam_settings_v1";
const EFFECTS_STORAGE_KEY = "zekam_effects_v1";
const PRESETS_STORAGE_KEY = "zekam_presets_v1";

const DEFAULT_EFFECTS = {
  bg: { mode: "none", blurStrength: 55, imageDataUrl: null, x: 50, y: 50, w: 100, h: 100 },
  fg: { enabled: false, imageDataUrl: null, x: 50, y: 50, w: 35, h: 45, opacity: 100 },
  soundFxEnabled: true,
  soundTriggers: [
    { id: "tr_bip1", soundName: "бип", imageDataUrl: null, holdMs: 350, fadeMs: 1100, w: 48, h: 65, x: 50, y: 50, layer: "fg", animation: "pop" },
    { id: "tr_bip2", soundName: "бип2", imageDataUrl: null, holdMs: 350, fadeMs: 1100, w: 48, h: 65, x: 50, y: 50, layer: "fg", animation: "flash" },
    { id: "tr_bip3", soundName: "бип3", imageDataUrl: null, holdMs: 350, fadeMs: 1100, w: 48, h: 65, x: 50, y: 50, layer: "fg", animation: "shake" },
    { id: "tr_fura", soundName: "Фура", imageDataUrl: null, holdMs: 450, fadeMs: 1400, w: 56, h: 72, x: 50, y: 50, layer: "fg", animation: "drive_by" },
    { id: "tr_net", soundName: "нет", imageDataUrl: null, holdMs: 350, fadeMs: 1000, w: 48, h: 65, x: 50, y: 50, layer: "fg", animation: "slide_up" },
  ],
};

function normalizeEffects(raw) {
  if (!raw) return DEFAULT_EFFECTS;
  const fgRaw = raw.fg || {};
  const fg = {
    enabled: Boolean(fgRaw.enabled),
    imageDataUrl: fgRaw.imageDataUrl || null,
    x: Number.isFinite(fgRaw.x) ? fgRaw.x : 50,
    y: Number.isFinite(fgRaw.y) ? fgRaw.y : 50,
    w: Number.isFinite(fgRaw.w) ? fgRaw.w : (fgRaw.scale || 35),
    h: Number.isFinite(fgRaw.h) ? fgRaw.h : (fgRaw.scale || 45),
    opacity: Number.isFinite(fgRaw.opacity) ? fgRaw.opacity : 100,
  };
  const triggers = Array.isArray(raw.soundTriggers)
    ? raw.soundTriggers.map((t) => ({
        ...t,
        w: Number.isFinite(t.w) ? t.w : (t.scale || 50),
        h: Number.isFinite(t.h) ? t.h : (t.scale || 65),
        x: Number.isFinite(t.x) ? t.x : 50,
        y: Number.isFinite(t.y) ? t.y : 50,
        layer: t.layer === "bg" ? "bg" : "fg",
        animation: t.animation || "flash",
      }))
    : DEFAULT_EFFECTS.soundTriggers;
  const bgRaw = raw.bg || {};
  const bg = {
    mode: bgRaw.mode || "none",
    blurStrength: Number.isFinite(bgRaw.blurStrength) ? bgRaw.blurStrength : 55,
    imageDataUrl: bgRaw.imageDataUrl || null,
    x: Number.isFinite(bgRaw.x) ? bgRaw.x : 50,
    y: Number.isFinite(bgRaw.y) ? bgRaw.y : 50,
    w: Number.isFinite(bgRaw.w) ? bgRaw.w : 100,
    h: Number.isFinite(bgRaw.h) ? bgRaw.h : 100,
  };
  return {
    bg,
    fg,
    soundFxEnabled: raw.soundFxEnabled !== false,
    soundTriggers: triggers,
  };
}

const BUILTIN_PRESETS = [
  {
    id: "builtin_clean",
    name: "Стандарт",
    builtin: true,
    effects: { bg: { mode: "none", blurStrength: 55, imageDataUrl: null }, fg: { enabled: false, imageDataUrl: null, x: 50, y: 50, scale: 45, opacity: 100 } },
    transform: { brightness: 0, contrast: 100, saturation: 100 },
  },
  {
    id: "builtin_bokeh",
    name: "Размытие фона",
    builtin: true,
    effects: { bg: { mode: "blur", blurStrength: 62, imageDataUrl: null }, fg: { enabled: false, imageDataUrl: null, x: 50, y: 50, scale: 45, opacity: 100 } },
    transform: { brightness: 0, contrast: 100, saturation: 100 },
  },
  {
    id: "builtin_noir",
    name: "Кино Ч/Б + Боке",
    builtin: true,
    effects: { bg: { mode: "blur", blurStrength: 55, imageDataUrl: null }, fg: { enabled: false, imageDataUrl: null, x: 50, y: 50, scale: 45, opacity: 100 } },
    transform: { brightness: 0, contrast: 112, saturation: 0 },
  },
];

function loadJson(key, fallback) {
  try {
    const raw = localStorage.getItem(key);
    return raw ? JSON.parse(raw) : fallback;
  } catch {
    return fallback;
  }
}

function loadSettings() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

function saveSettings(patch) {
  try {
    const prev = loadSettings();
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...prev, ...patch }));
  } catch {}
}

function ZekamLogo({ className = "w-9 h-9" }) {
  return (
    <svg viewBox="0 0 108 108" className={className} fill="none">
      <rect x="4" y="4" width="100" height="100" rx="30" fill="#171E14" />
      <circle cx="54" cy="54" r="36" fill="#222D1E" />
      <circle cx="54" cy="54" r="31" fill="#131911" />
      <path
        d="M31.9 65.1 A25 25 0 0 1 70.9 35.6"
        stroke="#D8FAC2"
        strokeWidth="7.4"
        strokeLinecap="round"
      />
      <path
        d="M76.1 42.9 A25 25 0 0 1 37.1 72.4"
        stroke="#7AD459"
        strokeWidth="7.4"
        strokeLinecap="round"
      />
      <circle cx="54" cy="54" r="13.8" fill="#10150E" />
      <circle cx="54" cy="54" r="9.4" fill="#B7F397" />
      <circle cx="50.3" cy="50.5" r="2.8" fill="#FFFFFF" />
    </svg>
  );
}

export default function Home() {
  const saved = useRef(loadSettings()).current;
  const [lang, setLang] = useState(() => detectInitialLang(saved.lang));
  const t = getT(lang);
  const toggleLang = (next) => {
    const target = next === "en" || next === "ru" ? next : lang === "ru" ? "en" : "ru";
    setLang(target);
    saveSettings({ lang: target });
  };

  // Connection (Manual USB, Smart Wi-Fi)
  const [mode, setMode] = useState(saved.mode || "usb");
  const [wifiIp, setWifiIp] = useState(saved.wifiIp || "");
  const [savedIps, setSavedIps] = useState(saved.savedIps || []);
  const [discoveredPhones, setDiscoveredPhones] = useState([]);
  const [wifiScanning, setWifiScanning] = useState(false);
  const [ipFocused, setIpFocused] = useState(false);
  const [httpPort] = useState("8080");

  const [devices, setDevices] = useState([]);
  const [selectedDeviceId, setSelectedDeviceId] = useState("");
  const [devicesLoading, setDevicesLoading] = useState(false);

  // Local Windows Webcams (Media Foundation)
  const [localWebcams, setLocalWebcams] = useState([]);
  const [selectedWebcamId, setSelectedWebcamId] = useState(saved.selectedWebcamId || "");
  const [webcamsLoading, setWebcamsLoading] = useState(false);

  // Native GoPro USB Webcam (Hero 8-13 / Hero 12)
  const [goproDevices, setGoproDevices] = useState([]);
  const [goproIp, setGoproIp] = useState(saved.goproIp || "");
  const [goproFov, setGoproFov] = useState(saved.goproFov || "linear");
  const [goproScanning, setGoproScanning] = useState(false);
  const [goproFirewallOk, setGoproFirewallOk] = useState(true);

  // Live Hardware Benchmark
  const [benchBusy, setBenchBusy] = useState(false);
  const [benchResult, setBenchResult] = useState("");

  // Stream State
  const [isConnected, setIsConnected] = useState(false);
  const [connectBusy, setConnectBusy] = useState(false);
  const [reconnecting, setReconnecting] = useState(false);
  const [resolutionStr, setResolutionStr] = useState(saved.resolutionStr || "1920x1080");
  const [targetFps, setTargetFps] = useState(saved.targetFps || 60);
  const [stats, setStats] = useState(null);

  // Virtual Cam & Auto-Updater
  const [vc, setVc] = useState(false);
  const [vcamRegistered, setVcamRegistered] = useState(true);
  const [bdPluginInstalled, setBdPluginInstalled] = useState(false);
  const [updateInfo, setUpdateInfo] = useState(null);
  const [showUpdateModal, setShowUpdateModal] = useState(false);
  const [updateProgress, setUpdateProgress] = useState(null);
  const [vcamName, setVcamName] = useState("Zekam");
  const [vcamNameInput, setVcamNameInput] = useState("Zekam");

  // Multi-Lens & Camera Controls
  const [lenses, setLenses] = useState([]);
  const [activeLensId, setActiveLensId] = useState("main");
  const [camera, setCamera] = useState("back");
  const [isFlashOn, setFlashOn] = useState(false);
  const [zoom, setZoom] = useState({ value: 1.0, min: 0.6, max: 10.0, supported: true });
  const [exposure, setExposure] = useState({ value: 0, min: -4, max: 4, disabled: false });

  // Local Frame Transforms & Popover Sheet
  const [showMoreSheet, setShowMoreSheet] = useState(false);
  const [showStudio, setShowStudio] = useState(false);
  const [transformTarget, setTransformTarget] = useState(null);
  const [effects, setEffects] = useState(() => normalizeEffects(loadJson(EFFECTS_STORAGE_KEY, null)));
  const [presets, setPresets] = useState(() => {
    const custom = loadJson(PRESETS_STORAGE_KEY, []);
    return [...BUILTIN_PRESETS, ...(Array.isArray(custom) ? custom : [])];
  });
  const [lastDiscordSound, setLastDiscordSound] = useState("");
  const [showGuide, setShowGuide] = useState(false);
  const [guideTab, setGuideTab] = useState("usb");
  const [usbHint, setUsbHint] = useState("");
  const [isFrozen, setIsFrozen] = useState(false);
  const [previewEnabled, setPreviewEnabled] = useState(true);
  const [transform, setTransform] = useState(
    saved.transform || {
      flipH: false,
      flipV: false,
      rotation: 0,
      brightness: 0,
      contrast: 100,
      saturation: 100,
      cropFill: false,
    }
  );

  const [toast, setToast] = useState({ msg: "", err: false, show: false });

  const reconnectTimerRef = useRef(null);
  const syncTimerRef = useRef(null);
  const debounceRef = useRef(null);
  const zoomThrottleRef = useRef({ lastSent: 0, timer: null, pending: null });
  const zoomLockUntilRef = useRef(0);
  const isDraggingRef = useRef(false);
  const manualStopRef = useRef(false);
  const switchingRef = useRef(false);
  const modeRef = useRef(mode);

  const effectiveIp = mode === "usb" ? "127.0.0.1" : wifiIp.trim();
  const baseHttpUrl = `http://${effectiveIp}:${httpPort}`;

  const notify = (msg, err = false) => {
    setToast({ msg, err, show: true });
    setTimeout(() => setToast((t) => ({ ...t, show: false })), 2200);
  };

  const scanWifiNetwork = async (silent = false) => {
    setWifiScanning(true);
    try {
      const list = await invoke("scan_wifi_phones");
      if (Array.isArray(list)) {
        setDiscoveredPhones(list);
        if (list.length > 0) {
          setWifiIp((prev) => (!prev || prev === "192.168.1." ? list[0].ip : prev));
          if (!silent) notify(t.tFoundWifi(list[0].ip));
        } else if (!silent) {
          notify(t.tWifiNotFound, true);
        }
      }
    } catch {
      if (!silent) notify(t.tScanErr, true);
    } finally {
      setWifiScanning(false);
    }
  };

  const refreshLocalWebcams = async (silent = false) => {
    setWebcamsLoading(true);
    try {
      const list = await invoke("list_local_webcams");
      const arr = Array.isArray(list) ? list : [];
      setLocalWebcams(arr);
      if (arr.length > 0) {
        setSelectedWebcamId((prev) => {
          const valid = arr.some((c) => c.id === prev) ? prev : arr[0].id;
          saveSettings({ selectedWebcamId: valid });
          return valid;
        });
        if (!silent) notify(t.tFoundDevices(arr.length));
      } else if (!silent) {
        notify(t.noWebcamFound, true);
      }
    } catch (e) {
      if (!silent) notify(String(e), true);
    } finally {
      setWebcamsLoading(false);
    }
  };

  const scanGoPro = async (silent = false) => {
    setGoproScanning(true);
    try {
      const list = await invoke("discover_gopro_cameras", {
        manualIp: goproIp.trim() || null,
      });
      const arr = Array.isArray(list) ? list : [];
      setGoproDevices(arr);
      if (arr.length > 0) {
        setGoproIp(arr[0].ip);
        saveSettings({ goproIp: arr[0].ip });
        if (!silent) notify(t.goproFoundToast(arr[0].model, arr[0].ip));
      } else if (!silent) {
        notify(t.goproNotFound, true);
      }
    } catch (e) {
      if (!silent) notify(String(e), true);
    } finally {
      setGoproScanning(false);
    }
  };

  const handleAllowGoProFirewall = async () => {
    try {
      const msg = await invoke("gopro_allow_firewall");
      setGoproFirewallOk(true);
      notify(msg);
    } catch (e) {
      notify(String(e), true);
    }
  };

  useEffect(() => {
    modeRef.current = mode;
    saveSettings({ mode });
    if (mode === "wifi") {
      scanWifiNetwork(true);
    } else if (mode === "webcam") {
      refreshLocalWebcams(true);
    } else if (mode === "gopro") {
      scanGoPro(true);
      invoke("gopro_check_firewall")
        .then((ok) => setGoproFirewallOk(Boolean(ok)))
        .catch(() => {});
    }
  }, [mode]);

  useEffect(() => {
    getCurrentWindow().setTitle("Zekam");
    invoke("get_virtual_cam_name")
      .then((n) => {
        setVcamName(n);
        setVcamNameInput(n);
      })
      .catch(() => {});
    invoke("check_virtual_cam_registered")
      .then((ok) => setVcamRegistered(Boolean(ok)))
      .catch(() => {});
    invoke("check_betterdiscord_plugin")
      .then((ok) => setBdPluginInstalled(Boolean(ok)))
      .catch(() => {});
    invoke("get_discovered_phones")
      .then((list) => {
        if (Array.isArray(list) && list.length > 0) {
          setDiscoveredPhones(list);
          if (!saved.wifiIp || saved.wifiIp === "192.168.1.") {
            setWifiIp(list[0].ip);
          }
        }
      })
      .catch(() => {});
    invoke("set_hw_decode_enabled", { enabled: true }).catch(() => {});
    invoke("set_close_to_tray", { enabled: true }).catch(() => {});
    invoke("set_transform_config", { config: transform }).catch(() => {});
    invoke("set_effects_config", { config: effects }).catch(() => {});
    invoke("set_preview_fps", { fps: 30 }).catch(() => {});

    // Auto-update check on startup + every 30 minutes while running (opens Material You popup!)
    const checkUpd = () => {
      invoke("check_pc_update")
        .then((res) => {
          if (res?.available) {
            setUpdateInfo(res);
            setShowUpdateModal(true);
          }
        })
        .catch(() => {});
    };
    const updTimer = setTimeout(checkUpd, 2000);
    const updInterval = setInterval(checkUpd, 30 * 60 * 1000);
    return () => {
      clearTimeout(updTimer);
      clearInterval(updInterval);
    };
  }, []);

  useEffect(() => {
    const u1 = listen("stream-stats", (e) => setStats(e.payload));
    const u2 = listen("freeze-changed", (e) => {
      setIsFrozen(Boolean(e.payload));
      notify(e.payload ? t.tFreezeOn : t.tFreezeOff);
    });
    const u3 = listen("stream-ended", (e) => {
      const { unexpected } = e.payload || {};
      if (unexpected && !manualStopRef.current && !switchingRef.current) {
        setIsConnected(false);
        if (modeRef.current === "wifi") {
          setReconnecting(true);
          clearTimeout(reconnectTimerRef.current);
          reconnectTimerRef.current = setTimeout(() => handleConnect(true), 2000);
        }
      }
    });
    const u4 = listen("wifi-devices-updated", (e) => {
      const list = Array.isArray(e.payload) ? e.payload : [];
      setDiscoveredPhones(list);
      if (list.length > 0) {
        setWifiIp((prev) => (!prev || prev === "192.168.1." ? list[0].ip : prev));
      }
    });
    const u5 = listen("soundfx-received", (e) => {
      if (typeof e.payload === "string") setLastDiscordSound(e.payload);
    });
    const u6 = listen("zekam-remote-state", (e) => {
      const s = e.payload;
      if (!s || typeof s !== "object") return;
      if (typeof s.frozen === "boolean") setIsFrozen(s.frozen);
      if (typeof s.flipH === "boolean" || typeof s.bw === "boolean") {
        setTransform((prev) => {
          const next = {
            ...prev,
            flipH: typeof s.flipH === "boolean" ? s.flipH : prev.flipH,
            saturation: typeof s.bw === "boolean" ? (s.bw ? 0 : 100) : prev.saturation,
          };
          saveSettings({ transform: next });
          return next;
        });
      }
      if (s.bgMode || typeof s.blurStrength === "number" || typeof s.fgEnabled === "boolean") {
        setEffects((prev) => {
          const next = {
            ...prev,
            bg: {
              ...prev.bg,
              mode: s.bgMode || prev.bg.mode,
              blurStrength: typeof s.blurStrength === "number" ? s.blurStrength : prev.bg.blurStrength,
            },
            fg: {
              ...prev.fg,
              enabled: typeof s.fgEnabled === "boolean" ? s.fgEnabled : prev.fg.enabled,
            },
          };
          try {
            localStorage.setItem(EFFECTS_STORAGE_KEY, JSON.stringify(next));
          } catch {}
          return next;
        });
      }
    });
    const u7 = listen("update-progress", (e) => {
      if (typeof e.payload === "number") setUpdateProgress(e.payload);
    });
    return () => {
      u1.then((f) => f());
      u2.then((f) => f());
      u3.then((f) => f());
      u4.then((f) => f());
      u5.then((f) => f());
      u6.then((f) => f());
      u7.then((f) => f());
    };
  }, [wifiIp]);

  useEffect(() => {
    const onKey = (e) => {
      const tag = document.activeElement?.tagName;
      if (e.key === "Escape") setShowMoreSheet(false);
      if (tag === "INPUT" || tag === "SELECT") return;
      if (e.code === "KeyF" && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        toggleFreeze();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [isFrozen]);

  const fetchUrl = async (url, { timeoutMs = 4000, ...opts } = {}) => {
    const ctrl = new AbortController();
    const t = setTimeout(() => ctrl.abort(), timeoutMs);
    try {
      return await fetch(url, { ...opts, signal: ctrl.signal });
    } finally {
      clearTimeout(t);
    }
  };

  const syncFromSettingsJson = (s) => {
    if (!s) return;
    if (s.camera) setCamera(s.camera);
    if (s.active_lens_id) setActiveLensId(s.active_lens_id);
    if (typeof s.flash === "boolean") setFlashOn(s.flash);
    if (s.resolution_str) setResolutionStr(s.resolution_str);
    if (s.fps) setTargetFps(s.fps >= 50 ? 60 : 30);
    if (!isDraggingRef.current) {
      if (s.zoom !== undefined && Date.now() > zoomLockUntilRef.current) {
        setZoom((z) => ({
          ...z,
          value: Number(s.zoom),
          min: s.zoom_min !== undefined ? Number(s.zoom_min) : z.min,
          max: s.zoom_max !== undefined ? Number(s.zoom_max) : z.max,
        }));
      }
      if (s.exposure_index !== undefined) setExposure((ex) => ({ ...ex, value: s.exposure_index }));
    }
  };

  const handleConnect = async (isAutoRetry = false) => {
    // 1. Local Windows Webcam Mode (built-in / USB webcam -> Studio + Soundboard FX -> Virtual Cam)
    if (mode === "webcam") {
      const camId = selectedWebcamId || localWebcams[0]?.id || "";
      if (!camId && localWebcams.length === 0) {
        notify(t.tSelectWebcam, true);
        return;
      }
      manualStopRef.current = false;
      setConnectBusy(true);
      try {
        await invoke("start_sender", {
          source: "webcam",
          url: `${camId}|${resolutionStr}@${targetFps}`,
        });
        setIsConnected(true);
        setReconnecting(false);
      } catch (e) {
        notify(String(e), true);
      } finally {
        setConnectBusy(false);
      }
      return;
    }

    // 2. Native Open GoPro USB Webcam Mode (Hero 8-13 / Hero 12)
    if (mode === "gopro") {
      const ip = goproIp.trim() || goproDevices[0]?.ip || "";
      if (!ip) {
        notify(t.tEnterGoProIp, true);
        return;
      }
      manualStopRef.current = false;
      setConnectBusy(true);
      try {
        const msg = await invoke("gopro_start_webcam", {
          ip,
          resolution: resolutionStr,
          fov: goproFov,
        });
        await invoke("start_sender", {
          source: "gopro",
          url: `${ip}|8554`,
        });
        setIsConnected(true);
        setReconnecting(false);
        notify(msg);
      } catch (e) {
        notify(String(e), true);
      } finally {
        setConnectBusy(false);
      }
      return;
    }

    if (!effectiveIp) {
      notify(t.tEnterIp, true);
      return;
    }
    manualStopRef.current = false;
    clearTimeout(reconnectTimerRef.current);
    setConnectBusy(true);

    try {
      const [featRes, setRes] = await Promise.all([
        fetchUrl(`${baseHttpUrl}/features`, { timeoutMs: 2500 }),
        fetchUrl(`${baseHttpUrl}/settings`, { timeoutMs: 2500 }),
      ]);
      if (!featRes.ok) throw new Error(`HTTP ${featRes.status}`);
      const features = await featRes.json();
      const settings = setRes.ok ? await setRes.json() : null;

      if (Array.isArray(features.lenses)) {
        setLenses(features.lenses);
      }
      setZoom((z) => ({
        ...z,
        min: features.zoom_min !== undefined ? Number(features.zoom_min) : 0.6,
        max: features.zoom_max !== undefined ? Number(features.zoom_max) : 10.0,
        supported: features.has_zoom !== false,
      }));
      if (features.exposure_lower !== undefined && features.exposure_upper !== undefined) {
        setExposure((ex) => ({
          ...ex,
          min: features.exposure_lower,
          max: features.exposure_upper,
          disabled: features.exposure_lower === features.exposure_upper,
        }));
      }

      if (mode === "wifi" && wifiIp.trim()) {
        const ip = wifiIp.trim();
        const nextIps = [ip, ...savedIps.filter((x) => x !== ip)].slice(0, 4);
        setSavedIps(nextIps);
        saveSettings({ wifiIp: ip, savedIps: nextIps });
      }

      if (settings) syncFromSettingsJson(settings);

      await invoke("start_sender", {
        source: "h264",
        url: `http://${effectiveIp}:${httpPort}/h264`,
      });

      setIsConnected(true);
      setReconnecting(false);
      setConnectBusy(false);

      if (syncTimerRef.current) clearInterval(syncTimerRef.current);
      syncTimerRef.current = setInterval(async () => {
        if (!isDraggingRef.current && !switchingRef.current) {
          try {
            const r = await fetchUrl(`${baseHttpUrl}/settings`, { timeoutMs: 2000 });
            if (r.ok) syncFromSettingsJson(await r.json());
          } catch {}
        }
      }, 4500);
    } catch {
      setConnectBusy(false);
      if (isAutoRetry && modeRef.current === "wifi" && !manualStopRef.current) {
        reconnectTimerRef.current = setTimeout(() => handleConnect(true), 2200);
      } else {
        setReconnecting(false);
        if (!isAutoRetry) {
          notify(
            mode === "usb" ? t.tConnectUsbFail : t.tNoReply(effectiveIp),
            true
          );
        }
      }
    }
  };

  const handleDisconnect = async () => {
    manualStopRef.current = true;
    clearTimeout(reconnectTimerRef.current);
    if (syncTimerRef.current) clearInterval(syncTimerRef.current);
    setReconnecting(false);
    setIsConnected(false);
    setConnectBusy(false);
    setStats(null);
    await invoke("stop_sender").catch(() => {});
    if (mode === "gopro" && goproIp.trim()) {
      await invoke("gopro_stop_webcam", { ip: goproIp.trim() }).catch(() => {});
    }
  };

  const applyQualityChange = async ({ nextRes = resolutionStr, nextFps = targetFps }) => {
    setResolutionStr(nextRes);
    setTargetFps(nextFps);
    saveSettings({ resolutionStr: nextRes, targetFps: nextFps });

    if (vc) {
      const [w, h] = nextRes.split("x").map(Number);
      invoke("init_cam", {
        on: true,
        width: w || 1920,
        height: h || 1080,
        fps: Number(nextFps),
      }).catch(() => {});
    }

    if (!isConnected) return;

    if (mode === "webcam") {
      const camId = selectedWebcamId || localWebcams[0]?.id || "";
      switchingRef.current = true;
      try {
        await invoke("start_sender", {
          source: "webcam",
          url: `${camId}|${nextRes}@${nextFps}`,
        });
      } catch {
        notify(t.tSwitchErr, true);
      } finally {
        setTimeout(() => (switchingRef.current = false), 300);
      }
      return;
    }

    if (mode === "gopro") {
      const ip = goproIp.trim();
      if (!ip) return;
      switchingRef.current = true;
      try {
        await invoke("stop_sender").catch(() => {});
        const msg = await invoke("gopro_start_webcam", {
          ip,
          resolution: nextRes,
          fov: goproFov,
        });
        await invoke("start_sender", { source: "gopro", url: `${ip}|8554` });
        notify(msg);
      } catch (e) {
        notify(String(e), true);
      } finally {
        setTimeout(() => (switchingRef.current = false), 600);
      }
      return;
    }

    switchingRef.current = true;
    try {
      const res = await fetchUrl(
        `${baseHttpUrl}/control?resolution_str=${encodeURIComponent(nextRes)}&fps=${nextFps}`,
        { timeoutMs: 5000 }
      );
      if (res.ok) syncFromSettingsJson(await res.json());
    } catch {
      notify(t.tSwitchErr, true);
    } finally {
      setTimeout(() => (switchingRef.current = false), 250);
    }
  };

  const handleGoProFovChange = async (fov) => {
    setGoproFov(fov);
    saveSettings({ goproFov: fov });
    if (!isConnected || mode !== "gopro" || !goproIp.trim()) return;
    switchingRef.current = true;
    try {
      const ip = goproIp.trim();
      await invoke("stop_sender").catch(() => {});
      const msg = await invoke("gopro_set_fov", {
        ip,
        resolution: resolutionStr,
        fov,
      });
      await invoke("start_sender", { source: "gopro", url: `${ip}|8554` });
      notify(msg);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setTimeout(() => (switchingRef.current = false), 600);
    }
  };

  const sendLiveControl = async (query, msg = null) => {
    if (!isConnected) return;
    try {
      const r = await fetchUrl(`${baseHttpUrl}/control?${query}`);
      if (r.ok) {
        syncFromSettingsJson(await r.json());
        if (msg) notify(msg);
      }
    } catch {}
  };

  const debouncedControl = (query) => {
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => sendLiveControl(query), 60);
  };

  // Smooth leading+trailing 30ms throttle (~33 updates/sec) for buttery-smooth PC zoom without slider snapback!
  const sendSmoothZoom = (val) => {
    if (!isConnected) return;
    const rounded = Number(val.toFixed(2));
    zoomLockUntilRef.current = Date.now() + 900;

    const fire = (zVal) => {
      zoomThrottleRef.current.lastSent = Date.now();
      fetchUrl(`${baseHttpUrl}/control?zoom=${zVal}&fast=1`, { timeoutMs: 1500 }).catch(() => {});
    };

    const elapsed = Date.now() - zoomThrottleRef.current.lastSent;
    if (elapsed >= 30) {
      if (zoomThrottleRef.current.timer) {
        clearTimeout(zoomThrottleRef.current.timer);
        zoomThrottleRef.current.timer = null;
      }
      zoomThrottleRef.current.pending = null;
      fire(rounded);
    } else {
      zoomThrottleRef.current.pending = rounded;
      if (!zoomThrottleRef.current.timer) {
        zoomThrottleRef.current.timer = setTimeout(() => {
          zoomThrottleRef.current.timer = null;
          if (zoomThrottleRef.current.pending !== null) {
            const p = zoomThrottleRef.current.pending;
            zoomThrottleRef.current.pending = null;
            fire(p);
          }
        }, 30 - elapsed);
      }
    }
  };

  const handleSelectLens = async (lens) => {
    zoomLockUntilRef.current = Date.now() + 900;
    setActiveLensId(lens.id);
    setCamera(lens.facing);
    setZoom((z) => ({ ...z, value: lens.zoom }));
    await sendLiveControl(`lens_id=${encodeURIComponent(lens.id)}`);
  };

  const handleWheelZoom = (e) => {
    if (!isConnected || !zoom.supported) return;
    // Wheel zoom stays >= 1.0x so scrolling never accidentally triggers the 2s ultrawide (0.6x) lens swap!
    const sliderMin = Math.max(1.0, zoom.min);
    const base = Math.max(sliderMin, zoom.value);
    const step = base < 1.5 ? 0.06 : 0.14;
    const next = Math.max(
      sliderMin,
      Math.min(zoom.max, Number((base + (e.deltaY < 0 ? step : -step)).toFixed(2)))
    );
    setZoom((z) => ({ ...z, value: next }));
    sendSmoothZoom(next);
  };

  // Manual USB helpers (no auto-connect!)
  const refreshUsb = async () => {
    setDevicesLoading(true);
    try {
      const list = await invoke("adb_get_devices");
      setDevices(list);
      const unauth = list.find((d) => d.state === "unauthorized");
      const offline = list.find((d) => d.state === "offline");
      const ready = list.filter((d) => d.state === "device");

      if (unauth) {
        setUsbHint("unauthorized");
        notify(t.tAllowUsbToast, true);
      } else if (offline) {
        setUsbHint("offline");
        notify(t.tOfflineToast, true);
      } else if (ready.length > 0) {
        setUsbHint("");
        notify(t.tFoundDevices(ready.length));
      } else {
        setUsbHint("empty");
        notify(t.tNoUsbToast, true);
      }
    } catch {
      notify(t.tAdbErr, true);
    } finally {
      setDevicesLoading(false);
    }
  };

  const restartAdb = async () => {
    try {
      const msg = await invoke("adb_restart_server");
      notify(msg);
      await refreshUsb();
    } catch (e) {
      notify(String(e), true);
    }
  };

  const selectUsbDevice = async (id) => {
    setSelectedDeviceId(id);
    if (!id) return;
    const dev = devices.find((d) => d.id === id);
    if (!dev) return;
    if (dev.state === "unauthorized") {
      setUsbHint("unauthorized");
      notify(t.tAllowFirst, true);
      return;
    }
    if (dev.state === "offline") {
      setUsbHint("offline");
      notify(t.tOfflineRetry, true);
      return;
    }
    setDevicesLoading(true);
    try {
      const msg = await invoke("adb_connect_device", { deviceId: dev.id, deviceModel: dev.model });
      setUsbHint("");
      notify(msg);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setDevicesLoading(false);
    }
  };

  const toggleVirtualCam = async () => {
    const next = !vc;
    if (next && !vcamRegistered) {
      try {
        const regMsg = await invoke("reinstall_driver");
        setVcamRegistered(true);
        notify(regMsg);
      } catch (e) {
        notify(String(e), true);
        return;
      }
    }
    const [w, h] = resolutionStr.split("x").map(Number);
    setVc(next);
    await invoke("init_cam", {
      on: next,
      width: w || 1920,
      height: h || 1080,
      fps: Number(targetFps),
    });
    notify(next ? t.tCamStarted : t.tCamStopped);
  };

  const patchTransform = (patch) => {
    const next = { ...transform, ...patch };
    setTransform(next);
    saveSettings({ transform: next });
    invoke("set_transform_config", { config: next }).catch(() => {});
  };

  const updateEffects = (nextEffects) => {
    setEffects(nextEffects);
    try {
      localStorage.setItem(EFFECTS_STORAGE_KEY, JSON.stringify(nextEffects));
    } catch {}
    invoke("set_effects_config", { config: nextEffects }).catch(() => {});
  };

  const handleSavePreset = (name) => {
    const item = {
      id: `pre_${Date.now()}`,
      name,
      builtin: false,
      effects: { bg: effects.bg, fg: effects.fg },
      transform: { ...transform },
    };
    const nextAll = [...presets, item];
    setPresets(nextAll);
    try {
      localStorage.setItem(
        PRESETS_STORAGE_KEY,
        JSON.stringify(nextAll.filter((p) => !p.builtin))
      );
    } catch {}
    notify(t.tPresetSaved(name));
  };

  const handleApplyPreset = (preset) => {
    if (preset.effects) {
      updateEffects({
        ...effects,
        bg: { ...effects.bg, ...(preset.effects.bg || {}) },
        fg: { ...effects.fg, ...(preset.effects.fg || {}) },
      });
    }
    if (preset.transform) {
      patchTransform(preset.transform);
    }
    notify(t.tPresetApplied(preset.name));
  };

  const handleDeletePreset = (id) => {
    const nextAll = presets.filter((p) => p.id !== id);
    setPresets(nextAll);
    try {
      localStorage.setItem(
        PRESETS_STORAGE_KEY,
        JSON.stringify(nextAll.filter((p) => !p.builtin))
      );
    } catch {}
  };

  const toggleFreeze = async () => {
    const next = !isFrozen;
    setIsFrozen(next);
    await invoke("set_freeze_frame", { freeze: next });
  };

  const togglePreview = async () => {
    const next = !previewEnabled;
    setPreviewEnabled(next);
    await invoke("set_preview_enabled", { enabled: next });
  };

  const handleInstallBdPlugin = async () => {
    try {
      const msg = await invoke("install_betterdiscord_plugin");
      setBdPluginInstalled(true);
      notify(msg);
    } catch (e) {
      notify(String(e), true);
    }
  };

  const handleCheckUpdateManual = async () => {
    try {
      const res = await invoke("check_pc_update");
      if (res?.available) {
        setUpdateInfo(res);
        setShowUpdateModal(true);
      } else {
        notify(t.tUpToDate);
      }
    } catch (e) {
      notify(t.tUpdCheckErr(e), true);
    }
  };

  const handleInstallUpdate = async () => {
    if (!updateInfo || updateProgress !== null) return;
    setUpdateProgress(1);
    try {
      const msg = await invoke("install_pc_update", {
        exeUrl: updateInfo.pcExeUrl,
        pluginUrl: updateInfo.pluginUrl || null,
      });
      notify(msg);
    } catch (e) {
      setUpdateProgress(null);
      notify(String(e), true);
    }
  };

  const handleRenameCam = async () => {
    try {
      const updated = await invoke("rename_virtual_cam", { newName: vcamNameInput });
      setVcamName(updated);
      setVcamNameInput(updated);
      notify(t.tCamRenamed(updated));
    } catch (e) {
      notify(String(e), true);
    }
  };

  const backLenses = lenses.filter((l) => l.facing === "back");

  return (
    <div className="flex flex-col h-screen w-screen bg-[#10140f] text-[#ecf2e8] p-2.5 gap-2.5 select-none overflow-hidden">
      {/* ==================== 1. CLEAN PIXEL MATERIAL YOU GREEN TOP BAR ==================== */}
      <header className="flex items-center justify-between gap-3 px-4 py-2 rounded-full bg-[#171c15] border border-[#b7f397]/10 shrink-0">
        <div className="flex items-center gap-2.5 pl-0.5">
          <ZekamLogo className="w-9 h-9 shrink-0" />
          <div className="text-[16px] font-bold text-[#ecf2e8] tracking-tight">Zekam</div>
        </div>

        {/* Center Connection Strip */}
        <div className="flex items-center gap-2">
          <div className="flex p-1 rounded-full bg-[#10140f]">
            {[
              { id: "usb", label: "USB" },
              { id: "wifi", label: "Wi-Fi" },
              { id: "webcam", label: t.modeWebcam },
              { id: "gopro", label: t.modeGoPro },
            ].map((m) => (
              <button
                key={m.id}
                onClick={() => {
                  if (isConnected && mode !== m.id) handleDisconnect();
                  setMode(m.id);
                }}
                className={`px-3 py-1.5 rounded-full text-xs font-semibold transition-all cursor-pointer ${
                  mode === m.id ? "bg-[#2a3427] text-[#ecf2e8]" : "text-[#93a08d] hover:text-white"
                }`}
              >
                {m.label}
              </button>
            ))}
          </div>

          {mode === "usb" ? (
            <div className="flex items-center gap-1.5">
              <select
                value={selectedDeviceId}
                onChange={(e) => selectUsbDevice(e.target.value)}
                className="bg-[#222a20] text-xs font-medium text-[#ecf2e8] rounded-full px-4 py-2 outline-none cursor-pointer min-w-[175px]"
              >
                <option value="">
                  {devices.length ? t.choosePhone : t.refreshUsbPrompt}
                </option>
                {devices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.model}
                  </option>
                ))}
              </select>
              <button
                onClick={refreshUsb}
                disabled={devicesLoading}
                title={t.refreshUsbTitle}
                className="w-9 h-9 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-sm flex items-center justify-center transition-colors cursor-pointer"
              >
                <span className={devicesLoading ? "animate-spin inline-block" : ""}>↻</span>
              </button>
            </div>
          ) : mode === "webcam" ? (
            <div className="flex items-center gap-1.5">
              <select
                value={selectedWebcamId}
                onChange={(e) => {
                  setSelectedWebcamId(e.target.value);
                  saveSettings({ selectedWebcamId: e.target.value });
                }}
                className="bg-[#222a20] text-xs font-medium text-[#ecf2e8] rounded-full px-4 py-2 outline-none cursor-pointer min-w-[190px] max-w-[230px]"
              >
                {localWebcams.length === 0 ? (
                  <option value="">{t.noWebcamFound}</option>
                ) : (
                  localWebcams.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))
                )}
              </select>
              <button
                onClick={() => refreshLocalWebcams(false)}
                disabled={webcamsLoading}
                title={t.refreshWebcamTitle}
                className="w-9 h-9 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-sm flex items-center justify-center transition-colors cursor-pointer"
              >
                <span className={webcamsLoading ? "animate-spin inline-block" : ""}>↻</span>
              </button>
            </div>
          ) : mode === "gopro" ? (
            <div className="flex items-center gap-1.5">
              {goproDevices.length > 0 && (
                <button
                  onClick={() => {
                    setGoproIp(goproDevices[0].ip);
                    saveSettings({ goproIp: goproDevices[0].ip });
                  }}
                  title={`${goproDevices[0].model} (${goproDevices[0].ip})`}
                  className="px-3 py-1.5 rounded-full text-xs font-semibold bg-[#2d4724] text-[#d8fac2] flex items-center gap-1.5 cursor-pointer"
                >
                  <span className="w-1.5 h-1.5 rounded-full bg-[#b7f397]" />
                  <span className="max-w-[110px] truncate">{goproDevices[0].model}</span>
                  {goproDevices[0].battery !== null && goproDevices[0].battery !== undefined && (
                    <span className="text-[10px] opacity-80">{goproDevices[0].battery}%</span>
                  )}
                </button>
              )}
              <input
                type="text"
                value={goproIp}
                onChange={(e) => {
                  setGoproIp(e.target.value);
                  saveSettings({ goproIp: e.target.value });
                }}
                placeholder={t.goproIpPlaceholder}
                className="bg-[#222a20] text-xs font-semibold text-white rounded-full px-3.5 py-2 w-40 outline-none focus:ring-2 focus:ring-[#b7f397]/40"
              />
              <button
                onClick={() => scanGoPro(false)}
                disabled={goproScanning}
                title={t.scanGoProTitle}
                className="w-9 h-9 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-sm flex items-center justify-center transition-colors cursor-pointer"
              >
                <span className={goproScanning ? "animate-spin inline-block" : ""}>↻</span>
              </button>
            </div>
          ) : (
            <div className="relative flex items-center gap-1.5">
              {discoveredPhones.length > 0 && (
                <div className="flex items-center gap-1">
                  {discoveredPhones.map((ph) => (
                    <button
                      key={ph.ip}
                      onClick={() => {
                        setWifiIp(ph.ip);
                        saveSettings({ wifiIp: ph.ip });
                      }}
                      title={`${ph.name} (${ph.ip})`}
                      className={`px-3 py-1.5 rounded-full text-xs font-semibold transition-all cursor-pointer flex items-center gap-1.5 ${
                        wifiIp === ph.ip
                          ? "bg-[#2d4724] text-[#d8fac2]"
                          : "bg-[#222a20] text-[#cfd8ca] hover:text-white"
                      }`}
                    >
                      <span className="w-1.5 h-1.5 rounded-full bg-[#b7f397]"></span>
                      <span className="max-w-[110px] truncate">{ph.name}</span>
                    </button>
                  ))}
                </div>
              )}
              <input
                type="text"
                value={wifiIp}
                onFocus={() => setIpFocused(true)}
                onBlur={() => setTimeout(() => setIpFocused(false), 180)}
                onChange={(e) => {
                  setWifiIp(e.target.value);
                  saveSettings({ wifiIp: e.target.value });
                }}
                placeholder={discoveredPhones.length ? t.ipManual : t.ipSearchOrManual}
                className="bg-[#222a20] text-xs font-semibold text-white rounded-full px-4 py-2 w-36 outline-none focus:ring-2 focus:ring-[#b7f397]/40"
              />
              <button
                onClick={() => scanWifiNetwork(false)}
                disabled={wifiScanning}
                title={t.scanWifiTitle}
                className="w-9 h-9 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-sm flex items-center justify-center transition-colors cursor-pointer"
              >
                <span className={wifiScanning ? "animate-spin inline-block" : ""}>↻</span>
              </button>
              {ipFocused && savedIps.length > 0 && (
                <div className="absolute top-11 right-0 bg-[#1c231a] border border-[#b7f397]/15 rounded-2xl p-1.5 shadow-2xl z-40 flex flex-col gap-0.5 min-w-[180px]">
                  {savedIps.map((ip) => (
                    <button
                      key={ip}
                      onMouseDown={() => setWifiIp(ip)}
                      className="text-left text-xs px-3 py-1.5 rounded-xl hover:bg-[#2a3427] text-[#b7f397] cursor-pointer"
                    >
                      {ip}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}

          {isConnected || reconnecting ? (
            <button
              onClick={handleDisconnect}
              className="px-5 py-2 rounded-full text-xs font-bold bg-[#5c1d24] hover:brightness-110 text-[#ffdad8] transition-all cursor-pointer"
            >
              {t.disconnect}
            </button>
          ) : (
            <button
              onClick={() => handleConnect(false)}
              disabled={connectBusy}
              className="px-5 py-2 rounded-full text-xs font-bold bg-[#b7f397] hover:brightness-105 disabled:opacity-50 text-[#0e2d04] transition-all cursor-pointer"
            >
              {connectBusy ? "..." : t.connect}
            </button>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          {updateInfo?.available && (
            <button
              onClick={() => setShowUpdateModal(true)}
              title={updateInfo.notes || t.updateAvailablePill}
              className="px-3.5 py-2 rounded-full bg-[#b7f397] hover:brightness-105 text-[#0e2d04] text-xs font-bold transition-all cursor-pointer flex items-center gap-1.5 shadow-lg shadow-[#b7f397]/15"
            >
              <span className="w-2 h-2 rounded-full bg-[#0e2d04] animate-pulse" />
              <span>{updateProgress !== null ? t.downloadingPct(updateProgress) : t.updateAvailablePill}</span>
            </button>
          )}
          <button
            onClick={() => toggleLang()}
            title="RU / EN"
            className="px-2.5 h-9 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-[11px] font-bold text-[#b7f397] flex items-center justify-center transition-colors cursor-pointer"
          >
            {lang.toUpperCase()}
          </button>
          <button
            onClick={() => {
              setGuideTab(mode === "wifi" ? "wifi" : "usb");
              setShowGuide(true);
            }}
            title={t.helpTitle}
            className="w-9 h-9 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-xs font-bold text-[#b7f397] flex items-center justify-center transition-colors cursor-pointer"
          >
            ?
          </button>
          <button
            onClick={() => invoke("hide_to_tray")}
            title={t.toTrayTitle}
            className="px-3.5 py-2 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-xs font-semibold text-[#cfd8ca] transition-colors cursor-pointer"
          >
            {t.toTray}
          </button>
        </div>
      </header>

      {/* ==================== 2. VIDEO CANVAS ==================== */}
      <main
        onClick={() => showMoreSheet && setShowMoreSheet(false)}
        className="flex-1 min-h-0 relative flex items-center justify-center overflow-hidden"
      >
        {!isConnected ? (
          <div className="max-w-md w-full p-7 rounded-[32px] bg-[#171c15] border border-[#b7f397]/10 text-center space-y-4">
            <ZekamLogo className="w-16 h-16 mx-auto" />
            <div className="space-y-1">
              <h2 className="text-xl font-bold text-[#ecf2e8] tracking-tight">Zekam</h2>
              <p className="text-xs text-[#93a08d]">
                {mode === "usb"
                  ? t.idleUsbHint
                  : mode === "wifi"
                  ? t.idleWifiHint
                  : mode === "webcam"
                  ? t.idleWebcamHint
                  : t.idleGoProHint}
              </p>
            </div>

            {mode === "gopro" && !goproFirewallOk && (
              <div className="p-3 rounded-2xl bg-[#3e2e00]/80 border border-[#ffdf9e]/25 text-left text-xs text-[#ffdf9e] flex items-center justify-between gap-2">
                <span className="text-[11px]">{t.goproFirewallWarn}</span>
                <button
                  onClick={handleAllowGoProFirewall}
                  className="px-3 py-1.5 rounded-full bg-[#b7f397] text-[#0e2d04] text-[11px] font-bold cursor-pointer shrink-0"
                >
                  {t.goproAllowFirewallBtn}
                </button>
              </div>
            )}

            {/* Smart Contextual USB Diagnostics Banner */}
            {mode === "usb" && usbHint === "unauthorized" && (
              <div className="p-3 rounded-2xl bg-[#3e2e00]/80 border border-[#ffdf9e]/25 text-left text-xs text-[#ffdf9e] space-y-1">
                <div className="font-bold">{t.unauthTitle}</div>
                <div className="text-[11px] opacity-90">{t.unauthDesc}</div>
              </div>
            )}
            {mode === "usb" && usbHint === "empty" && (
              <div className="p-3 rounded-2xl bg-[#222a20] border border-[#b7f397]/10 text-left text-xs text-[#cfd8ca] space-y-1.5">
                <div className="font-semibold text-white">{t.usbEmptyTitle}</div>
                <div className="text-[11px] text-[#93a08d]">{t.usbEmptyDesc}</div>
                <button
                  onClick={() => {
                    setGuideTab("usb");
                    setShowGuide(true);
                  }}
                  className="mt-1 px-3 py-1 rounded-full bg-[#b7f397] text-[#0e2d04] text-[11px] font-bold cursor-pointer"
                >
                  {t.stepByStepGuide}
                </button>
              </div>
            )}
            {mode === "usb" && usbHint === "offline" && (
              <div className="p-3 rounded-2xl bg-[#5c1d24]/70 border border-[#ffdad8]/20 text-left text-xs text-[#ffdad8] flex items-center justify-between gap-2">
                <span>{t.usbOfflineMsg}</span>
                <button
                  onClick={restartAdb}
                  className="px-3 py-1 rounded-full bg-[#ffdad8] text-[#410002] text-[11px] font-bold cursor-pointer shrink-0"
                >
                  {t.restartAdb}
                </button>
              </div>
            )}

            {!vcamRegistered && (
              <div className="p-3 rounded-2xl bg-[#5c1d24]/80 border border-[#ffdad8]/25 text-left text-xs text-[#ffdad8] flex items-center justify-between gap-2">
                <span>{t.vcamNotReg}</span>
                <button
                  onClick={async () => {
                    try {
                      await invoke("reinstall_driver");
                      setVcamRegistered(true);
                      notify(t.vcamInstalledOk);
                    } catch (e) {
                      notify(String(e), true);
                    }
                  }}
                  className="px-3 py-1.5 rounded-full bg-[#b7f397] text-[#0e2d04] text-[11px] font-bold cursor-pointer shrink-0"
                >
                  {t.installBtn}
                </button>
              </div>
            )}

            <div className="flex items-center justify-center gap-2 pt-1">
              <button
                onClick={() => {
                  setGuideTab(mode === "wifi" ? "wifi" : "usb");
                  setShowGuide(true);
                }}
                className="px-4 py-2 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-xs font-semibold text-[#b7f397] transition-colors cursor-pointer"
              >
                {t.howToConnect}
              </button>
              <button
                onClick={() => {
                  setGuideTab("obs");
                  setShowGuide(true);
                }}
                className="px-4 py-2 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-xs font-semibold text-[#cfd8ca] transition-colors cursor-pointer"
              >
                Discord / OBS
              </button>
            </div>
          </div>
        ) : (
          <Preview
            isConnected={isConnected}
            previewEnabled={previewEnabled}
            onEnablePreview={togglePreview}
            stats={stats}
            isFrozen={isFrozen}
            vcActive={vc}
            vcamName={vcamName}
            onWheelZoom={handleWheelZoom}
            t={t}
            transformOverlay={
              transformTarget?.kind === "bg" && effects.bg.imageDataUrl
                ? {
                    imageUrl: effects.bg.imageDataUrl,
                    box: {
                      x: effects.bg.x ?? 50,
                      y: effects.bg.y ?? 50,
                      w: effects.bg.w ?? 100,
                      h: effects.bg.h ?? 100,
                      opacity: 100,
                    },
                    label: t.tfBgLabel,
                    ghost: false,
                    onChange: (patch) =>
                      updateEffects({ ...effects, bg: { ...effects.bg, ...patch } }),
                    onDone: () => setTransformTarget(null),
                  }
                : transformTarget?.kind === "fg" && effects.fg.imageDataUrl
                ? {
                    imageUrl: effects.fg.imageDataUrl,
                    box: {
                      x: effects.fg.x,
                      y: effects.fg.y,
                      w: effects.fg.w,
                      h: effects.fg.h,
                      opacity: effects.fg.opacity,
                    },
                    label: t.tfFgLabel,
                    ghost: !effects.fg.enabled,
                    onChange: (patch) =>
                      updateEffects({ ...effects, fg: { ...effects.fg, ...patch } }),
                    onDone: () => setTransformTarget(null),
                  }
                : transformTarget?.kind === "sound"
                ? (() => {
                    const tr = effects.soundTriggers.find((item) => item.id === transformTarget.id);
                    if (!tr || !tr.imageDataUrl) return null;
                    return {
                      imageUrl: tr.imageDataUrl,
                      box: { x: tr.x, y: tr.y, w: tr.w, h: tr.h, opacity: 85 },
                      label: t.tfSoundLabel(tr.soundName, tr.layer === "bg"),
                      ghost: true,
                      onChange: (patch) =>
                        updateEffects({
                          ...effects,
                          soundTriggers: effects.soundTriggers.map((item) =>
                            item.id === tr.id ? { ...item, ...patch } : item
                          ),
                        }),
                      onDone: () => setTransformTarget(null),
                    };
                  })()
                : null
            }
          />
        )}

        {/* Pixel Camera Floating Lens Pill Bar (Phone only) */}
        {isConnected && (mode === "usb" || mode === "wifi") && camera === "back" && backLenses.length > 0 && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="absolute bottom-4 left-1/2 -translate-x-1/2 flex items-center gap-1.5 px-2 py-1 rounded-full bg-[#10140f]/86 backdrop-blur-lg border border-[#b7f397]/14 shadow-xl z-20"
          >
            {backLenses.map((lens) => {
              const active =
                activeLensId === lens.id || Math.abs(zoom.value - lens.zoom) < 0.08;
              return (
                <button
                  key={lens.id}
                  onClick={() => handleSelectLens(lens)}
                  className={`min-w-[42px] px-2.5 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
                    active
                      ? "bg-[#b7f397] text-[#0e2d04]"
                      : "text-[#cfd8ca] hover:text-white hover:bg-white/8"
                  }`}
                >
                  {lens.label}
                </button>
              );
            })}
            <div className="w-px h-4 bg-white/15 mx-0.5" />
            <input
              type="range"
              min={Math.max(1.0, zoom.min)}
              max={zoom.max}
              step="0.02"
              value={Math.min(zoom.max, Math.max(Math.max(1.0, zoom.min), zoom.value))}
              onPointerDown={() => (isDraggingRef.current = true)}
              onPointerUp={() => (isDraggingRef.current = false)}
              onMouseDown={() => (isDraggingRef.current = true)}
              onMouseUp={() => (isDraggingRef.current = false)}
              onChange={(e) => {
                const v = parseFloat(e.target.value);
                setZoom((z) => ({ ...z, value: v }));
                sendSmoothZoom(v);
              }}
              className="w-24 m3-slider"
              title={t.smoothZoomTitle}
            />
            <span className="pr-1.5 min-w-[34px] text-right text-[11px] font-semibold text-[#b7f397]">
              {zoom.value.toFixed(1)}×
            </span>
          </div>
        )}

        {/* GoPro Floating FOV Pill Bar (Linear | Wide | Narrow | SuperView) */}
        {isConnected && mode === "gopro" && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="absolute bottom-4 left-1/2 -translate-x-1/2 flex items-center gap-1.5 px-2 py-1 rounded-full bg-[#10140f]/86 backdrop-blur-lg border border-[#b7f397]/14 shadow-xl z-20"
          >
            {[
              { id: "linear", label: t.goproFovLinear },
              { id: "wide", label: t.goproFovWide },
              { id: "narrow", label: t.goproFovNarrow },
              { id: "superview", label: t.goproFovSuperview },
            ].map((item) => (
              <button
                key={item.id}
                onClick={() => handleGoProFovChange(item.id)}
                className={`px-3 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
                  goproFov === item.id
                    ? "bg-[#b7f397] text-[#0e2d04]"
                    : "text-[#cfd8ca] hover:text-white hover:bg-white/8"
                }`}
              >
                {item.label}
              </button>
            ))}
          </div>
        )}

        {/* Studio Editor Side Drawer (BG Blur/Image, Free Transform, Presets, Discord SoundFX) */}
        <StudioEditor
          open={showStudio}
          onClose={() => setShowStudio(false)}
          effects={effects}
          onChangeEffects={updateEffects}
          presets={presets}
          onSavePreset={handleSavePreset}
          onApplyPreset={handleApplyPreset}
          onDeletePreset={handleDeletePreset}
          lastDiscordSound={lastDiscordSound}
          transformTarget={transformTarget}
          onSetTransformTarget={setTransformTarget}
          bdPluginInstalled={bdPluginInstalled}
          onInstallBdPlugin={handleInstallBdPlugin}
          notify={notify}
          t={t}
        />

        {/* Compact Popover Sheet (⚙) */}
        {showMoreSheet && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="absolute bottom-3 right-3 w-80 p-5 rounded-[28px] bg-[#1c231a]/95 backdrop-blur-xl border border-[#b7f397]/15 shadow-2xl z-30 space-y-4"
          >
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold text-[#ecf2e8]">{t.settingsTitle}</span>
              <button
                onClick={() => setShowMoreSheet(false)}
                className="w-7 h-7 rounded-full bg-[#2a3427] text-xs text-[#cfd8ca] hover:text-white cursor-pointer"
              >
                ✕
              </button>
            </div>

            {/* Smooth Zoom from 1.0× to zoom.max (10×) */}
            <div className="space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-[#cfd8ca]">{t.zoom}</span>
                <span className="font-semibold text-[#b7f397]">{zoom.value.toFixed(1)}×</span>
              </div>
              <input
                type="range"
                min={Math.max(1.0, zoom.min)}
                max={zoom.max}
                step="0.02"
                disabled={!isConnected}
                value={Math.min(zoom.max, Math.max(Math.max(1.0, zoom.min), zoom.value))}
                onPointerDown={() => (isDraggingRef.current = true)}
                onPointerUp={() => (isDraggingRef.current = false)}
                onMouseDown={() => (isDraggingRef.current = true)}
                onMouseUp={() => (isDraggingRef.current = false)}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  setZoom((z) => ({ ...z, value: v }));
                  sendSmoothZoom(v);
                }}
                className="w-full m3-slider disabled:opacity-35"
              />
            </div>

            {/* Exposure */}
            <div className="space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-[#cfd8ca]">{t.exposure}</span>
                <span className="font-semibold text-[#b7f397]">{exposure.value}</span>
              </div>
              <input
                type="range"
                min={exposure.min}
                max={exposure.max}
                disabled={!isConnected || exposure.disabled}
                value={exposure.value}
                onMouseDown={() => (isDraggingRef.current = true)}
                onMouseUp={() => (isDraggingRef.current = false)}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  setExposure((ex) => ({ ...ex, value: v }));
                  debouncedControl(`exposure_index=${v}`);
                }}
                className="w-full m3-slider disabled:opacity-35"
              />
            </div>

            {/* Quick Style & Eco Pills */}
            <div className="flex flex-wrap gap-1.5">
              <button
                onClick={() =>
                  patchTransform(
                    transform.saturation === 0
                      ? { saturation: 100, contrast: 100, brightness: 0 }
                      : { saturation: 0 }
                  )
                }
                className={`px-3 py-1.5 rounded-full text-xs font-semibold cursor-pointer ${
                  transform.saturation === 0
                    ? "bg-[#b7f397] text-[#0e2d04]"
                    : "bg-[#2a3427] text-[#cfd8ca]"
                }`}
              >
                {t.bwBtn}
              </button>
              <button
                onClick={() => patchTransform({ cropFill: !transform.cropFill })}
                className={`px-3 py-1.5 rounded-full text-xs font-semibold cursor-pointer ${
                  transform.cropFill
                    ? "bg-[#b7f397] text-[#0e2d04]"
                    : "bg-[#2a3427] text-[#cfd8ca]"
                }`}
              >
                {t.cropFillBtn}
              </button>
              <button
                onClick={togglePreview}
                className={`px-3 py-1.5 rounded-full text-xs font-semibold cursor-pointer ${
                  !previewEnabled
                    ? "bg-[#b7f397] text-[#0e2d04]"
                    : "bg-[#2a3427] text-[#cfd8ca]"
                }`}
              >
                {previewEnabled ? t.hidePreview : t.showPreview}
              </button>
            </div>

            {/* Language Switcher */}
            <div className="flex items-center justify-between pt-2 border-t border-white/8">
              <span className="text-[11px] text-[#93a08d]">{t.languageLabel}</span>
              <div className="flex p-0.5 rounded-full bg-[#10140f]">
                {["ru", "en"].map((code) => (
                  <button
                    key={code}
                    onClick={() => toggleLang(code)}
                    className={`px-2.5 py-1 rounded-full text-[11px] font-bold cursor-pointer ${
                      lang === code ? "bg-[#b7f397] text-[#0e2d04]" : "text-[#93a08d]"
                    }`}
                  >
                    {code.toUpperCase()}
                  </button>
                ))}
              </div>
            </div>

            {/* BetterDiscord Unified Plugin (1080p 60 FPS + Soundboard FX) */}
            <div className="pt-2 border-t border-white/8 space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-[11px] text-[#93a08d]">{t.bdPluginLabel}</span>
                {bdPluginInstalled && (
                  <span className="text-[10px] font-bold text-[#b7f397]">{t.installedOk}</span>
                )}
              </div>
              <button
                onClick={handleInstallBdPlugin}
                className="w-full py-2 rounded-full bg-[#2d4724] hover:brightness-110 text-[#d8fac2] text-xs font-bold transition-all cursor-pointer"
              >
                {bdPluginInstalled ? t.updateBdPlugin : t.addBdPlugin}
              </button>
              <p className="text-[10px] text-[#7f8c7a] leading-snug">{t.bdPluginNote}</p>
            </div>

            {/* Virtual Cam Name */}
            <div className="pt-2 border-t border-white/8 space-y-1.5">
              <span className="text-[11px] text-[#93a08d]">{t.camSystemName}</span>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={vcamNameInput}
                  onChange={(e) => setVcamNameInput(e.target.value)}
                  className="flex-1 bg-[#121710] rounded-full px-3.5 py-1.5 text-xs text-white outline-none"
                />
                <button
                  onClick={handleRenameCam}
                  className="px-3.5 py-1.5 rounded-full bg-[#b7f397] text-[#0e2d04] text-xs font-bold cursor-pointer"
                >
                  {t.okBtn}
                </button>
              </div>
            </div>

            {/* Auto-Update & PC Stream Diagnostics */}
            <div className="pt-1 flex flex-col gap-1.5">
              <button
                onClick={updateInfo?.available ? handleInstallUpdate : handleCheckUpdateManual}
                disabled={updateProgress !== null}
                className={`w-full py-2 rounded-full text-xs font-bold transition-all cursor-pointer ${
                  updateInfo?.available
                    ? "bg-[#b7f397] text-[#0e2d04]"
                    : "bg-[#242e20] hover:bg-[#2e3b29] text-[#d8fac2]"
                }`}
              >
                {updateProgress !== null
                  ? t.updatingPct(updateProgress)
                  : updateInfo?.available
                  ? t.installUpdateBtn
                  : t.checkUpdatesBtn}
              </button>
              <button
                disabled={benchBusy}
                onClick={async () => {
                  setBenchBusy(true);
                  try {
                    const res = await invoke("run_pc_benchmark");
                    setBenchResult(res);
                  } catch (e) {
                    notify(String(e), true);
                  } finally {
                    setBenchBusy(false);
                  }
                }}
                className="w-full py-1.5 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-[#b7f397] text-[11px] font-semibold cursor-pointer"
              >
                {benchBusy ? t.benchRunning : t.runBenchBtn}
              </button>
              {benchResult && (
                <div className="p-2.5 rounded-2xl bg-[#10150e] border border-[#b7f397]/15 text-[10px] font-mono text-[#d8fac2] leading-relaxed select-text">
                  {benchResult}
                </div>
              )}
              <button
                onClick={async () => {
                  try {
                    const txt = await invoke("get_pc_debug_log");
                    await navigator.clipboard.writeText(txt);
                    notify(t.tLogCopied);
                  } catch {
                    notify(t.tLogCopyErr, true);
                  }
                }}
                className="w-full py-1.5 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-[#93a08d] hover:text-[#ecf2e8] text-[11px] font-semibold cursor-pointer"
              >
                {t.copyPcLogBtn}
              </button>
            </div>
          </div>
        )}
      </main>

      {/* ==================== 3. FLOATING PIXEL DOCK (PURE GREEN MATERIAL YOU) ==================== */}
      <footer className="flex items-center justify-center shrink-0">
        <div className="flex items-center gap-2 px-3 py-2 rounded-full bg-[#171c15] border border-[#b7f397]/10 shadow-xl">
          <button
            onClick={toggleVirtualCam}
            className={`px-5 py-2.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
              vc
                ? "bg-[#b7f397] text-[#0e2d04]"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            {vc ? t.webcamOn : t.webcamOff}
          </button>

          <div className="w-px h-6 bg-white/8 mx-0.5" />

          <div className="flex p-1 rounded-full bg-[#10140f]">
            {[
              { key: "1280x720", label: "720p" },
              { key: "1920x1080", label: "1080p" },
            ].map((r) => (
              <button
                key={r.key}
                onClick={() => applyQualityChange({ nextRes: r.key })}
                className={`px-3 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
                  resolutionStr === r.key
                    ? "bg-[#b7f397] text-[#0e2d04]"
                    : "text-[#93a08d] hover:text-white"
                }`}
              >
                {r.label}
              </button>
            ))}
          </div>

          <div className="flex p-1 rounded-full bg-[#10140f]">
            {[60, 30].map((fpsVal) => (
              <button
                key={fpsVal}
                onClick={() => applyQualityChange({ nextFps: fpsVal })}
                className={`px-3 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
                  targetFps === fpsVal
                    ? "bg-[#2d4724] text-[#d8fac2]"
                    : "text-[#93a08d] hover:text-white"
                }`}
              >
                {fpsVal}
              </button>
            ))}
          </div>

          <div className="w-px h-6 bg-white/8 mx-0.5" />

          <button
            disabled={!isConnected}
            onClick={() => sendLiveControl("switch_camera=true")}
            title={t.switchCamTitle}
            className="w-10 h-10 rounded-full bg-[#222a20] hover:bg-[#2e382b] disabled:opacity-35 text-sm flex items-center justify-center transition-all cursor-pointer"
          >
            🔄
          </button>

          <button
            disabled={!isConnected}
            onClick={() => {
              const next = !isFlashOn;
              setFlashOn(next);
              sendLiveControl(`flash=${next}`);
            }}
            title={t.flashTitle}
            className={`w-10 h-10 rounded-full text-sm flex items-center justify-center transition-all disabled:opacity-35 cursor-pointer ${
              isFlashOn
                ? "bg-[#ffdf9e] text-[#3e2e00]"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            🔦
          </button>

          <button
            onClick={toggleFreeze}
            title={t.freezeTitle}
            className={`w-10 h-10 rounded-full text-sm flex items-center justify-center transition-all cursor-pointer ${
              isFrozen
                ? "bg-[#ffdf9e] text-[#3e2e00]"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            ❄
          </button>

          <button
            onClick={() => patchTransform({ flipH: !transform.flipH })}
            title={t.mirrorTitle}
            className={`w-10 h-10 rounded-full text-sm flex items-center justify-center transition-all cursor-pointer ${
              transform.flipH
                ? "bg-[#b7f397] text-[#0e2d04] font-bold"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            ⇄
          </button>

          <button
            onClick={() => patchTransform({ rotation: (transform.rotation + 90) % 360 })}
            title={t.rotateTitle}
            className={`w-10 h-10 rounded-full text-sm flex items-center justify-center transition-all cursor-pointer ${
              transform.rotation !== 0
                ? "bg-[#b7f397] text-[#0e2d04] font-bold"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            ↻
          </button>

          <button
            onClick={() => {
              setShowMoreSheet(false);
              setShowStudio((s) => !s);
            }}
            title={t.studioTitle}
            className={`px-3.5 h-10 rounded-full text-xs font-bold flex items-center gap-1.5 transition-all cursor-pointer ${
              showStudio || effects.bg.mode !== "none" || effects.fg.enabled
                ? "bg-[#b7f397] text-[#0e2d04]"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            <span>✨</span>
            <span>{t.studioBtn}</span>
          </button>

          <button
            onClick={() => {
              setShowStudio(false);
              setShowMoreSheet((s) => !s);
            }}
            title={t.settingsTitle}
            className={`w-10 h-10 rounded-full text-sm flex items-center justify-center transition-all cursor-pointer ${
              showMoreSheet
                ? "bg-[#b7f397] text-[#0e2d04]"
                : "bg-[#222a20] hover:bg-[#2e382b] text-[#ecf2e8]"
            }`}
          >
            ⚙
          </button>
        </div>
      </footer>

      {/* ==================== EXPRESSIVE IN-APP UPDATE MODAL ==================== */}
      {showUpdateModal && updateInfo?.available && (
        <div
          onClick={() => updateProgress === null && setShowUpdateModal(false)}
          className="fixed inset-0 bg-black/70 backdrop-blur-md z-50 flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-md rounded-[32px] bg-[#161d14] border border-[#b7f397]/25 shadow-2xl p-6 space-y-5"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-3">
                <ZekamLogo className="w-12 h-12 shrink-0" />
                <div>
                  <span className="inline-block px-2.5 py-0.5 rounded-full bg-[#24381d] text-[#b7f397] text-[10px] font-bold uppercase tracking-wider mb-1">
                    {t.newUpdateTag}
                  </span>
                  <h3 className="text-base font-bold text-[#ecf2e8] leading-tight">
                    {t.newUpdateTitle}
                  </h3>
                </div>
              </div>
              {updateProgress === null && (
                <button
                  onClick={() => setShowUpdateModal(false)}
                  className="w-8 h-8 rounded-full bg-[#242d21] hover:bg-[#303c2c] text-xs text-[#cfd8ca] cursor-pointer shrink-0"
                >
                  ✕
                </button>
              )}
            </div>

            {updateInfo.notes && (
              <div className="p-4 rounded-2xl bg-[#10150e] border border-[#b7f397]/10 space-y-1.5">
                <div className="text-[11px] font-bold text-[#b7f397]">{t.whatsNew}</div>
                <p className="text-xs text-[#d6e0d1] leading-relaxed">{updateInfo.notes}</p>
              </div>
            )}

            {updateProgress !== null ? (
              <div className="space-y-2.5">
                <div className="flex items-center justify-between text-xs font-semibold">
                  <span className="text-[#cfd8ca]">{t.downloadingAndUpdating}</span>
                  <span className="text-[#b7f397]">{updateProgress}%</span>
                </div>
                <div className="w-full h-2.5 rounded-full bg-[#222c1f] overflow-hidden">
                  <div
                    className="h-full rounded-full bg-[#b7f397] transition-all duration-200"
                    style={{ width: `${Math.max(4, updateProgress)}%` }}
                  />
                </div>
                <p className="text-[11px] text-[#93a08d] text-center">{t.willRestartSoon}</p>
              </div>
            ) : (
              <div className="flex items-center gap-2.5 pt-1">
                <button
                  onClick={() => setShowUpdateModal(false)}
                  className="px-4 py-2.5 rounded-full bg-[#222a20] hover:bg-[#2e382b] text-xs font-semibold text-[#cfd8ca] transition-colors cursor-pointer"
                >
                  {t.laterBtn}
                </button>
                <button
                  onClick={handleInstallUpdate}
                  className="flex-1 py-2.5 rounded-full bg-[#b7f397] hover:brightness-105 text-[#0e2d04] text-xs font-bold transition-all cursor-pointer shadow-lg shadow-[#b7f397]/15"
                >
                  {t.updateNowBtn}
                </button>
              </div>
            )}
          </div>
        </div>
      )}

      {/* ==================== INTERACTIVE GUIDE MODAL ==================== */}
      {showGuide && (
        <div
          onClick={() => setShowGuide(false)}
          className="fixed inset-0 bg-black/65 backdrop-blur-sm z-50 flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-lg rounded-[28px] bg-[#181e16] border border-[#b7f397]/15 shadow-2xl p-6 space-y-4"
          >
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2.5">
                <ZekamLogo className="w-8 h-8" />
                <div>
                  <h3 className="text-sm font-bold text-[#ecf2e8]">{t.guideTitle}</h3>
                  <p className="text-[11px] text-[#93a08d]">{t.guideSub}</p>
                </div>
              </div>
              <button
                onClick={() => setShowGuide(false)}
                className="w-8 h-8 rounded-full bg-[#242d21] hover:bg-[#303c2c] text-xs text-[#cfd8ca] cursor-pointer"
              >
                ✕
              </button>
            </div>

            <div className="flex p-1 rounded-full bg-[#10140f]">
              {[
                { id: "usb", label: "USB" },
                { id: "wifi", label: "Wi-Fi" },
                { id: "gopro", label: "GoPro" },
                { id: "obs", label: "Discord / OBS" },
              ].map((gt) => (
                <button
                  key={gt.id}
                  onClick={() => setGuideTab(gt.id)}
                  className={`flex-1 py-1.5 rounded-full text-xs font-semibold transition-all cursor-pointer ${
                    guideTab === gt.id
                      ? "bg-[#b7f397] text-[#0e2d04]"
                      : "text-[#93a08d] hover:text-white"
                  }`}
                >
                  {gt.label}
                </button>
              ))}
            </div>

            {guideTab === "usb" && (
              <div className="space-y-2.5 text-xs text-[#cfd8ca] leading-relaxed">
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideUsb1Title}</div>
                  <div>{t.guideUsb1Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideUsb2Title}</div>
                  <div>{t.guideUsb2Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideUsb3Title}</div>
                  <div>{t.guideUsb3Body}</div>
                </div>
                <div className="flex gap-2 pt-1">
                  <button
                    onClick={restartAdb}
                    className="px-4 py-2 rounded-full bg-[#242d21] hover:bg-[#303c2c] text-xs font-semibold text-[#b7f397] cursor-pointer"
                  >
                    {t.restartAdb}
                  </button>
                </div>
              </div>
            )}

            {guideTab === "wifi" && (
              <div className="space-y-2.5 text-xs text-[#cfd8ca] leading-relaxed">
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideWifi1Title}</div>
                  <div>{t.guideWifi1Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideWifi2Title}</div>
                  <div>{t.guideWifi2Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideWifi3Title}</div>
                  <div>{t.guideWifi3Body}</div>
                </div>
              </div>
            )}

            {guideTab === "gopro" && (
              <div className="space-y-2.5 text-xs text-[#cfd8ca] leading-relaxed">
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideGoPro1Title}</div>
                  <div>{t.guideGoPro1Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideGoPro2Title}</div>
                  <div>{t.guideGoPro2Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideGoPro3Title}</div>
                  <div>{t.guideGoPro3Body}</div>
                </div>
                <div className="flex gap-2 pt-1">
                  <button
                    onClick={handleAllowGoProFirewall}
                    className="px-4 py-2 rounded-full bg-[#b7f397] text-[#0e2d04] text-xs font-bold cursor-pointer"
                  >
                    {t.goproAllowFirewallBtn}
                  </button>
                </div>
              </div>
            )}

            {guideTab === "obs" && (
              <div className="space-y-2.5 text-xs text-[#cfd8ca] leading-relaxed">
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideObs1Title}</div>
                  <div>{t.guideObs1Body}</div>
                </div>
                <div className="p-3 rounded-2xl bg-[#121710] space-y-1">
                  <div className="font-bold text-[#ecf2e8]">{t.guideObs2Title}</div>
                  <div>{t.guideObs2Body(vcamName)}</div>
                </div>
                <div className="flex gap-2 pt-1">
                  <button
                    onClick={async () => {
                      try {
                        const msg = await invoke("reinstall_driver");
                        notify(msg);
                      } catch (e) {
                        notify(String(e), true);
                      }
                    }}
                    className="px-4 py-2 rounded-full bg-[#242d21] hover:bg-[#303c2c] text-xs font-semibold text-[#b7f397] cursor-pointer"
                  >
                    {t.reinstallDriverBtn}
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      <div
        className={`fixed bottom-20 left-1/2 -translate-x-1/2 px-5 py-2 rounded-full text-xs font-semibold shadow-2xl transition-all duration-200 pointer-events-none z-50 ${
          toast.show ? "opacity-100 translate-y-0" : "opacity-0 translate-y-4"
        } ${
          toast.err
            ? "bg-[#5c1d24] text-[#ffdad8]"
            : "bg-[#242e20] text-[#ecf2e8] border border-[#b7f397]/20"
        }`}
      >
        {toast.msg}
      </div>
    </div>
  );
}
