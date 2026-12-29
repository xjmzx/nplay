import { useCallback, useEffect, useRef, useState } from "react";
import { FolderSearch, Layers, Loader2, RefreshCw } from "lucide-react";
import { cn } from "../lib/cn";
import { useDismiss } from "../lib/useDismiss";

const HOLD_MS = 450;

// A click scans the library, as ever. Holding it (or a right-click) offers
// both kinds of refresh: the scan, and the quick one that only reads what
// ndisc shares.
export function RefreshButton({
  busy,
  title,
  className,
  onScan,
  onNdisc,
}: {
  busy: boolean;
  title: string;
  className: string;
  onScan: () => void;
  onNdisc: () => void;
}) {
  const [opened, setOpened] = useState(false);
  const open = opened && !busy;
  const wrapRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const timer = useRef<number | undefined>(undefined);
  // The release that ends a hold also clicks; that click must not scan.
  const held = useRef(false);
  const close = useCallback(() => setOpened(false), []);
  useDismiss(open, wrapRef, close);

  const cancel = () => window.clearTimeout(timer.current);
  useEffect(() => cancel, []);
  useEffect(() => {
    if (open) menuRef.current?.querySelector("button")?.focus();
  }, [open]);

  const item = "w-full flex items-start gap-2.5 px-3 py-2 text-left hover:bg-surface focus-visible:bg-surface focus:outline-none transition-colors";
  const pick = (run: () => void) => () => {
    close();
    run();
  };

  return (
    <div ref={wrapRef} className="relative inline-flex shrink-0">
      <button
        type="button"
        disabled={busy}
        onPointerDown={(e) => {
          held.current = false;
          cancel();
          if (e.button !== 0 || open) return;
          timer.current = window.setTimeout(() => {
            held.current = true;
            setOpened(true);
          }, HOLD_MS);
        }}
        onPointerUp={cancel}
        onPointerLeave={cancel}
        onPointerCancel={cancel}
        onContextMenu={(e) => {
          e.preventDefault();
          cancel();
          setOpened(true);
        }}
        onClick={() => {
          if (held.current) {
            held.current = false;
          } else if (open) {
            close();
          } else {
            onScan();
          }
        }}
        title={open ? undefined : title}
        aria-label="Scan library"
        aria-haspopup="menu"
        aria-expanded={open}
        className={className}
      >
        {busy ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />}
      </button>
      {open && (
        <div
          ref={menuRef}
          role="menu"
          aria-label="Refresh"
          className={cn(
            "absolute right-0 top-full mt-2 z-40 w-64 py-1 rounded-lg border border-surface/70",
            "bg-panel shadow-xl text-xs text-fg",
          )}
        >
          <button type="button" role="menuitem" className={item} onClick={pick(onNdisc)}>
            <Layers size={14} className="mt-0.5 shrink-0 text-muted" />
            <span>
              Update from ndisc
              <span className="block text-[11px] text-muted">Collections, labels and cover marks.</span>
            </span>
          </button>
          <button type="button" role="menuitem" className={item} onClick={pick(onScan)}>
            <FolderSearch size={14} className="mt-0.5 shrink-0 text-muted" />
            <span>
              Scan the library
              <span className="block text-[11px] text-muted">Reads the music folders, and ndisc too.</span>
            </span>
          </button>
        </div>
      )}
    </div>
  );
}
