import { useEffect, useState } from "react";
import { ListMusic, X } from "lucide-react";
import { ownPlaylists } from "../lib/tauri";

const nameOf = (path: string) => (path.split("/").pop() ?? path).replace(/\.xspf$/i, "");

// A phone keeps its playlists in nplay's own folder (Android lets no app put
// them with the music), so they are opened and saved here by name.
export function PhonePlaylists({
  saving,
  current,
  onOpen,
  onSave,
  onClose,
}: {
  /** Saving the list on screen, rather than opening another. */
  saving: boolean;
  /** The name of the one on screen. */
  current: string | null;
  onOpen: (path: string) => void;
  onSave: (name: string) => Promise<void>;
  onClose: () => void;
}) {
  const [paths, setPaths] = useState<string[] | null>(null);
  const [name, setName] = useState(current ?? "");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    ownPlaylists().then(setPaths, (e) => setError(String(e)));
  }, []);

  const wanted = name.trim();
  const there = (paths ?? []).some((p) => nameOf(p).toLowerCase() === wanted.toLowerCase());
  const keep = () => {
    if (wanted) onSave(wanted).then(onClose, (e) => setError(String(e)));
  };

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 p-6" onClick={onClose}>
      <div
        role="dialog"
        aria-label={saving ? "Save the playlist" : "Open a playlist"}
        className="w-full max-w-md max-h-full flex flex-col bg-panel border border-surface shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-center gap-2 px-4 py-3 border-b border-surface">
          <ListMusic size={16} className="text-accent shrink-0" />
          <h2 className="text-sm font-semibold text-fg flex-1">{saving ? "Save the playlist" : "Open a playlist"}</h2>
          <button onClick={onClose} className="p-1.5 text-muted hover:text-fg" title="Close" aria-label="Close">
            <X size={14} />
          </button>
        </header>
        {saving && (
          <form
            className="flex gap-2 px-4 pt-3"
            onSubmit={(e) => {
              e.preventDefault();
              keep();
            }}
          >
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Name"
              aria-label="Playlist name"
              autoFocus
              className="flex-1 min-w-0 h-8 px-2 bg-surface text-fg text-sm placeholder:text-muted focus:outline-none focus:ring-1 focus:ring-accent/40"
            />
            <button
              type="submit"
              disabled={!wanted || paths === null}
              className="px-3 h-8 text-xs bg-accent/20 text-accent disabled:opacity-50"
            >
              {there ? "Replace" : "Save"}
            </button>
          </form>
        )}
        <div className="overflow-y-auto px-4 py-3 text-sm">
          {error && <p className="mb-2 text-xs text-alert break-words" role="alert">{error}</p>}
          {paths?.length === 0 && <p className="text-xs text-fg/60">No playlists on this phone yet.</p>}
          <ul className="divide-y divide-surface/60">
            {paths?.map((p) => (
              <li key={p}>
                <button
                  onClick={() => (saving ? setName(nameOf(p)) : onOpen(p))}
                  className="w-full py-2 text-left text-fg/90 break-words"
                >
                  {nameOf(p)}
                </button>
              </li>
            ))}
          </ul>
        </div>
      </div>
    </div>
  );
}
