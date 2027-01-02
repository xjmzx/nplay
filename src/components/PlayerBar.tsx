import { useRef, useState, type ReactNode } from "react";
import { Volume2 } from "lucide-react";
import { cn } from "../lib/cn";
import { PictureSettings, usePictureLook } from "./PictureSettings";
import { SoundPicture } from "./SoundPicture";
import { formatTime } from "../lib/format";
import { PHONE, type Album, type SoundShape, type Track } from "../lib/tauri";

interface PlayerBarProps {
  track: Track | null;
  album: Album | null;
  currentTime: number;
  duration: number;
  volume: number;
  onSeek: (t: number) => void;
  onVolume: (v: number) => void;
  /** Where the tracks of a mix start, in seconds: drawn as ticks. */
  marks?: number[];
  /** The sound of a mix, drawn as the bar itself; without it the bar is plain. */
  shape?: SoundShape | null;
  /** Marking a tracklist: a taller bar, with the marking lane in `laneRef`. */
  marking?: boolean;
  laneRef?: (el: HTMLElement | null) => void;
  /** Show the track chip — when the Now playing panel is off screen. */
  showTitle: boolean;
  /** Controls at the far right (the stage overlay toggles). */
  right?: ReactNode;
}

// Transport lives in the header; the bottom bar is one row: the track chip
// (only when Now playing is off screen), seek with its time readouts, volume,
// and the stage overlay toggles. In a narrow window the seek
// has a row of its own below; on a phone the transport is here, under it.
export function PlayerBar({
  track,
  album,
  currentTime,
  duration,
  volume,
  marks = [],
  shape = null,
  marking = false,
  laneRef,
  onSeek,
  onVolume,
  showTitle,
  right,
}: PlayerBarProps) {
  const [look, setLook] = usePictureLook();
  // Drag-scrub the progress bar. While dragging we track the scrubbed time
  // locally (so the fill/thumb follow the pointer live) and only commit the
  // real seek on release — avoids hammering the decoder with a seek per
  // pointer-move. A plain click is a down+up in place, so it still seeks.
  const barRef = useRef<HTMLDivElement>(null);
  const [scrub, setScrub] = useState<number | null>(null);
  // How far from the position the playhead was taken hold of, in pixels, so it
  // does not jump to the pointer; null when the press was elsewhere on the bar.
  const grabbed = useRef<{ off: number; x: number; moved: boolean } | null>(null);
  const seekable = !!track && duration > 0 && isFinite(duration);
  const hasTrack = !!track;

  function timeFromClientX(clientX: number): number {
    const el = barRef.current;
    if (!el) return 0;
    const rect = el.getBoundingClientRect();
    const frac = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    return frac * duration;
  }
  function onPointerDown(e: React.PointerEvent<HTMLDivElement>) {
    if (!seekable) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    if (grabbed.current === null) setScrub(timeFromClientX(e.clientX));
    else setScrub(currentTime);
  }
  function onPointerMove(e: React.PointerEvent<HTMLDivElement>) {
    if (scrub === null) return;
    const g = grabbed.current;
    if (g && !g.moved) {
      if (Math.abs(e.clientX - g.x) < 2) return;
      g.moved = true;
    }
    setScrub(timeFromClientX(e.clientX - (g?.off ?? 0)));
  }
  function onPointerUp(e: React.PointerEvent<HTMLDivElement>) {
    if (scrub === null) return;
    // Taken hold of and let go in place: nothing to seek to.
    if (grabbed.current?.moved !== false) onSeek(scrub);
    grabbed.current = null;
    setScrub(null);
    try {
      e.currentTarget.releasePointerCapture(e.pointerId);
    } catch {
      /* pointer already released */
    }
  }

  const shown = scrub ?? currentTime;
  const pct = duration > 0 ? (shown / duration) * 100 : 0;
  // Both readouts are as wide as the longest time this track can show, so an
  // hour-long mix fits and nothing shifts as the digits grow.
  const timeWidth = `${Math.max(4, formatTime(duration).length)}ch`;
  // The tick of the track playing: the last one at or before the position.
  const at = marks.reduce((best, t, i) => (t <= shown ? i : best), -1);

  return (
    <div className="flex items-center gap-4 px-4 min-h-14 shrink-0 bg-panel border-t border-surface/60 max-sm:flex-wrap max-sm:gap-x-2 max-sm:gap-y-0 max-sm:px-3 max-sm:py-1.5">
      {/* Now-playing chip — only while the Now playing panel is off screen
          (it already shows the track). Title · artist · label, one weight and
          size, opacity stepping the hierarchy; label truncates first, then
          artist, title last. Album.label is joined from ndisc's catalogue. */}
      {showTitle && hasTrack && (
        <div className="inline-flex items-center gap-2 min-w-0 max-w-[34%] shrink max-sm:max-w-none max-sm:flex-1 max-sm:py-2 px-3 py-1 rounded-md bg-surface text-[12px] font-medium leading-none">
          <span className="truncate min-w-0 text-fg" title={track?.title}>
            {track?.title ?? "—"}
          </span>
          {album?.artist && (
            <>
              <span className="shrink-0 text-muted/60" aria-hidden>
                ·
              </span>
              <span className="truncate min-w-0 shrink-[2] text-fg/80">{album.artist}</span>
            </>
          )}
          {album?.label && (
            <>
              <span className="shrink-0 text-muted/60" aria-hidden>
                ·
              </span>
              <span
                className="truncate min-w-0 shrink-[3] text-fg/65"
                title={`Record label — ${album.label}`}
              >
                {album.label}
              </span>
            </>
          )}
        </div>
      )}
      <div className={cn("flex-1 min-w-0 flex flex-col max-sm:basis-full", !PHONE && "max-sm:order-last")}>
        {/* Elapsed · seek · total · volume */}
        <div className="w-full flex items-center gap-3">
          <span
            className="text-xs text-fg/70 font-mono tabular-nums text-right shrink-0"
            style={{ width: timeWidth }}
          >
            {formatTime(shown)}
          </span>
          <div className={cn("flex-1 min-w-0", marking && "py-2")}>
            <div ref={laneRef} />
            <div
              ref={barRef}
              onPointerDown={onPointerDown}
              onPointerMove={onPointerMove}
              onPointerUp={onPointerUp}
              onPointerCancel={() => {
                grabbed.current = null;
                setScrub(null);
              }}
              className={cn(
                // Taller than the bar it holds, so it is easy to hit.
                "group/seek w-full flex items-center relative touch-none",
                marking ? "h-12" : shape ? "h-10" : "h-8",
                seekable ? "cursor-pointer" : "cursor-default",
              )}
              title="Click or drag to seek"
            >
              {shape ? (
                <>
                  <SoundPicture shape={shape} duration={duration} look={look} />
                  {/* What has played is dimmed, except while marking, when all
                      of it is wanted. */}
                  {!marking && (
                    <div
                      className="absolute inset-y-0 left-0 bg-panel/50 pointer-events-none"
                      style={{ width: `${pct}%` }}
                    />
                  )}
                </>
              ) : (
                <div className="w-full h-2 bg-surfaceHover">
                  <div className="h-full bg-accent" style={{ width: `${pct}%` }} />
                </div>
              )}
              {/* The outline in the panel's colour keeps a tick visible on the
                  played part, which is as bright as the tick. */}
              {duration > 0 &&
                marks.map((t, i) => (
                  <div
                    key={i}
                    data-mark={i}
                    className={cn(
                      "absolute top-1/2 w-0.5 -translate-x-1/2 -translate-y-1/2 pointer-events-none ring-1 ring-panel",
                      shape
                        ? cn("h-full", i === at ? "bg-accent" : "bg-fg/80")
                        : i === at
                          ? "h-6 bg-accent"
                          : "h-4 bg-fg/50",
                    )}
                    style={{ left: `${Math.min(100, (t / duration) * 100)}%` }}
                  />
                ))}
              {/* The playhead over a picture: a bracket open to what comes next,
                  its upright at the position, so it is no tick and hides little.
                  Its box is what you drag. */}
              {shape && (
                <div
                  data-playhead
                  onPointerDown={(e) => {
                    const at = e.currentTarget.getBoundingClientRect().left + 1;
                    grabbed.current = { off: e.clientX - at, x: e.clientX, moved: false };
                  }}
                  title="Drag to move the playhead"
                  className={cn(
                    "absolute -inset-y-0.5 w-3 -translate-x-px z-10",
                    scrub !== null ? "cursor-grabbing" : "cursor-grab",
                  )}
                  style={{ left: `${pct}%` }}
                >
                  {/* A dark edge under the light one, against any colour. */}
                  <div className="absolute -inset-px border-l-4 border-y-4 border-panel" />
                  <div className="absolute inset-0 border-l-2 border-y-2 border-fg" />
                </div>
              )}
              {seekable && !shape && (
                <div
                  className={cn(
                    "absolute top-1/2 h-4 w-4 -translate-x-1/2 -translate-y-1/2 bg-accent shadow transition-opacity",
                    scrub !== null
                      ? "opacity-100"
                      : "opacity-0 group-hover/seek:opacity-100 max-sm:opacity-100",
                  )}
                  style={{ left: `${pct}%` }}
                />
              )}
            </div>
          </div>
          <span
            className="text-xs text-fg/70 font-mono tabular-nums shrink-0"
            style={{ width: timeWidth }}
          >
            {formatTime(duration)}
          </span>
          {shape && <PictureSettings look={look} onChange={setLook} />}
          {/* A phone has its own volume buttons. */}
          {!PHONE && <Volume2 size={15} className="text-fg/55 shrink-0 ml-1" />}
          {!PHONE && <input
            type="range"
            min={0}
            max={1}
            step={0.01}
            value={volume}
            onChange={(e) => onVolume(parseFloat(e.target.value))}
            title="Volume"
            className={cn(
              "w-24 cursor-pointer shrink-0 appearance-none bg-transparent",
              // visible track
              "[&::-webkit-slider-runnable-track]:h-1.5 [&::-webkit-slider-runnable-track]:bg-surfaceHover",
              // accent thumb, centered on the thin track
              "[&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:h-3 [&::-webkit-slider-thumb]:w-3 [&::-webkit-slider-thumb]:bg-accent [&::-webkit-slider-thumb]:-mt-[3px]",
            )}
          />}
        </div>
      </div>
      {right}
    </div>
  );
}
