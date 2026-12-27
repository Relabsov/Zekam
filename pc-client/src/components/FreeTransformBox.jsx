import { useEffect, useRef } from "react";

/**
 * Photoshop-style Free Transform overlay box directly on top of the live webcam preview.
 * Supports dragging to move (x, y) and 8 handles (4 corners + 4 edges) for free width/height stretching (w, h in %).
 */
export default function FreeTransformBox({
  imageUrl,
  box, // { x, y, w, h, opacity } in percentages (x, y = center %, w, h = size %)
  label,
  ghost = false,
  onChange,
  onDone,
  t,
}) {
  const containerRef = useRef(null);
  const dragRef = useRef(null);

  useEffect(() => {
    const onMove = (e) => {
      const d = dragRef.current;
      const el = containerRef.current;
      if (!d || !el) return;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;

      const dxPct = ((e.clientX - d.startX) / rect.width) * 100;
      const dyPct = ((e.clientY - d.startY) / rect.height) * 100;
      const orig = d.orig;

      if (d.mode === "move") {
        onChange({
          x: Math.round(Math.max(0, Math.min(100, orig.x + dxPct)) * 10) / 10,
          y: Math.round(Math.max(0, Math.min(100, orig.y + dyPct)) * 10) / 10,
        });
        return;
      }

      // Compute edges from center + size
      let left = orig.x - orig.w / 2;
      let right = orig.x + orig.w / 2;
      let top = orig.y - orig.h / 2;
      let bottom = orig.y + orig.h / 2;

      if (d.mode.includes("w")) left = Math.min(right - 5, left + dxPct);
      if (d.mode.includes("e")) right = Math.max(left + 5, right + dxPct);
      if (d.mode.includes("n")) top = Math.min(bottom - 5, top + dyPct);
      if (d.mode.includes("s")) bottom = Math.max(top + 5, bottom + dyPct);

      const nw = Math.max(5, Math.min(160, right - left));
      const nh = Math.max(5, Math.min(160, bottom - top));
      const nx = (left + right) / 2;
      const ny = (top + bottom) / 2;

      onChange({
        x: Math.round(nx * 10) / 10,
        y: Math.round(ny * 10) / 10,
        w: Math.round(nw * 10) / 10,
        h: Math.round(nh * 10) / 10,
      });
    };

    const onUp = () => {
      dragRef.current = null;
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [onChange]);

  const startDrag = (mode, e) => {
    e.stopPropagation();
    e.preventDefault();
    dragRef.current = {
      mode,
      startX: e.clientX,
      startY: e.clientY,
      orig: { x: box.x, y: box.y, w: box.w, h: box.h },
    };
  };

  const leftPct = box.x - box.w / 2;
  const topPct = box.y - box.h / 2;

  const handles = [
    { id: "nw", cls: "-top-2 -left-2 cursor-nwse-resize" },
    { id: "n", cls: "-top-1.5 left-1/2 -translate-x-1/2 cursor-ns-resize w-6! h-3! rounded-full!" },
    { id: "ne", cls: "-top-2 -right-2 cursor-nesw-resize" },
    { id: "e", cls: "top-1/2 -right-1.5 -translate-y-1/2 cursor-ew-resize w-3! h-6! rounded-full!" },
    { id: "se", cls: "-bottom-2 -right-2 cursor-nwse-resize" },
    { id: "s", cls: "-bottom-1.5 left-1/2 -translate-x-1/2 cursor-ns-resize w-6! h-3! rounded-full!" },
    { id: "sw", cls: "-bottom-2 -left-2 cursor-nesw-resize" },
    { id: "w", cls: "top-1/2 -left-1.5 -translate-y-1/2 cursor-ew-resize w-3! h-6! rounded-full!" },
  ];

  return (
    <div
      ref={containerRef}
      className="absolute inset-0 z-25 pointer-events-none select-none overflow-hidden"
    >
      {/* Floating Top Toolbar for Quick Actions */}
      <div
        onClick={(e) => e.stopPropagation()}
        className="absolute top-14 left-1/2 -translate-x-1/2 flex items-center gap-1.5 px-2.5 py-1.5 rounded-full bg-[#181c16]/92 backdrop-blur-md border border-[#b7f397]/40 shadow-xl pointer-events-auto z-30"
      >
        <span className="text-[11px] font-bold text-[#b7f397] px-2">{label}</span>
        <button
          onClick={() => onChange({ x: 50, y: 50, w: 100, h: 100 })}
          className="px-2.5 py-1 rounded-full bg-[#242b20] hover:bg-[#313a2c] text-[11px] font-semibold text-white cursor-pointer"
        >
          {t?.fullScreen || "На весь экран"}
        </button>
        <button
          onClick={() => onChange({ x: 50, y: 50 })}
          className="px-2.5 py-1 rounded-full bg-[#242b20] hover:bg-[#313a2c] text-[11px] font-semibold text-white cursor-pointer"
        >
          {t?.centerBtn || "По центру"}
        </button>
        {onDone && (
          <button
            onClick={onDone}
            className="px-3 py-1 rounded-full bg-[#b7f397] text-[#0e2d04] text-[11px] font-bold cursor-pointer"
          >
            {t?.doneBtn || "Готово ✓"}
          </button>
        )}
      </div>

      {/* Interactive Free-Transform Bounding Box */}
      <div
        onPointerDown={(e) => startDrag("move", e)}
        style={{
          left: `${leftPct}%`,
          top: `${topPct}%`,
          width: `${box.w}%`,
          height: `${box.h}%`,
        }}
        className="absolute border-2 border-[#b7f397] shadow-[0_0_0_1px_rgba(0,0,0,0.65)] cursor-move pointer-events-auto"
      >
        {/* Ghost preview when positioning a SoundFX image */}
        {ghost && imageUrl && (
          <img
            src={imageUrl}
            alt="transform-preview"
            draggable={false}
            style={{ opacity: Math.min(0.72, (box.opacity ?? 100) / 100) }}
            className="w-full h-full object-fill pointer-events-none"
          />
        )}

        {/* Size readout pill */}
        <div className="absolute -bottom-6 left-1/2 -translate-x-1/2 px-2 py-0.5 rounded-full bg-[#121510]/90 text-[10px] font-bold text-[#b7f397] whitespace-nowrap pointer-events-none">
          {Math.round(box.w)}% × {Math.round(box.h)}%
        </div>

        {/* 8 Photoshop Handles (4 corners + 4 edge stretchers) */}
        {handles.map((h) => (
          <div
            key={h.id}
            onPointerDown={(e) => startDrag(h.id, e)}
            className={`absolute w-3.5 h-3.5 rounded-full bg-[#b7f397] border-2 border-[#0e2d04] shadow-md ${h.cls}`}
          />
        ))}
      </div>
    </div>
  );
}
