# Changelog

All notable changes to **ndisc.play** (`nplay`). Unlike the publishing/consuming
siblings (ndisc / ndisc.view / glmps), nplay is a local player and **not** a
participant in the ndisc Nostr wire contract, so it tracks a single axis: this
app's own semver, below.

## 0.21.0 — 2027-01-02

### Changed

- **On a phone, the play controls are at the bottom**, under the seek bar and
  larger. The ♪ beside them opens what is playing: cover, format, and lyrics or
  tracklist. It replaces the track name, the overlay buttons and the Now playing
  panel there.
- **On a phone, the discography is a view of its own**, beside Home. Home shows
  only the music on the phone.
- The version pop-up is shorter: Receive updates, and Check GitHub. My listening
  and the starred tracks use fewer words as well.

### Removed

- On a phone: the track table, the spectrum (Android plays the sound itself, so
  it was always empty), and Show in file browser in the playlist.

## 0.20.1 — 2027-01-02

### Fixed

- Closing Sync on the phone no longer shows as an error in the Phone window, and
  a paired phone or computer is waited for without offering a new code. Pairing
  another one has a button of its own.

## 0.20.0 — 2027-01-02

### Added

- **The Phone window also works over home Wi-Fi**, with everything it does over
  the cable, and so on any computer, not only Linux. Open Sync in nplay on the
  phone (the phone button in its header) and type the code it shows here, once.
  After that, opening both windows is enough. Everything between them is
  encrypted, only a paired computer gets an answer, and only while Sync is open on
  the phone. Either side can forget the other. A connected cable is used first.

### Changed

- **Music put on the phone goes into nplay's own folder there**,
  `Android/media/uk.fizx.nplay/Music`, by cable as well: Android lets nplay itself
  manage no other. Your phone's `Music` folder is only read. nplay there shows
  both. Other players see the music too, but Android removes it if you uninstall
  nplay.

## 0.19.0 — 2027-01-02

### Added

- **The phone can keep a playlist or a collection.** Find one in the Phone window
  like a release. When it changes here, the window shows how many tracks it will
  add and remove, and Sync brings the phone in line. A track wanted twice stays
  until nobody wants it, and what you put there by hand stays until you remove it.
  A playlist that can't be found here keeps its music there. The playlist itself
  goes along with My listening.
- **Single tracks** can be put on the phone too, with their cover.

## 0.18.0 — 2027-01-02

### Added

- **Phone: put releases on an Android phone over its cable, and take them off
  again** (Linux). The phone button in the header shows what is on the phone and
  how much room is left. Find a release there, or use the phone button on its
  cover in Home. Nothing is copied or removed until you press Sync. nplay only
  removes what it put there: music you copied yourself is listed and left alone.
  A release with merged copies goes over as it is listed here. A sync that was
  stopped leaves no broken tracks, and the next one finishes it.
- **nplay on an Android phone**, built from this same code and not released yet.
  "Save for a phone" in the version pop-up writes the discography and small
  covers to one file for it, and My listening loads and saves there.
- **Sync also carries stars, tracklists, playlists and the discography** between
  this computer and nplay on an Android phone. The Phone window shows first what
  the phone has changed. Both sides are merged as My listening does, and a
  question is asked only here. The discography and its small covers go over when
  the phone's copy is older. Nothing is sent again that hasn't changed.
- nplay on the phone takes these in by itself while it is open, and scans when
  music was added or removed.

## 0.17.0 — 2027-01-02

### Changed

- **Copies you merged in ndisc are one album here.** An album bought in two
  places was listed once for each folder. Now it is listed once, with the copy
  kept in ndisc, and from the other only the tracks that one lacks. No file is
  touched, and a playlist that names a file left out still plays it. Needs
  ndisc 0.29.0. A track is left out only if the kept copy has one of the same
  title and length, or the same number and length; otherwise both are shown.

## 0.16.0 — 2027-01-01

### Added

- **My listening: take your stars, tracklists and playlists to your other
  devices**, in one file. Save and load it from the stars list in the header.
  Playlists only go along if you choose them. Loading first shows what would
  change. Times marked on two devices are joined, and where nplay can't tell
  which list is right it asks. Nothing is deleted because a file lacks it, and
  whatever is replaced is kept in nplay's data folder. A tracklist whose mix
  isn't on the device waits until it is. See `docs/my-listening.md`.

## 0.15.1 — 2027-01-01

### Changed

- **Saving a playlist offers the file it was opened from**, or last saved to, so
  it can simply be overwritten. Kept between launches. Clearing the list, or
  playing something else in its place, goes back to `nplay.xspf`. The file also
  gets its name as the playlist's title.

## 0.15.0 — 2027-01-01

### Added

- **A playlist finds its tracks by name when the path has changed**: on another
  device, after a folder was renamed, or when a file was replaced by one in
  another format. Artist, title and length must agree, or the release and track
  number where no length is known. A doubtful fit is left as missing. A playlist
  file that holds only paths is read by its folder and file names, and where the
  artist's folder is another now, the release, number and title decide.
- Saved playlist files also have the album and the track number, and name each
  track's own artist instead of the album's.

### Changed

- The playlist kept between launches has those names too. The list as it was
  before is kept beside it, once, and an older nplay can still read the new one.

## 0.14.0 — 2027-01-01

### Added

- **See the whole discography, not only what can be played here.** A dashed
  circle in the header shows the releases ndisc lists that have no music on this
  device, such as a record never ripped. They are dimmed, with a dashed edge, in
  Home and the Collection, and can't be played or queued. Off at first, and the
  button is only there when something is missing. Scans, playlists, stars and
  counts are not affected.
- **ndisc's details reach an album whose folder is somewhere else.** Labels,
  collections and cover marks were joined by the full path, which is right only
  on the computer ndisc wrote it on. With ndisc 0.27.0 or later, nplay also goes
  by the path inside the library folder, whatever that folder is called here. If
  more than one album could be meant, it leaves them alone.

## 0.13.2 — 2027-01-01

### Fixed

- **A tracklist line with a long dash is read as artist and title**, as in text
  copied from Discogs (`Speedy J – Pepper`). Only ` - ` was, so the other lines
  were never matched with the library. The files are not changed.

## 0.13.1 — 2027-01-01

### Removed

- **Editing a title or track number in the track table.** The table is now
  read-only, and a double-click on those two columns plays the track, as it
  always did on the others. Saving an edit to a FLAC also altered other tags
  (`TOTALTRACKS` became `TRACKTOTAL`, `ORGANIZATION` became `LABEL`, an `ENCODER`
  was added). In the suite, ndisc is the app that writes tags.

## 0.13.0 — 2027-01-01

### Added

- A collection's button takes the colour given to it in ndisc (0.23.0 or later),
  dimmed when it is out of view. One without a colour looks as before.

### Changed

- A collection whose folder isn't there is now an amber outline, not an amber
  button, since a collection can itself be amber.

