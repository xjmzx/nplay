import { useCallback, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import { cn } from "../lib/cn";
import type { CollectionButton } from "../lib/collections";
import { useDismiss } from "../lib/useDismiss";

const SLOTS = 10;
const COLUMNS = 5;
const CELL = "w-6 min-[1280px]:w-8 h-3.5";

// The header's collections: a 2×5 grid as tall as a button. Outline = empty
// slot, dim = out of view, bright = in view. Click one to show only it; click
// it again for all. Names on hover. Past ten, the first slot becomes a chevron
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
  const close = useCallback(() => setOpened(false), []);

  const overflow = buttons.length > SLOTS;
  const shown = overflow ? buttons.slice(0, SLOTS - 1) : buttons;
  const rest = overflow ? buttons.slice(SLOTS - 1) : [];
  const open = opened && overflow;
  const chosenBelow = rest.find((b) => b.key === value);
  useDismiss(open, wrapRef, close);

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
        title={`${b.title}${
          b.exists ? "" : " (not found or not readable — a drive not mounted, or the app not allowed to read it?)"
        }${selected ? "\nClick to show every collection" : ""}`}
        className={cn(
          CELL,
          "transition-colors",
          !b.exists
            ? "bg-warn/60 hover:bg-warn"
            : !value || selected
              ? "bg-fg hover:bg-fg/80"
              : "bg-fg/25 hover:bg-fg/50",
        )}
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
      {open && (
        <div
          className="absolute -left-2 top-full z-40 grid grid-cols-5 gap-1 w-max px-2 pt-1 pb-2
                     rounded-b-lg bg-panel shadow-xl"
        >
          {rest.map(cell)}
          {blanks((COLUMNS - (rest.length % COLUMNS)) % COLUMNS)}
        </div>
      )}
    </div>
  );
}
