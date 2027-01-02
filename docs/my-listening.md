# My listening: one file for your other devices

**Status:** built 2027-01-01 (nplay 0.16.0). It carries stars, the tracklists of
mixes and chosen playlists between one person's own devices. There is no key, no
network and no account: how the file travels is up to you.

Open it from the stars list in the header: **My listening**. **Save** writes the
file. **Load** first shows what would change, and changes nothing until you agree.

## What is in it

JSON, with `kind: "nplay-listening"` and `version: 1`.

| | By | Not in it |
|---|---|---|
| **Stars** | Artist and title as written, the mix's names, on or off, and when that last changed. A star taken away is sent too, or it would come back | Stars on unknown tracks ("ID - ID"): there is no name to send. Saving says how many |
| **Tracklists** | The mix's artist, album, title, track number and length, and the `.ndj` text exactly | |
| **Playlists** | Only the files you choose. Each track by its names and length | Unchosen playlists |

File paths, row numbers and "owned or not" never travel. One exception: a playlist
track with no names, and not in the library, keeps the last three parts of its
path, which may still say artist, album and title.

It is one person's. Where ndisc's discography file says whose it is, that id goes
along, and a file from someone else's discography is refused.

## How two copies become one

**An absence is never a deletion.** A tracklist, star or playlist that is missing
or empty in the file changes nothing here.

**Stars** stand alone: for each track the latest change wins. At the same moment,
the star stays. A time in the future counts as now.

**Tracklists and playlists** are compared by where they came from, not by clocks.
Every saved version has an id and lists the versions before it. So nplay can tell
an older copy from one changed on both sides.

| Since the last version both had | Result |
|---|---|
| Only one changed | That one is used, times taken away included |
| Both, on different tracks | Both sets of times are kept |
| Both, on the same track | Asked |
| The tracks themselves differ on both sides | Asked |
| Joined, the times would be out of order | Asked |
| They never had a version in common, and differ | Asked |

"Keep this device's", "use the file's" or "decide later". The answer travels with
the next save, so the other device isn't asked again. Two playlists changed on
both sides have no sure middle, so the other is saved beside yours.

- A replaced tracklist or playlist is put in `replaced` in nplay's data folder first.
- A mix that isn't here: its list is kept, passed on with the next save, and put
  beside the mix when a scan finds it.
- On a phone, tracklists and playlists are in nplay's own folder: Android lets no
  app keep them beside the music.
- **Sync** in the Phone window does this over the cable or Wi-Fi, both ways. Each nplay
  leaves a file for the other in `Android/media/uk.fizx.nplay` on the phone, and
  takes in the other's when it is open. Questions are asked on the computer. A
  playlist kept on the phone there is chosen here too.
- A mix more than 2 seconds longer or shorter here is another edit, so its times
  would be wrong. The list is kept, not used.
- Nothing can be loaded while a tracklist is being edited or the library scanned.

The rules are in `src-tauri/src/merge.rs`, apart from any file or database. One of
its tests carries files between three devices in random order, old files included,
and checks that no mark is lost.

The file brings the last 8 texts of each list along. With three devices, the last
version two of them share can be one that a third made. If more than that has
happened in between, nplay asks.