## 0.12.0 — 2026-12-30

### Added — a playlist of videos

- **Videos** in the track table lists only videos, across every album or in the
  chosen collection.
- **Add all to playlist**, beside it, adds what the table lists, in the order
  shown. It is off while the whole library is listed.
- With Video on in the Collection list, playing or adding an album takes only
  its videos.

### Changed — one button per collection

- A library folder no longer has a button beside ndisc's collections, where the
  two were near copies of each other. It keeps one only if none of its albums
  are in a collection, or when ndisc shares no collections.
- A collection's button turns the warning colour when most of its albums are in
  a folder that isn't there, such as an ejected drive.
- nplay draws the name shown on hover itself. The system tooltip was not
  appearing on macOS.

### Fixed

- **Dead rows in the Collection list.** An artist spelled with different
  capitals on different albums made several rows, and switching collection left
  copies that wouldn't open. It is one row now, under the usual spelling.
- **Albums with accented names missing their collection, label and cover mark.**
  ndisc and nplay can hold the same folder name encoded differently, or in
  different case. Both now match.

## 0.11.0 — 2026-12-30

### Added — ndisc's collections

- Every ndisc collection with albums in the library has its own button in the
  header, after the library folders and in ndisc's order. An album can be in
  several. Hover for the name and the number of albums.
- A collection that holds exactly a folder's albums, such as Mixes and
  `music_mixes`, shares that folder's button.
- The track table's count follows the chosen collection too.
- Past ten, the first slot becomes a chevron. It shows the rest in rows below,
  until it or a collection is clicked.
- They come from ndisc's `catalogue.json`, read at launch, after a scan, and by
  the quick update below. It needs ndisc 0.20.0.

### Added — a quick update from ndisc

- Hold the refresh button, or right-click it, to choose between updating from
  ndisc (collections, labels and cover marks) and scanning the library. A click
  still scans.

### Changed — collections stand on their own in the header

- The collection buttons are now a grid of rectangles as tall as the other
  buttons, in the open space right of the transport. Each has over twice the
  area to click. They work as before.
- Search takes the room they left, and grows further in a wide window.
- The header fits on one row at the size nplay opens at, with slightly
  narrower collection buttons there.
- In a narrow window the scan progress text shortens. The scan button's tooltip
  has it in full, and the button turns the warning colour if a scan failed.

### Changed — fewer offers under a video

- A video no longer offers to add lyrics, and offers a tracklist only from 20
  minutes, for a filmed mix. A lyrics or tracklist file that is already there
  still shows.

### Removed — the Current view

It showed ndisc's feed notes, which ndisc, nview and the glmps sites all show
already, and nothing in it had to do with playing music. nplay no longer
connects to a relay.

### Fixed — Now playing after a scan

- The playing track kept its old number, so the panel could show another
  album's cover, artist and year until the track changed.
- In a queue sorted by artist or album, Next could replay the same track.

## 0.10.0 — 2026-12-29

### Added — a disc and a star for the tracks of a mix

They stand beside each track in a mix's tracklist, and beside the playing track
when the panel is collapsed.

- **A disc: it is in your library.** Hover for the release, with its label and
  catalogue number where ndisc has them. Artist and title must both match:
  another remix does not count, and nor does "untitled".
  A track on a compilation or a remix collection is found by its own artist;
  scan the library once for that. "Link & E621" is "E621 & Link", "vs" is "v",
  "Part 2" is "Pt. II", and "SKA 028 A1" is A1 on SKA028.
  A remix may be worded another way: "(X Mix)" is "(Remixed by X)".
- **A star: it is of interest.** Click to fill it, whether you have the track or
  not. A named track is starred in every mix that plays it; an unknown one
  ("ID - ID") only on that line, which it follows when lines are added or the
  mix is moved. If its line can't be told any more, no other line is starred.

The star button at the top lists every starred track and the mix it came from.
**Not in this library** leaves the ones you don't have: each goes from there by
itself once a scan finds it.

Stars are kept in nplay's library, not in the `.ndj` file, and are not
published. One you take away is kept too, marked off. Stars from an earlier
build are copied over, and the old copy is left as it was.

### Added — see the mix, and mark it on the bar

The progress bar of a mix with a tracklist is now a picture of its sound: tall
where it is loud, coloured by bass (red), middle (green) and treble (blue). A
change of colour is often one track giving way to another. It takes a few
seconds the first time, in the background, and is kept after that. It needs
ffmpeg.

While marking, a lane opens above it:

- **Click the lane** to mark the next track there. It plays from just before, so
  you hear whether it is right.
- **Drag a number** to move that track, or click it to hear it come in.
- **Track 1 at 0:00** is offered until track 1 has a time: one click, or `0`,
  confirms it.
- **The small diamonds are suggestions**, where the sound changes most. Many are
  wrong; ignore those.

`M`, `,` `.` and `U` work as before.

The button by the volume draws the picture in grey, or less bright.

### Added — skip keys

Left and right skip 5 seconds, with Shift 30.

## 0.9.0 — 2026-12-29

### Added — tracklists for DJ mixes

A mix with a tracklist next to it — `<file name>.ndj` — shows it in the
now-playing column: the current track is lit and clicking a timed one jumps to
it. "add tracklist" starts one from pasted text; tracks need no times to begin
with.

**Mark** sets the times by ear: press M as each track comes in, `,` and `.` to
move the last mark half a second, U to undo. Hold `,` or `.` (or the − and +
buttons) and it speeds up, to cover minutes in seconds. To correct one track,
click its time: the same controls then move that one. Each change is saved.
The format is in `schema/ndj-v1.md`.

Collapsed, the tracklist panel still shows the title and artist of the
track playing.

The progress bar has a tick where each timed track starts, taller for the one
playing.

### Added — covers from a separate folder

A `roots.json` source can name a `covers` folder: a mirror of its tree holding
each release's cover, for a library whose own folders have no images. An image
in the release folder still comes first, and an embedded picture last.

### Changed — a taller bottom bar

The bar is taller and easier to hit, and keeps one height whichever panels are
open.

### Fixed

- Times past an hour no longer run under the progress bar or against the volume
  icon.
- Playing an `.m4a` no longer stops all audio until nplay is reopened. ALAC
  plays too, and one bad file now fails only its own track.
- Seeking works in a FLAC that has no seek table.
- A source on a removable drive keeps its albums when the drive is missing,
  empty or unreadable. If the drive goes away during playback, nplay stops and
  says so instead of failing through the whole queue.
- A failed scan shows its error beside the scan button.

### Removed — BPM detection

nplay ran aubio over the whole of every new track, on the thread that draws the
window. A 76-minute mix froze the app for 11 seconds or more. A BPM set by hand
in nsmpl is still shown; detected ones no longer are, and aubio is no longer
needed.

## 0.8.0 — 2026-12-10

