import { useEffect, useRef, useState } from "react";
import { SlidersHorizontal } from "lucide-react";
import { cn } from "../lib/cn";

/** How the sound picture on the progress bar is drawn: the user's taste. */
export interface PictureLook {
  grey: boolean;
  /** 0 to 1; 1 is the picture as it is made. */
  brightness: number;
}

const KEY = "nplay.picture";
const PLAIN: PictureLook = { grey: false, brightness: 1 };
const DIMMEST = 0.2;

function load(): PictureLook {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const b = typeof v.brightness === "number" ? v.brightness : 1;
    return { grey: v.grey === true, brightness: Math.max(DIMMEST, Math.min(1, b)) };
  } catch {
    return PLAIN;
  }
}

export function usePictureLook(): [PictureLook, (l: PictureLook) => void] {
  const [look, setLook] = useState(load);
  return [
    look,
    (l) => {
      setLook(l);
      localStorage.setItem(KEY, JSON.stringify(l));
    },
  ];
}

// A button by the volume that opens the picture's settings above it.
export function PictureSettings({ look, onChange }: { look: PictureLook; onChange: (l: PictureLook) => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("pointerdown", away);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("pointerdown", away);
      window.removeEventListener("keydown", esc);
    };
  }, [open]);
  return (
    <div ref={ref} className="relative shrink-0">
      <button
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-label="Waveform look"
        title="Waveform colour and brightness"
        className={cn("block p-1", open ? "text-accent" : "text-fg/55 hover:text-fg")}
      >
        <SlidersHorizontal size={15} />
      </button>
      {open && (
        <div className="absolute bottom-full right-0 mb-3 z-30 w-48 p-3 flex flex-col gap-3 bg-surface border border-surfaceHover shadow-lg text-xs">
          <div className="flex" role="group" aria-label="Waveform colour">
            {[false, true].map((grey) => (
              <button
                key={String(grey)}
                onClick={() => onChange({ ...look, grey })}
                aria-pressed={look.grey === grey}
                className={cn(
                  "flex-1 py-1",
                  look.grey === grey ? "bg-accent/20 text-accent" : "bg-surfaceHover text-muted hover:text-fg",
                )}
              >
                {grey ? "Grey" : "Colour"}
              </button>
            ))}
          </div>
          <label className="flex flex-col gap-1.5 text-muted">
            Brightness
            <input
              type="range"
              min={DIMMEST}
              max={1}
              step={0.05}
              value={look.brightness}
              onChange={(e) => onChange({ ...look, brightness: parseFloat(e.target.value) })}
              // Give the keyboard back, or the marking keys would stop working.
              onPointerUp={(e) => e.currentTarget.blur()}
              className="w-full cursor-pointer"
              style={{ accentColor: "rgb(var(--c-accent))" }}
            />
          </label>
        </div>
      )}
    </div>
  );
}
