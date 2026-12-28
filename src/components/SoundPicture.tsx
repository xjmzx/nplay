import { useEffect, useRef } from "react";
import type { SoundShape } from "../lib/tauri";
import type { PictureLook } from "./PictureSettings";

const triple = (name: string) =>
  getComputedStyle(document.documentElement).getPropertyValue(name).trim().split(/\s+/).map(Number);

// The sound of a mix as the background of the progress bar: tall where it is
// loud, coloured by how much bass, middle and treble there is. A change of
// colour is often one track giving way to another.
export function SoundPicture({
  shape,
  duration,
  look,
}: {
  shape: SoundShape;
  duration: number;
  look: PictureLook;
}) {
  const inGrey = look.grey;
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const draw = () => {
      const scale = window.devicePixelRatio || 1;
      const w = Math.round(canvas.clientWidth * scale);
      const h = Math.round(canvas.clientHeight * scale);
      const ctx = canvas.getContext("2d");
      if (!ctx || w === 0 || h === 0) return;
      canvas.width = w;
      canvas.height = h;
      const parts = [triple("--c-sound-low"), triple("--c-sound-mid"), triple("--c-sound-high")];
      const steps = shape.bands.length / 3;
      const perPixel = duration / shape.step / w;
      const usual = [0, 1, 2].map((b) => {
        let sum = 0;
        for (let s = b; s < shape.bands.length; s += 3) sum += shape.bands[s];
        return Math.max(1, sum / steps) / 255;
      });
      for (let x = 0; x < w; x++) {
        const from = Math.floor(x * perPixel);
        if (from >= steps) break;
        const to = Math.min(steps, Math.max(from + 1, Math.floor((x + 1) * perPixel)));
        const level = [0, 0, 0];
        for (let s = from; s < to; s++) {
          for (let b = 0; b < 3; b++) level[b] += shape.bands[s * 3 + b] / 255 / (to - from);
        }
        // Loudness is the height. The colour is only the balance, against what is
        // usual for this mix, or most of it would come out near white.
        const balance = level.map((v, b) => v / usual[b]);
        const most = Math.max(...balance);
        if (most === 0) continue;
        const mix = balance.map((v) => (v / most) ** 2.5);
        const colour = [0, 1, 2].map((c) =>
          Math.min(255, Math.round(parts.reduce((sum, p, b) => sum + p[c] * mix[b], 0))),
        );
        // In grey, each colour becomes as light as the eye finds it, so a change
        // of sound still shows as a change of shade.
        const grey = Math.round(0.299 * colour[0] + 0.587 * colour[1] + 0.114 * colour[2]);
        const rgb = inGrey ? [grey, grey, grey] : colour;
        const tall = Math.max(1, Math.min(1, (level[0] + level[1] + level[2]) / 2.4) * h);
        ctx.fillStyle = `rgb(${rgb.join(",")})`;
        ctx.fillRect(x, (h - tall) / 2, 1, tall);
      }
    };
    draw();
    const seen = new ResizeObserver(draw);
    seen.observe(canvas);
    return () => seen.disconnect();
  }, [shape, duration, inGrey]);
  return (
    <canvas
      ref={ref}
      aria-hidden
      className="absolute inset-0 w-full h-full pointer-events-none"
      style={{ opacity: look.brightness }}
    />
  );
}