### Changed — every control in the top bar, more room for the panels

The layout gives the panels nearly all the height between the top bar and a
one-row bottom bar.

- **Theme and version:** the app name becomes `[n]`, drawn in the theme's own
  colour; it still switches theme. The version chip stays as the update
  notifier, and its pop-out now holds the music folder, the build stack and the
  database path. The status footer is gone.
- **Home is three buttons**, one per cover size. The lit one closes Home;
  medium is the default on a fresh install.
- **Panels lose their header bars.** The top bar's buttons open and close them.
- **Collections are a 2×5 pack of pills:** outline = empty slot, white = a
  collection, amber = its folder is missing. Click one to show only it, again
  for all; names on hover.
- **Scan is an icon** with the counts on hover and a thin progress line under
  the top bar. **Library health** gets its own icon, auburn while something
  unplayable is unacknowledged.

### Added — a compact view

As the window narrows, open panels drop out in order (Playlist, then Now
playing, then Collection; Home stays) and come back as it widens; your choice
of open panels is never changed. A panel button for one that has no room swaps
it in. With Now playing off screen, the bottom bar shows the track and three
toggles for a pinned card over the panels: the cover (or video), lyrics and the
spectrum. The card stays up until closed.

### Fixed

- The Collection's filter row wraps when narrow, so "Last year" is never
  clipped off the panel's edge.

## 0.7.0 — 2026-12-09

### Added — a dot per source

A release in ndisc can now have up to five sources. Home's cover marks draw one
dot per source, in order, read from `cover-marks.json` version 2. Small covers
show the first two and a "+n", as on ndisc's cover wall. A version-1 file still
draws its single dot.

## 0.6.0 — 2026-12-09

### Added — ndisc's cover marks on Home

Home's covers carry the same mark ndisc draws on its cover grids: the medium
ring (filled for physical), the source dot in the source's colour (grey for no
source, faded when the source gave only part of the digital copy) and up to
five genre dots. They read ndisc's new `cover-marks.json`, joined by folder
like the labels, and refresh whenever the library loads, without a rescan.

- **Large covers:** ring, the word, source dot; genre dots bottom-left.
- **Medium covers:** ring and source dot; smaller genre dots.
- **Small covers:** ring and source dot only, as on ndisc's cover wall.

Albums ndisc doesn't know have no mark. The video badge moves to the top-right
corner on covers that have one. The genre colours are ndisc's palette, copied
verbatim.

## 0.5.0 — 2026-12-09

### Added — more than one library folder

nplay now plays every library folder in the suite's
`~/.config/ndisc-suite/roots.json`, not only the music folder. The scan walks
the music folder and each other `type: "source"` folder (such as
`music_mixes`) into the same library, and every album remembers which folder it
came from. Without `roots.json`, nothing changes.

When there's more than one folder, the header gets a source filter
(All · music · music_mixes …) beside the search. It narrows Home, the
Collection and the table alike, and is remembered between launches.

A folder that isn't there (an unmounted drive) is skipped by the scan, and its
albums stay listed as they were rather than disappearing. Library health says
which folder is missing and doesn't count its files as gone from disk.

BPM for a track in another folder is stored under that folder's name in the
shared `bpm.json`, the same `(folder, path inside it)` key nsmpl uses.

## 0.4.0 — 2026-12-02

### Added — panel buttons in the header

Home, Collection, Playlist and Now playing each have a button in the header,
lit while the panel is open. From the table or feed view, a button goes back to
the panels with that one open. Clicking a panel's own header still closes it.
Closed panels now take no width, so the side strips are gone. The last open
panel can't be closed.

Closing Now playing hides it instead of removing it, so a playing mp4 keeps its
video player. Closing Home keeps its scroll position.

The search field is shorter. In narrower windows, the panel buttons, search and
transport move to a second row.

### Changed — Home shows every year

Home now covers the whole library, not just five release years. Covers load as
you scroll. Order is newest year first, then artist and album, with "No year"
last.

Years follow on from each other instead of each starting a new row. Each starts
with its year, its number of releases, and a faint line that ends at its last
cover on that row. ndisc's cover grids use the same year labels.

### Changed — Home covers have no captions

All three sizes show only artwork. Hover over a cover to see its album, artist
and label. Albums without artwork show their title on the tile.

## 0.3.8 — 2026-11-25

### Added — Home cover sizes

