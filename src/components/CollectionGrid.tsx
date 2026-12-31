import { useCallback, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import { cn } from "../lib/cn";
import type { CollectionButton } from "../lib/collections";
import { useDismiss } from "../lib/useDismiss";

const SLOTS = 10;
const COLUMNS = 5;
const CELL = "w-6 min-[1280px]:w-8 h-3.5";

// The header's collections: a 2×5 grid as tall as a button. Outline = empty
// slot, dim = out of view, bright = in view, in the collection's own colour if
// ndisc gave it one; an amber outline = its folder isn't there. Click one to show only it; click
// it again for all. The name shows below on hover, drawn here because the
// system tooltip was not appearing on macOS. Past ten, the first slot becomes a chevron
// that drops the rest in rows below, until it or a collection is clicked.
export function CollectionGrid({
  buttons,
  value,
  onChange,
}: {
  buttons: CollectionButton[];
  /** The chosen button's key; "" for everything. */
  value: string;
  onChange: (key: string) => void;
}) {
  const [opened, setOpened] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const [hovered, setHovered] = useState<string | null>(null);
  const close = useCallback(() => setOpened(false), []);

  const overflow = buttons.length > SLOTS;
  const shown = overflow ? buttons.slice(0, SLOTS - 1) : buttons;
  const rest = overflow ? buttons.slice(SLOTS - 1) : [];
  const open = opened && overflow;
  const chosenBelow = rest.find((b) => b.key === value);
  useDismiss(open, wrapRef, close);
  const tip = buttons.find((b) => b.key === hovered);

  const cell = (b: CollectionButton) => {
    const selected = value === b.key;
    return (
      <button
        key={b.key}
        type="button"
        onClick={() => {
          onChange(selected ? "" : b.key);
          close();
        }}
        aria-pressed={selected}
        aria-label={`Collection ${b.name}`}
        onPointerEnter={() => setHovered(b.key)}
        onPointerLeave={() => setHovered(null)}
        onFocus={(e) => e.currentTarget.matches(":focus-visible") && setHovered(b.key)}
        onBlur={() => setHovered(null)}
        className={cn(
          CELL,
          "transition",
          // An outline, not a fill: a collection may itself be amber.
          !b.exists
            ? "border-2 border-warn/70 hover:border-warn"
            : b.color
              ? !value || selected
                ? "hover:opacity-80"
                : "opacity-35 hover:opacity-60"
              : !value || selected
                ? "bg-fg hover:bg-fg/80"
                : "bg-fg/25 hover:bg-fg/50",
        )}
        style={b.exists && b.color ? { backgroundColor: b.color } : undefined}
      />
    );
  };
  const blanks = (n: number) =>
    Array.from({ length: n }, (_, i) => (
      <span key={`empty-${i}`} className={cn(CELL, "border border-surfaceHover")} aria-hidden="true" />
    ));

  return (
    <div ref={wrapRef} className="relative" role="group" aria-label="Collections">
      <div className="grid grid-rows-2 grid-flow-col gap-1">
        {overflow && (
          <button
            type="button"
            onClick={() => setOpened(!open)}
            aria-expanded={open}
            aria-label="More collections"
            title={
              open
                ? "Hide the other collections"
                : `${rest.length} more collections${chosenBelow ? `\nShowing ${chosenBelow.name}` : ""}`
            }
            className={cn(
              CELL,
              "flex items-center justify-center transition-colors",
              // Bright while the chosen collection is one of those below.
              chosenBelow
                ? "bg-fg text-bg hover:bg-fg/80"
                : "bg-surface text-fg hover:bg-surfaceHover",
            )}
          >
            <ChevronDown size={12} className={cn("transition-transform", open && "rotate-180")} />
          </button>
        )}
        {shown.map(cell)}
        {blanks(overflow ? 0 : SLOTS - shown.length)}
      </div>
      <div className="absolute -left-2 top-full z-40 w-max flex flex-col items-start pointer-events-none">
        {open && (
          <div className="grid grid-cols-5 gap-1 px-2 pt-1 pb-2 rounded-b-lg bg-panel shadow-xl pointer-events-auto">
            {rest.map(cell)}
            {blanks((COLUMNS - (rest.length % COLUMNS)) % COLUMNS)}
          </div>
        )}
        {tip && (
          <div
            role="tooltip"
            className="mt-2 max-w-[24rem] px-2.5 py-1.5 rounded border border-surface/70 bg-panel shadow-xl
                       text-xs text-fg whitespace-pre-line break-words"
          >
            {tip.title}
            {!tip.exists && (
              <span className="block text-warn">
                Not found or not readable: a drive not mounted, or the app not allowed to read it?
              </span>
            )}
            {value === tip.key && <span className="block text-muted">Click to show every collection</span>}
          </div>
        )}
      </div>
    </div>
  );
}
