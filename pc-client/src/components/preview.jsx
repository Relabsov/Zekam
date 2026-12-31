import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import FreeTransformBox from "./FreeTransformBox";

export default function Preview({
  isConnected,
  previewEnabled,
  onEnablePreview,
  stats,
  isFrozen,
  vcActive,
  vcamName,
  onWheelZoom,
  transformOverlay, // null | { imageUrl, box, label, ghost, onChange, onDone }
  t,
}) {
  const videoRef = useRef(null);

  useEffect(() => {
    let cancelled = false;
    let unlisten;
    let busy = false;
    let latestPayload = null;

    const renderFrame = (b64) => {
      const img = videoRef.current;
      if (cancelled || !img || !isConnected || !previewEnabled) return;
      busy = true;
      img.src = `data:image/jpeg;base64,${b64}`;
      const done = () => {
        busy = false;
        if (!cancelled && latestPayload) {
          const next = latestPayload;
          latestPayload = null;
          renderFrame(next);
        }
      };
      if (typeof img.decode === "function") {
        img.decode().then(done, done);
      } else {
        done();
      }
    };

    const setupListener = async () => {
      const fn = await listen("frame-update", (event) => {
        if (cancelled || !isConnected || !previewEnabled) return;
        if (busy) {
          latestPayload = event.payload;
        } else {
          renderFrame(event.payload);
        }
      });
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    };

    if (isConnected && previewEnabled) {
      setupListener();
    } else if (videoRef.current && !isConnected) {
      videoRef.current.src = "";
    }

    return () => {
      cancelled = true;
      latestPayload = null;
      if (unlisten) unlisten();
    };
  }, [isConnected, previewEnabled]);

  if (!isConnected) return null;

  return (
    <div
      onWheel={onWheelZoom}
      className="relative w-full h-full flex items-center justify-center overflow-hidden rounded-[32px] bg-[#141a12] border border-[#b7f397]/10"
    >
      {/* Clean Minimal Status Pills */}
      <div className="absolute top-4 left-4 right-4 flex items-center justify-between pointer-events-none z-20 gap-2">
        <div className="flex items-center gap-2 bg-[#10140f]/82 backdrop-blur-md px-3.5 py-1.5 rounded-full text-xs font-semibold text-[#ecf2e8] border border-[#b7f397]/12">
          <span className="w-2 h-2 rounded-full bg-[#b7f397]"></span>
          <span>{stats?.fps ? `${Math.round(stats.fps)} FPS` : (t?.liveBadge || "В эфире")}</span>
          {stats?.width > 0 && (
            <span className="text-[#95a38f] font-normal">
              {stats.width}×{stats.height}
            </span>
          )}
        </div>

        <div className="flex items-center gap-2">
          {isFrozen && (
            <div className="bg-[#ffdf9e] text-[#3e2e00] px-3.5 py-1.5 rounded-full text-xs font-bold shadow-md">
              {t?.frozenBadge || "Стоп-кадр"}
            </div>
          )}
          {vcActive && (
            <div className="bg-[#b7f397] text-[#0e2d04] px-3.5 py-1.5 rounded-full text-xs font-bold shadow-md">
              ● {vcamName}
            </div>
          )}
        </div>
      </div>

      {previewEnabled ? (
        <div className="relative h-full max-w-full aspect-video flex items-center justify-center">
          <img
            ref={videoRef}
            id="videoStream"
            decoding="async"
            className="w-full h-full object-contain select-none"
            alt="Zekam"
          />
          {transformOverlay && <FreeTransformBox {...transformOverlay} t={t} />}
        </div>
      ) : (
        <div className="max-w-xs p-7 rounded-[28px] bg-[#1b2219] text-center space-y-4">
          <div className="w-11 h-11 mx-auto rounded-full bg-[#273323] flex items-center justify-center text-base text-[#b7f397]">
            ⚡
          </div>
          <div>
            <h3 className="text-sm font-bold text-[#ecf2e8]">{t?.previewHiddenTitle || "Превью скрыто"}</h3>
            <p className="text-xs text-[#95a38f] mt-1">
              {t?.previewHiddenDesc || "Поток идёт напрямую в камеру."}
            </p>
          </div>
          <button
            onClick={onEnablePreview}
            className="px-5 py-2 bg-[#b7f397] hover:brightness-105 text-[#0e2d04] text-xs font-bold rounded-full transition-all cursor-pointer"
          >
            {t?.showBtn || "Показать"}
          </button>
        </div>
      )}
    </div>
  );
}