Home's header carries a three-way size toggle — large, medium and small covers
(the same icons as ndisc's Home grid). Columns still follow Home's own width, so
a smaller size fits more covers in whatever room Home has. Small covers show
only the album title; artist and label move to the tooltip. The choice persists.
Clicking the toggle changes the size only; the rest of the header bar still
collapses Home.

### Changed — Home spans five years

Home now shows five release years, counting the current one: 2022–2026 today,
2023–2027 from 1 January.

## 0.3.7 — 2026-11-24

### Added — update check on the version chip

The version chip now checks GitHub once a day for a newer published release
(`/releases/latest`, so pre-release tags never count). When one exists, a dot
appears on the chip's corner; clicking the chip opens a popover with the status,
a link to the release page, **Check now**, and a **Check daily** switch to turn
it off. Notify-only: nothing is downloaded or installed. Shared with ndisc —
`src/lib/updateCheck.ts` and `src/components/VersionChip.tsx` are vendored, only
`APP_REPO` differs.

### Changed — new icon

New icon master from the suite's icon set; the Linux raster sizes are
regenerated from it (`make icons`).

## 0.3.6 — 2026-11-12

### Changed — Home spans three years

Home now shows three release years, counting the current one: 2024–2026 today,
2025–2027 from 1 January.

## 0.3.5 — 2026-11-10

### Added — Home: recent releases as covers

A Home section now opens first in the player view: every release from the past
year as a cover grid, grouped by year, newest first. Click a cover to play the
album; the corner + adds it to the playlist, and a tile drags onto the playlist
like a Collection row. The header search narrows it too.

The window rolls with the date. Tags carry only a year, so Home shows releases
from the year twelve months back onward: 2025 and 2026 today, 2026 and 2027 from
1 January. Home is always expanded at launch; collapsing it lasts for the
session.

### Fixed — covers extracted from tags didn't show

A cover pulled out of a file's tags is cached under `~/.cache`, and the asset
scope skipped hidden folders, so those covers stayed blank (Now playing
included). The scope now allows them.

## 0.3.4 — 2026-11-05

### Changed — relay.fizx.uk removed

The fizx.uk server is gone, so the Current view's feed now reads from
`wss://relay.nfunc.xyz` alone. Nothing was persisted — the relay set is fixed
in code.

## 0.3.3 — 2026-10-04

### Added — lyrics, from a file beside the track

A track with a lyrics file next to it — `<track name>.lrc`, or `.txt` — now
shows a Lyrics panel in the now-playing column. A file with time stamps
(`[01:23.45]words`) follows playback: the current line is lit and kept centred,
and clicking a line seeks to it. A plain file is shown as a static sheet.

While lyrics are open the now-playing panel becomes one short row (thumbnail
with the captions beside it) and the lyrics take the spectrum's place; collapse
the Lyrics header and everything is as before.

Lyrics can be added or edited in the app: "add lyrics" under a track's details,
or the pencil on displayed lyrics. Saving writes the `.lrc` beside the track
under the track's own name. This is the only file nplay writes into the
library, and it can only land next to a track that exists.

Nothing is stored in the library database and nothing is published. The
scanner ignores these files.

## 0.3.2 — 2026-10-03

### Changed — the feed is read from our own relays only

The Current view now reads the feed channel from `relay.fizx.uk` and its
mirror `relay.nfunc.xyz`. `nos.lol` and `relay.primal.net` are dropped,
matching ndisc's defaults. Also carries the 2026-09-29 icon export and a
`.deb`-only release (no AppImage).

## 0.3.1 — 2026-09-26

### Added — a "Last year" filter on the Collection

A toggle after the labels dropdown that keeps only albums released this
calendar year or last. The year tag is the only date the library holds, so
this is year-precise rather than a rolling twelve months, and albums with no
year drop out while it is on. Artists auto-expand, like the other filters.

### Fixed — `make uninstall` left a stale icon cache

It removed `nplay.svg` but not the `~/.local` hicolor cache entry that
`make install` had written, so the shell kept resolving the icon to a missing
file and a `.deb` install of the same app showed no icon.

## 0.3.0 — 2026-09-22

Off the beta train. An icon export now rebuilds the binary.

## 0.2.0-beta.6 — 2026-09-22

### Fixed — accented titles were invisible to search

Tags arrive in whichever Unicode normalisation the tagger wrote. Eight track
titles in the maintainer's library are stored **NFD** — `Começo` as `o` +
U+0327 rather than the single codepoint — which renders identically but is a
different string. The substring filter compared raw strings, so searching for
`Começo` as a keyboard types it (NFC) matched **nothing**, while the
unaccented stem `Come` matched. Affected *Começo*, *Primeira Missão*,
*Náusea*, *Perseguição*, *Terceira Missão*, *Segunda missão*, *Aquí, Port
Lligat* and *Bergmál Tímans*.

- The scanner now stores tag text as **NFC** (`tag_text` in `src-tauri`), so
  newly scanned rows are consistent — and so these titles also stop sorting
  and grouping apart from their neighbours.
- Search normalises **both sides at comparison time** (`src/lib/search.ts`),
  not just the stored value. This is what makes the eight findable
  immediately, without waiting for a rescan, and it keeps working for rows
  ingested by older versions.

**Paths are deliberately left alone.** A filename on Linux is a byte string
with no canonical equivalence at the filesystem layer: this library contains
one genuinely NFD filename, and rewriting its stored path to NFC would yield a
path that does not exist. Text is normalised; paths are kept verbatim. The
reasoning is written up in ndisc's
`schema/identity-normalisation-design-2026-09-22.md`.

## 0.2.0-beta.5 — 2026-09-04

### Windows builds

- The release workflow now builds a **Windows x86_64 NSIS installer**
  (`nplay_<version>_x64-setup.exe`) alongside the Linux `.deb`/`.AppImage` and
  the macOS `.dmg`. The job is ndisc's, unchanged, and has already gone green
  unmodified on nping and nchat. Like the macOS job it runs after the Linux one
  and only appends its asset.
- Unsigned, like the rest of the suite. SmartScreen warns on first run of a new
  version until the download earns reputation; "More info" then "Run anyway".
- **This installer is untested.** nplay compiles clean on Windows — verified
  with `cargo check` against a real Windows toolchain — but no build of this app
  has been installed or launched there. Known to build; not known to run. The
  audio path in particular (rodio, and the FFT tapped off its sample stream) has
  never run on Windows.

### Fixed

- **Spawning ffmpeg no longer flashes a console window.** Windows gives every
  console program its own console, so each spawn popped one over the app and took
  focus; a pass that shells out once per file looked exactly like the window
  redrawing itself in a loop. `tools.rs` now builds its Commands through
  `quiet_command()`, which sets `CREATE_NO_WINDOW`. Not verified at runtime —
  it needs the app running against real media.
- `install_hint` stopped telling Windows users to `apt install ffmpeg`; it now
  points at `winget` and notes that PATH changes need an app restart.

## 0.2.0-beta.4 — 2026-09-02

### macOS builds

- The release workflow now builds a **macOS arm64 `.dmg`** alongside the Linux
  `.deb`/`.AppImage`. The macOS job runs after the Linux one and only
  appends its asset, so the Linux job stays the single owner of the release
  name and notes.
- Unsigned and un-notarised, like the rest of the suite. Gatekeeper blocks the
  first launch until the app is opened from the context menu, or cleared with
  `xattr -dr com.apple.quarantine /Applications/nplay.app`.
- **This dmg is untested.** It is known to build; it is not known to run. No
  macOS build of this app has been launched.
- Playback on macOS is the specific unknown: the native audio thread and the
  video loopback server were designed against WebKit2GTK's inability to play
  local media, and WKWebView differs.

### Fixed

- **External tools were invisible to an installed macOS `.app`.** ffmpeg and aubio were
  spawned by bare name, which searches the process PATH — and an app launched
  from Finder, Spotlight or the Dock inherits launchd's PATH, not a shell's, so
  Homebrew's `/opt/homebrew/bin` is not on it. `brew install ffmpeg` followed by
  the app insisting it was "not found on PATH" was the symptom. A new vendored
  `src-tauri/src/tools.rs` resolves each tool to an absolute path
  (`NDISC_TOOL_<NAME>` override, then PATH, then the well-known directories),
  and the not-found message now names the package rather than the binary, says
  where it looked, and gives the override to set. Only successful lookups are
  cached, so installing a missing tool takes effect without a restart. Linux is
  unaffected — ffmpeg lands in `/usr/bin`, which is on every PATH — which is why
  this went unseen in apps developed there.
- `workflow_dispatch` checked out the default branch while publishing to the
  tag it was handed, so a manual run uploaded main-built artifacts to an older
  tag's release. Checkout now pins `ref` to the tag being released. Tag pushes
  were never affected.

## 0.2.0-beta.3 — 2026-07-27

### Multi-disc folder collapse
- Sibling disc folders (`…/Album/CD1`, `…/Album/CD2`) now collapse into **one
  album** in the Collection, matching nsmpl. Grouping keys on the release dir (the
  parent when a folder is disc-named and all its siblings are); a missing
  `DISCNUMBER` is synthesised from the folder name so CD1 orders before CD2; and
  cover-art lookup peeks into the disc subfolders. Scan-time only (the index is a
  wipe-and-rebuild), so no migration. `is_disc_dir_name` is vendored, kept in step
  with the suite (nsmpl reference).

### Top-bar grammar + header search + scan narration
- Adopted the suite top-bar grammar; the **version chip** shows only
  `major.minor.patch` (suffix → tooltip, `shortVersion`). The library **search box
  moves up into the header** so it gets the full left-column width (library view
  only). Scan feedback is reworked into a one-line status narration
  (`scanStatusText` — "finding files… / reading tags… / building albums…") with the
  progress bar stacked full-width beneath it, so the meter costs no horizontal room
  and never tugs the header sideways on a progress tick. Section headers gain an
  `iconOnly` mode.

### Also
- Figma icon refresh (2026-07-25, two passes); monochrome brand lockup;
  now-playing grouped into a bordered chip with the record label; the video marker
  muted to the suite muted-mauve convention.

## 0.2.0-beta.2 — 2026-07-21

### Adopt the suite dot-colour model — neutral count badges
- The Collection's count chips (artist album-count, album track-count) were
  tinted to their own row (mauve / digital). They now sit on the neutral
  **`--c-medium`** badge — leaf-green in the colour themes, grey in mono —
  following ndisc's rule that **hue carries hierarchy** (the name pill keeps its
  tier tint) while **quantity is neutral**, so a count reads as a count and not
  as another tier. Soft fill (`medium/15`) with a rounded top-right corner, kept
  quiet so it doesn't shout over the row. New `--c-medium` token + `medium`
  Tailwind colour.
