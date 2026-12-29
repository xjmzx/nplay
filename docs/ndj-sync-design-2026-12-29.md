# Your own tracklists on every machine (design)

**Status:** proposed · 2026-12-29 · nothing built
**Goal:** mark a mix on one machine and find its `.ndj` on the others, without
anyone else being able to read it.
**Not the goal:** publishing tracklists for other people. That is on hold, and
[§ 8](#8-publishing-stays-separate) says why this does not get in its way.

---

## 1. The need

An [`.ndj` file](../schema/ndj-v1.md) sits beside its mix. The audio is large
and rarely changes, and each machine that plays it already has a copy. The
tracklist is under 1 KB and changes on every mark. So only the tracklist needs
to travel, and it does so often.

This is a nice-to-have. nplay must stay complete without it: no account, no
relay and no network are ever needed to mark or read a mix.

---

## 2. Options

| | For | Against |
|---|---|---|
| **Copy the files by hand** | Works today | Easy to forget; the older copy can win |
| **A folder-sync tool** | No code in nplay | Whole-file: it cannot merge two evenings' marks. One that compares by size misses an edit, as moving `[02:20.17]` to `[02:21.17]` leaves the size the same |
| **Nostr, kind 30078** | Runs wherever nplay does; small, private, and the suite has the parts | nplay needs a key |

**Proposed: Nostr.** The rest of this note is about that. Until it exists, copy
by hand.

---

## 3. The event

[NIP-78](https://github.com/nostr-protocol/nips/blob/master/78.md) defines kind
**30078**: data an app stores for its own user. It is addressable, so a newer
event with the same `d` tag replaces the older one.

- **One event per mix.** Marking one mix never touches another's.
- **`content`** is encrypted to yourself with
  [NIP-44](https://github.com/nostr-protocol/nips/blob/master/44.md). Inside is
  JSON: a version, the `.ndj` text exactly as the file has it, and the mix's
  length in seconds.
- **`d`** names the mix without giving its name away (§ 5).

No new kind is needed, and no suite contract changes.

**What still shows.** The author, how many such events there are, and when each
was last changed. Relays should serve this kind only to its owner, through
[NIP-42](https://github.com/nostr-protocol/nips/blob/master/42.md), but a relay
may not, so the encryption is what counts. NIP-44 has no forward secrecy: who
gets the key can read everything stored. That is acceptable for tracklists.

---

## 4. The key

nplay is keyless on purpose, and the suite documents it so. This would change
that, and is the largest decision here.

- **Off by default.** With no key, nplay is as it is now.
- **The same key as the other apps.** The suite's rule is one key per person.
- **In the system keyring**, as ndisc, ntree and nsmpl keep it, with a separate
  service name for dev builds.
- **Used for this only:** to sign, encrypt and decrypt these events. nplay
  publishes nothing readable.

The relay must accept the author. A relay with an author allowlist works if the
key is on it.

---

## 5. Knowing the same mix elsewhere

The folder and the file name can differ between machines, and a changed tag
changes the file's hash. None of the three will do.

Use the tracklist's own `[ar:]` and `[ti:]`, normalised by the rule that already
matches tracks to the library (`owned::normalize_field`):

- **`d`** = `nplay:ndj:` + HMAC-SHA256 of `artist|title`, keyed from the user's
  secret key. A plain hash would not do, as mix names are easy to guess.
- **The length is a check.** Two copies more than 2 seconds apart are taken for
  different edits: ask, do not apply the times.
- **No `[ar:]` or `[ti:]`, no sync** for that mix, and nplay says so.

A tracklist for a mix that is not on this machine is kept in nplay's data folder
until the mix turns up in a scan. nplay never creates an `.ndj` without audio
beside it.

---

## 6. Two machines, both changed

"Newest wins" is not enough: it could replace an evening of marking with one
nudge made elsewhere. nplay keeps, for each mix, the text as it was at the last
sync (the base), and compares both sides with it.

| Since the last sync | Do |
|---|---|
| Neither changed | Nothing |
| Only one changed | Take that one |
| Both changed, different tracks | Take both sets of changes |
| Both changed the same track | Ask, showing both |
| The lines themselves differ (added, removed, moved) | Ask, showing both |
| No base yet, and they differ | Ask, showing both |

- **A merged list must still be valid.** If its times are out of order, ask.
- **A missing file is not a deletion.** It is far more often an unmounted drive.
- **Keep the version replaced**, in nplay's data folder, so that no sync is
  final.

---

## 7. When it runs

- **Fetch** at start, and when a mix with a tracklist is opened.
- **Send** a minute after the last mark, and on quitting. Not on every mark:
  holding `+` would make dozens of events.
- **Offline is normal.** Changes wait, and the file on disk is always right.
- **Never write over a list while it is being marked or edited.** Hold what
  arrived until marking ends.

---

## 8. Publishing stays separate

NIP-78 says its kinds are not for exchange between apps, so a public tracklist
needs a kind of its own, agreed across the suite. No tracklist kind was found in
the NIPs or the registry of kinds on 2026-12-29.

Nothing here has to be undone for it. The `.ndj` text would be the same; it
would be signed in the open and could link to releases. A private tracklist must
never become public as a side effect: publishing would be its own action, one
mix at a time.

---

## 9. Order of work

1. **Merge, on its own.** The table in § 6 as a pure function with tests. It is
   the part that can lose work.
2. **The key**, in the keyring, off by default.
3. **Send and fetch**, by a button, for one mix.
4. **Automatic**, once the button has proved itself.

---

## 10. Open questions

1. **May nplay hold a key at all?** The other way is for ndisc, which has one,
   to carry the files. That needs ndisc on every machine.
2. **Stars.** They are private and per machine too, in the library database.
   They could go the same way later.
3. **How often do marks really happen on two machines?** If the answer is
   "hardly ever", step 3 with its button may be all this needs.
