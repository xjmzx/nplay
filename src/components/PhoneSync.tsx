import { useEffect, useState } from "react";
import { Smartphone, X } from "lucide-react";
import { awake, wifiClose, wifiForget, wifiWait, type WifiWaiting } from "../lib/tauri";

const SMALL = "p-1 text-muted hover:text-fg shrink-0";

/** On a phone: lets a computer in over home Wi-Fi while it is open. What is to
 *  be synced is chosen there (src-tauri/src/wifi.rs). */
export function PhoneSync({ onClose }: { onClose: () => void }) {
  const [now, setNow] = useState<WifiWaiting | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [another, setAnother] = useState(false);

  useEffect(() => {
    let over = false;
    // One after another, so that the last of them is the closing.
    let line: Promise<unknown> = awake(true).catch(() => {});
    const look = () => {
      line = line
        .then(() => (over ? null : wifiWait()))
        .then(
          (w) => {
            if (over || !w) return;
            setNow(w);
            setError(null);
          },
          (e) => !over && setError(String(e)),
        );
    };
    look();
    const t = setInterval(look, 2000);
    return () => {
      over = true;
      clearInterval(t);
      void line.then(wifiClose).then(() => awake(false)).catch(() => {});
    };
  }, []);

  const on = now?.computers.filter((c) => now.connected.includes(c.key)) ?? [];
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 p-6" onClick={onClose}>
      <div
        role="dialog"
        aria-label="Sync"
        className="w-full max-w-md max-h-full flex flex-col bg-panel border border-surface shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-center gap-2 px-4 py-3 border-b border-surface">
          <Smartphone size={16} className="text-accent shrink-0" />
          <h2 className="text-sm font-semibold text-fg flex-1">Sync</h2>
          <button onClick={onClose} className={SMALL} title="Close" aria-label="Close">
            <X size={14} />
          </button>
        </header>
        <div className="overflow-y-auto px-4 py-3 text-sm space-y-4">
          {error && <p className="text-xs text-alert break-words" role="alert">{error}</p>}
          <p role="status">
            {on.length > 0
              ? `Connected to ${on.map((c) => c.name).join(", ")}. Keep this open until it is done.`
              : now && !now.addresses.length
                ? "This phone isn't on Wi-Fi."
                : now?.computers.length
                  ? "Waiting for your computer. Open Phone in nplay there."
                  : "Open Phone in nplay on your computer, on the same Wi-Fi."}
          </p>
          {now && on.length === 0 && now.computers.length > 0 && !another && (
            <button onClick={() => setAnother(true)} className="text-xs underline text-fg/60">Pair another computer</button>
          )}
          {now && on.length === 0 && now.addresses.length > 0 && (another || !now.computers.length) && (
            <div>
              <p className="text-xs text-fg/70">Type this code there:</p>
              <p className="mt-1 font-mono text-2xl tracking-wider text-fg" aria-label="Code">{now.code}</p>
              <p className="mt-1 text-xs text-fg/60">This phone: {now.addresses.join(", ")}</p>
            </div>
          )}
          {now && now.computers.length > 0 && (
            <section>
              <h3 className="text-xs font-semibold text-fg/70">Paired</h3>
              <ul className="divide-y divide-surface/60">
                {now.computers.map((c) => (
                  <li key={c.key} className="flex items-center gap-2 py-1.5">
                    <span className="flex-1 min-w-0 truncate">{c.name}</span>
                    <button
                      onClick={() => void wifiForget(c.key).then(wifiWait).then(setNow, (e) => setError(String(e)))}
                      className={SMALL}
                      title="Forget this computer"
                      aria-label={`Forget ${c.name}`}
                    >
                      <X size={13} />
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