- The mono theme greys the badge with the rest of the chrome — distinct from
  `--c-ok`, which stays green because it is status, not decoration. Value-matched
  to ndisc's `--c-medium`, the documented suite reference.
- **Collection bar polish** alongside: the album Play / Add buttons now sit on
  the row's digital tint (like the name + year pills) so an album row reads as
  one bar; and the "All labels" filter dropdown drops WebKit's bright native
  chrome (`appearance-none` + a dark fill + its own chevron) so it settles into
  the filter bar instead of standing off it.
- Completeness leaf-dots and disc counts are **not** ported: nplay has no
  expected-vs-present track data and the Collection tree isn't multi-disc, so
  only the count-badge styling from the model applies here.

### Filter the Collection by record label
- **Label filter** in the Collection toolbar — a dropdown of every label in the
  library with its album count; selecting one narrows the tree (and auto-expands
  matches, like the other filters).
- Labels are joined from **ndisc's `catalogue.json`** by album folder
  (`albums.dir`), not read from the files: only ~28% of the library carries a
  label tag, where ndisc has one for ~77% of the catalogue. New `label` /
  `catalog` columns, migrated in place.
- The join runs at scan-end **and on every library load**, so re-exporting the
  manifest from ndisc just needs a relaunch — no rescan. Cached by folder.
- Batched into **one transaction**: ~2.4k individual UPDATEs each committing (and
  fsyncing) separately cost seconds on every library load. Also names the current
  step next to the spinner ("syncing labels…" / "loading library…").

### Cross-platform shared suite dir
- The suite handoff files (`published.json` / `catalogue.json`, `roots.json`)
  now resolve per platform — `%LOCALAPPDATA%\ndisc-suite` on Windows, the
  existing `~/.local/share/ndisc-suite` on Linux/macOS — so a non-Linux build
  reads ndisc's exports instead of a Linux-only path. Linux path unchanged;
  moves as a coordinated wave with the other suite apps.

### Playlist — WebKit drag-reorder fix + non-destructive sort views
- Drag-to-reorder now behaves under WebKit, and the sort views (artist / album /
  title / duration) are a non-destructive presentation *over* the manual order
  rather than a rewrite — clearing a sort keeps the current track playing.

## 0.2.0-beta.1 — 2026-07-14

### Monochrome theme — and it is now the default

- **New `mono` theme**, and the title now cycles **fizx → upleb → mono**.
- **Chrome goes greyscale; MEANING keeps its colour.** Each `.theme-mono` block
  declares *only* the greyscale tokens — anything it does not redeclare keeps its
  `:root` value, so `ok` / `warn` / `alert` / `nostr` / `medium` (and ndisc's
  genre + year palettes) stay coloured with no work. **The block is a list of
  what does not mean anything.** That is the whole design.
- The brand tokens (`accent` / `mauve` / `digital` / `auburn`) were each doing two
  jobs. Hue was never their only carrier — hierarchy also lives in indent, fill,
  icons and labels — so it moves onto **luminance**: `mauve` (upper tier) sits
  brighter than `digital` (lower tier), the order the hues implied.
- **Monochrome is the DEFAULT.** No stored choice, an unrecognised one, or no
  localStorage at all → `mono`. An existing choice is respected; only a fresh
  install lands there.
- **Fixes a theme flash on every launch.** The theme class was applied in a
  `useEffect`, which runs *after* the first paint — so each launch showed the
  old default before the real theme landed, and on a fresh install that flash
  *was* the user's first impression. It is now set pre-render by an inline script
  in `index.html`, with a `catch` that falls back to mono if storage throws.

### nplay finally has a theme switch

- nplay had `.theme-upleb` in its CSS and **no switch wiring at all** — the theme
  was defined and unreachable, the only app in the suite like that. It now has
  the same three-way title toggle as its siblings.
- `auburn` stays **coloured** here, unlike the other apps: in nplay it marks
  unplayable / missing files, and in TableView's playable dot (`bg-ok` vs
  `bg-auburn`, no text beside it) **hue is the only channel**. Grey it and the
  information is gone.

## 0.1.0-beta.9 — unreleased

### Collection — ghost rows
- The space below the tree now keeps the list's rhythm going instead of falling
  away to flat panel. A hard filter (a few artists, or none at all) used to leave
  a dead rectangle; it now carries a faint trace of the rows that would come
  next. Same idea as the Playlist's ghost rows, and it covers the **"No matches"**
  state, which is the sharpest version of the case.
- It traces the **artist** row, not the release row. Collection is a tree of three
  row types (artist = mauve, release = digital, track = bare) and a ghost can only
  be one of them — at the bottom of the list, the next thing that would appear is
  an artist.
- It reproduces the artist row's **geometry**, not just its colour: the 20px
  chevron gutter, the flexible name fill, the 36px count chip. A plain full-width
  stripe would line up with nothing and read as a different element rather than a
  trace of the next one.
- Collection still has **no container background** — the crispness comes from
  never stacking translucent fills, and the ghost is a single faint layer (mauve
  at /5, below the real /10) rather than a surface.

## 0.1.0-beta.8 — unreleased

### BPM round trip — nplay now *reads* the store, not just writes it
- **Closes a hole that made the whole store pointless in practice.** nsmpl can
  now assert a BPM (see nsmpl v0.3.0-beta.7 — a bar-derived, human-asserted
  value), and the precedence rule correctly stopped aubio *overwriting* it. But
  `track_bpm` only ever consulted its own `tracks.bpm` cache, and the store was
  read at **scan** time alone. So playing a hand-corrected track made nplay run
  aubio, cache the guess, and **display the guess** — while the store quietly
  held the right answer, until the next full rescan. Protection without
  consultation is worthless.
- `track_bpm` now resolves in order: **suite store (human-asserted) → DB cache →
  detect with aubio**. A human value short-circuits aubio entirely and is folded
  back into the cache so the rest of the app agrees.

### Now playing — technical detail
- The spec line was **quieter than the release year above it**, which is
  backwards: this is what you actually interrogate a track for. Now 13px,
  `font-medium`, `text-fg/80` (was 11px at 55%), with more air and room to
  spread. Title / artist / release are unchanged.
- **BPM is set apart** from the format specs — it's a musical fact, not a
  container fact, and it's the one value here a human can assert. Mauve, matching
  nsmpl's BPM chip, so the two apps agree on what colour a tempo is.
- **A detected BPM is marked `?` and shown muted.** aubio has a known
  octave-error problem, so its number is a *guess*; a value you asserted in nsmpl
  reads in full mauve with no `?`. `track_bpm` returns the `source` alongside the
  number to make that distinction possible — showing the figure alone would
  flatten exactly the thing the store exists to track. The `?` also makes visible
  how much of the library's BPM data is still unverified.

## 0.1.0-beta.7 — unreleased

### BPM store — precedence hardened
- **Fixes a latent data-loss bug in the store shipped one version ago.** The
  precedence check was a literal, `existing.source == "tap"`, which protected a
  human value **by name**. nsmpl already derives BPM from a cut loop's bar count
  (`bars` — see below), and the moment it started writing, the next aubio run on
  that track would have silently clobbered it. Nothing had been lost yet, since
  nothing writes `bars` today; the rule was wrong before it could bite.
- **Trust is now two tiers, not a list of names.** `aubio` is *detected* (a
  guess — it has a known octave-error problem); `tap` and `bars` are
  *human-asserted* (ground truth). A detection may only overwrite another
  detection, or an absent entry. A human value may overwrite anything, newest
  winning within the tier.
- The rule is deliberately expressed as **what a detection is allowed to
  overwrite**, never as a set of protected sources, so a source a given build has
  never heard of is safe **by default** rather than by enumeration. Four unit
  tests pin this, including the unknown-source case.

### Same page on BPM across the suite
- nsmpl has had a **manual bars-based BPM** since well before nplay met the same
  problem: `BPM = (bars × 4 ÷ loopLen) × 60`, with the code stating outright that
  it is a *"workaround while aubio-based auto detection remains parked"*. It is
  currently **discarded on every file change**.
- That is not a lesser tap-tempo — it is arguably **better**. A tap is a human
  estimate; bars is a human *assertion* (the bar count) plus exact arithmetic on
  a known loop length.
- **Decided:** nsmpl writes its bars-derived BPM against the **source track under
  root `music`**, not against the clip — a clip is an excerpt of a library track,
  so it is the same music at the same tempo, and the source key is the one the
  rest of the suite already uses. Not wired yet.
- `schema/bpm-store-v1.md` gains the source table, the trust tiers, and the
  writer rule. Nostr remains out of scope (`release.v2` is frozen → a coordinated
  wave), and ndisc remains where BPM later becomes *portable* into file tags.

## 0.1.0-beta.6 — unreleased

### Suite-shared BPM store
- **BPM now has a durable home outside this app's index.** `tracks.bpm` was only
  ever a *cache*: the table is wiped and rebuilt on every scan and keyed by
  absolute path, yet a BPM costs an aubio subprocess to earn and accrues over
  months of listening. New suite-shared store at
  `~/.local/share/ndisc-suite/bpm.json`, beside ndisc's `published.json`.
  Contract: `schema/bpm-store-v1.md`.
- **Identity is `(root, relpath)`**, per the suite's terrain/roots model — never
  an absolute path, never a DB id. `roots` records the absolute path the named
  root resolved to, so a consumer whose root differs can still rebuild paths.
  A file outside the root has no stable identity and is skipped rather than
  given an invented key.
- **The store wins over the DB on scan.** Lose `library.db` entirely and BPM
  comes back on the next scan. The same pass migrates any DB-only values *out*
  to the store, so the first rescan after upgrading hands over every BPM earned
  so far (137 here), and is a no-op thereafter.
- **`tap` outranks `aubio`, and a detection can never overwrite a tap.** The
  `source` field ships now even though tap-tempo doesn't exist yet: aubio has a
  known octave-error problem, so a detection is a guess and a human tap is
  ground truth. That distinction is the reason the store is worth having, and it
  had to exist before the first value was written.
- Writes are **atomic** (temp + rename — other apps read this file),
  **batched** (per-track read-modify-write would be quadratic over a
  library-sized backfill), and **best-effort throughout**: a store failure must
  never break playback or a scan.
- Readable by **nsmpl** (BPM detection is already in its backlog) without
  coupling to nplay's schema, and by **ndisc** — which, as the app that already
  writes tags and knows publish state, is where BPM can later be made *portable*
  by folding it into the files. nplay deliberately does not write to library
  files. Publishing BPM to Nostr is explicitly **out of scope**: `release.v2` is
  frozen, so it is a contract change needing a coordinated suite wave.
- Library health gained a **BPM section** — `bpm known` / `hand-tapped`, and the
  store path.

## 0.1.0-beta.5 — unreleased

### Transport
- **Stop.** `nowPlaying` previously had no path back to `null`: once a track was
  loaded the only ways out were pausing or letting the queue run dry, so the
  idle state was unreachable after launch. The backend `audio_stop` command and
  its binding already existed — nothing in the UI called them. A Stop button now
  ejects: it halts rodio, rewinds the `<video>`, and clears the track and the
  time readouts, returning to the cold-start state.
- The queue **survives** the eject, so Stop isn't a dead end — Play re-enters the
  playlist at the cursor when nothing is loaded (it was simply disabled before),
  and Prev is gated the same way, since it already walked the queue off `index`.

### Cover art
- **Cover resolution now matches ndisc's**, which it silently diverged from.
  nplay checked six exact filename stems and then fell back to *the
  alphabetically-first image in the folder* — so a release holding
  `01-back.jpg` and `02-front.jpg` displayed the back of the sleeve. It now uses
  ndisc's `cover_name_score` verbatim: alternate art (`back`, `tray`, `inlay`,
  `booklet`, `spine`, `label`, `obi`, `disc`) is **vetoed** rather than ranked
  low, and an unnamed image is never guessed at.
- Hierarchy is **named front cover → embedded picture → lone unnamed image**.
  Embedded outranks the unnamed guess deliberately: it is stated by the release
  itself, where a filename is only inferred — and inferring is what produced the
  back-cover bug. All scan-time, so playback cost is unchanged (the cover is a
  per-release column, never polled per track). **Existing values are stale until
  a rescan.**

### Spectrum
- **Fixed a still of the audio being frozen on screen when playback stopped.** A
  race: `audioSpectrum().then(draw)` was unguarded, so a poll in flight at
  teardown resolved *after* the canvas was cleared and painted one last frame of
  real signal, with nothing left to overwrite it.
- The `active`/`synthetic` booleans collapsed three distinct states into two.
  Replaced by an explicit mode: **`live`** (rodio audio — poll the real FFT),
  **`idle`** (nothing to analyse: no track loaded, *or* an mp4 whose audio the
  webview decodes and rodio never sees — both now run the same gentle loop, and
  it is the state the panel initialises in), and **`hold`** (paused: freeze the
  last frame, since the signal is suspended rather than absent).

### Playlist + Now playing
- Playlist reads as a **list**: rows are striped bands on a continuous surface
  that runs to the bottom of the section, carrying on below the last track as
  ghost rows so an empty playlist is still visibly a list. Dimensions,
  spacing, row height and font size now match the Collection exactly (a 20px
  line in a 24px band, 4px apart), and the two panels no longer diverge.
- Now playing **cross-fades** the artwork in and out over the frame. The frame
  itself is always mounted, so stopping never collapses the layout.
- The placeholder glyph is scoped to its one honest meaning — *this release has
  no cover art* — and the "Nothing playing" caption is gone. Both were saying
  "nothing playing" a second time, on top of an already-empty frame.

## 0.1.0-beta.4 — unreleased

### Library health
- **New "Library health" dialog**, opened from the library summary in the
  header. Two jobs: show how far the index has drifted from disk, and explain
  what nplay can't play — and why.
- **Index vs disk.** Walks the music root and diffs it against the index:
  indexed / on disk / last scanned, plus the exact files that are on disk but
  unindexed, or indexed but gone. A **Rescan** button sits in the drift warning
  itself. Read-only — it touches nothing.
- **Problem files, grouped by cause, each with its fix stated.** *No decoder*
  (APE/WavPack/TAK/WMA — lossless formats rodio can't read; the files are not
  damaged, and transcoding to FLAC is lossless→lossless). *No picture*
  (non-mp4/m4v containers — these still play, audio-only; the fix is to remux
  to H.264/AAC faststart mp4, which is ntree's "Normalize videos" job).
- **Acknowledgement.** Files can be marked seen-and-accepted; they dim out, stop
  being counted, and the header's `unplayable` warning goes from auburn to
  muted, reading `N unplayable (acknowledged)`. The count *stays* — the fact
  hasn't gone away — but it stops shouting. Keyed by **path, not track id**:
  ids are reassigned on every wipe-and-rebuild, so an id-keyed acknowledgement
  would silently detach at the next scan, which defeats the point.
- **nplay never deletes library files.** Both problems above are fixable rather
  than disposable, and anything already published to Nostr is tracked by ndisc —
  which is where a destructive operation would have to live, so it could refuse
  to touch a published release.

### Fixed
- **A rescan no longer discards cached BPM.** `scan_library` is wipe-and-rebuild,
  and it was throwing away every BPM it had. Each one costs an aubio subprocess,
  so they accrue slowly over months of listening — silently binning them on every
  scan meant they could never accumulate. Now carried across by path (the file at
  a given path is the same file; its tempo did not change because we re-indexed).

### Added
- `last_scanned_at` is recorded on every successful scan (in a new `meta` table
  that scans deliberately do not wipe) and surfaced in the header as
  `scanned N ago`. It rides on the cheap `library_stats` call, not on
  `library_health`, so the header never triggers an 18,000-file disk walk.

## 0.1.0-beta.3 — 2026-07-07

### BPM readout
- The now-playing meta line shows the track's **BPM**, detected via
  `aubio tempo` off the UI thread and **cached in the library DB** (whole
  number) so replays are instant. Degrades silently when aubio isn't present;
  the Linux bundle now depends on **aubio-tools**.

### Now-playing / Collection polish
- **Drag a release (or track) from the Collection onto the Playlist** to
  append it — the panel highlights while a drag is over it. (Internal
  row-reorder is unaffected.)
- Fixed the Spectrum vanishing for **audio** tracks — the widened stage let
  the square cover art squeeze the visualiser to zero height (video's 16:9
  art didn't, which is why only video kept its idle loop). Cover art is now
  size-capped; the Spectrum header no longer collapses the whole stage.
- Brighter release info; the release **year** now matches the title's blue;
  row action buttons (play / add / reveal / remove) sit at a dim, always-
  visible default instead of appearing only on hover.
- Video sits on the grey panel tone (centred, height-capped), so a
  sub-desktop-resolution or non-16:9 clip fills the letterbox with the
  surface colour rather than hard black.

## 0.1.0-beta.2 — 2026-07-07

### Square UI + Collection rework — 2026-07-07
- **90° corners everywhere but the Section panels.** Suite style pass: the
  Collection artist/release pills become square highlights that fill the row
  and put the release/track counts in their own matching, fixed-width boxes
  (so 1- and 2-digit counts stay aligned). Track rows, codec badges, the
  playlist toolbar, table inputs, the transport progress bar + volume knob,
  the version chip and the Current-feed topic pills are all squared too.
  Default box tint dropped a touch (/15 → /10), hover brightens to /25.

### Unified media stage — 2026-07-07
- **Now Playing + Video are one stage.** The media square shows album art for
  audio and swaps to the live `<video>` for a picture-playable mp4/m4v (hover
  fullscreen button), so there's no dead art panel during video nor an empty
  video panel during audio. The separate Video column is retired — layout is
  now Collection · Playlist · Stage. Non-mp4 video stays audio-only with a note.
- **Spectrum idle loop.** While an mp4 video plays (its audio is decoded by the
  webview, never touching rodio), the spectrum shows a subtle looping pattern
  instead of sitting flat; audio and non-mp4 video keep the real FFT.

### Playlist — 2026-07-01
- **Cleanup quick wins**: remove-unavailable, remove-duplicates, and
  show-in-file-browser (per row).
- **Sort + drag-reorder**: one-shot sort by artist/album/title/duration and
  HTML5 drag-reorder; clearing keeps the current track playing.

### Status footer + seek — 2026-07-01
- Thin suite-standard status footer (stack · db path) below the transport, and
  the progress bar is now **drag-scrubbable** (commits the seek on release).

### Current feed view — 2026-06-30
- A read-only **`current`** view consuming the suite's Nostr feed (kind 31239),
  reached from a header Player · Table · Current view cluster. No keys, no
  publishing — consumer only.

### Video — 2026-06-30
- **.m4v plays with picture** (not audio-only) over the loopback media server.

### Keyboard — 2026-06-30
- **Spacebar toggles play/pause** app-wide — ignored while typing in a field
  (the Collection / table filters, inline tag-edit cells) and on key-repeat or
  modifier combos.

### Library table view
- A flat, sortable, **virtualized** Tracks table (header view toggle) — the
  hierarchically-flat counterpart to the Collection. In-table filter over
  artist/album/title; double-click a row to play; inline tag-editing of title
  and track # written back to the file via lofty.

### Performance
- The spectrum animates only while playing (+ a Rust FFT idle back-off); the
  250ms transport poll no longer re-renders the Collection/Playlist (those
  panels are memoized — only the footer updates per tick); the table renders
  only its visible rows.

## 0.1.0-beta.1 — 2026-06-29

### Header version chip — 2026-06-29
- The app version (`getVersion()` → `tauri.conf.json`) is pinned in the header
  beside the title as a `v0.1.0-beta.1` chip, matching the suite's mauve mono
  chip (ndisc / smpl / tree).

### Unplayable-format detection at scan — 2026-06-29
- **Scan-time `playable` flag.** Formats the audio backend has no decoder for
  (APE, WMA, WavPack, TAK) are now flagged during the scan from the file
  extension — no probing needed — so the UI can warn before you click. (A
  corrupt-but-valid file of a supported format is still caught by the existing
  play-time skip.)
- **Visual treatment.** Unplayable tracks are dimmed + struck through in the
  Collection and Playlist, with a small format badge (e.g. `APE`) and a
  "can't be decoded — will be skipped" tooltip.
- **Skipped by playback.** Prev/next, auto-advance and shuffle all walk only
  the playable tracks, so playback never lands on a dead format (manual
  double-click still attempts it, with the skip as backstop).
- **Library summary** in the header — `N albums · M tracks · K unplayable` —
  so you can see what a scan brought in. Requires a re-scan to populate the
  flag for an existing library.

### Shuffle + repeat — 2026-06-29
- **Repeat** button in the header transport cycles **Off → All → One**
  (`Repeat`/`Repeat1` glyphs). With the unified playlist this covers every
  loop scope: loop a release (play the album + Repeat All), loop the playlist
  (Repeat All), or loop the current track (Repeat One).
- **Shuffle** toggle plays the list in a random order. Proper play-through
  shuffle — a Fisher–Yates permutation keeping the current track first — so
  every track plays once before any repeats (not naive re-rolling). Prev/next
  walk the shuffled order; Repeat All reshuffles at the end of a pass.
- Both modes persist across launches; a user skip never traps on a track under
  Repeat One, and an undecodable track still skips forward rather than looping.

### Now-playing spectrum + queue/playlist unification — 2026-06-29
- **Playlist is now the play queue.** Removed the separate Queue panel: the
  playlist is the single live list, with `index` marking the playing track.
  Playing an album from the Collection replaces the list and starts there;
  the `＋` buttons remain the non-destructive append. Removing/clearing keeps
  the highlight sane and stops playback when the list is emptied.
- **Real-time spectrum visualiser** fills the freed Now-playing space. Audio
  is decoded by rodio in Rust (outside the webview, where Web Audio is muted),
  so a `SpectrumTap` mirrors the sample stream into a ring buffer; a dedicated
  thread runs a Hann-windowed FFT (`rustfft`) ~30×/s and folds it into 28
  log-spaced bars (40Hz–16kHz, dB-scaled, fast-attack/slow-decay). The
  frontend polls the bars onto a canvas on a rAF loop — no per-frame React
  render — and they settle to rest when paused/stopped.

### VIDEO section — picture playback — 2026-06-28
- **4th section: Video** (right-most, collapsible). mp4 now plays with picture
  in a webview `<video>` element.
- **Loopback media server.** WebKit2GTK can't play local media over the asset
  protocol (confirmed `MediaError 4`), so a small Rust `tiny_http` server on
  `127.0.0.1` streams library files with full HTTP **Range** support; `<video>`
  points at it. mp4 tracks bypass rodio; non-mp4 video stays audio-only.
- **Unified transport.** The header/footer transport (play/pause, seek, prev,
  volume, auto-advance) drives the `<video>` element for mp4, rodio otherwise;
  the Video panel auto-expands when a video starts.
- **Collection video filter.** A `Video` toggle in the Collection controls
  restricts the tree to video-bearing albums (only their video tracks shown);
  playable mp4 tracks are tinted in the vibrant `digital` hue.
- **Requires `gstreamer1.0-libav`** (provides `avdec_h264`/`avdec_aac`) for
  H.264 playback — a packaging dependency for the eventual `.deb`. Non-mp4
  containers and non-faststart mp4s need conversion (planned ntree batch op).

### Scan feedback + playlist polish — 2026-06-28
- **Persistent header scan meter.** Replaced the terse "%/scanning…" header
  text with a permanent compact progress meter in the header's right cluster:
  a muted track at rest that fills with the accent on scan and settles back,
  in a fixed-width slot so it never shifts the layout. Covers both first import
  and manual re-scan.
- **Smoother, readable progress.** `scan-progress` now carries the current
  file path; an `index` phase flags the (previously silent) album-build + DB
  write; progress emits on a fine cadence (~200 ticks) so the fill sweeps
  rather than jumping. A green "done" bar is held ~900ms after a fast scan so
  completion actually registers.
- **Steady Scan button.** Pinned width so it no longer reflows between
  "Scan"/"Scanning", and its rollover tint latches on (pressed look) for the
  whole scan instead of dimming.
- **Playlist: double-click to play.** Matches the Collection tree's gesture;
  single-click no longer starts playback. Toolbar Play button unchanged.

### Initial player
- **Native local playback (rodio + symphonia).** WebKit2GTK can't play
  app-scheme local media on this stack, so audio is decoded in Rust on a
  dedicated thread and driven over IPC; the frontend polls position/finished.
  Uniform seeking across FLAC/MP3 (+AIFF and video-audio).
- **Indexed SQLite library** of `/data/music` (walkdir + rayon + lofty),
  full wipe-and-rebuild scan; tracks resolved by file path.
- **Collapsible 3-pane layout** — Collection · Playlist · (Now playing +
  Queue) — with sort + filter, collapse-flanks, and a header master transport.
- **Playlists** — working playlist auto-persists by path; Load/Save
  Strawberry-compatible `.xspf`.
- **Video files play audio-only** via an ffmpeg-extracted cached WAV;
  undecodable files flag an error and auto-skip.

## Roadmap

### Next
- **Further video / Video-section work** — beyond the current mp4 loopback
  playback.
- (done: spacebar play/pause; the flat sortable library table view; BPM
  display; playlist drag-reorder; the **ntree** `normalize_videos` batch op
  — remaining nplay-side work is running it across legacy library video.)

### Later
- Responsive auto-collapse of panels at narrow widths.
- "Verify library" decode-probe pass (catch corrupt files of a supported
  format that the scan-time format check can't flag).
