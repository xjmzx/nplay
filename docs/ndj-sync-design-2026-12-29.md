# Your own tracklists and stars on every machine (design)

**Status:** proposed · 2026-12-29 · steps 1 and 2 of [§ 11](#11-order-of-work)
built, and a file to carry by hand ([`my-listening.md`](my-listening.md))
**Goal:** mark a mix or star a track on one machine and find it on the others,
without anyone else being able to read it. It must be of use there even when
that machine has neither the mix nor the track.
**Not the goal:** publishing tracklists for other people. That is on hold, and
[§ 10](#10-publishing-stays-separate) says why this does not get in its way.

**Rule 1: do not break what is fragile.** Times marked by ear and stars exist
nowhere else, and no scan brings them back. So, for every step below:

- **Only add.** The `.ndj` format stays as it is, and existing stars are kept.
- **Copy before changing** how something is stored, and keep the copy.
- **Do not guess.** If nplay cannot tell what an entry belongs to, it keeps the
  entry and says so.

---

## 1. The need

An [`.ndj` file](../schema/ndj-v1.md) sits beside its mix. The audio is large
and rarely changes, and each machine that plays it already has a copy. The
tracklist is under 1 KB and changes on every mark. So only the tracklist needs
to travel, and it does so often.

This is a nice-to-have. nplay must stay complete without it: no account, no
relay and no network are ever needed to mark or read a mix.

---

**No two libraries are the same.** The same 12 tracklists, opened on two
machines, show different tracks as owned, and both are right. So there are three
kinds of fact, and only the first travels:

| | Example | Travels |
|---|---|---|
| **What was said** | this track comes in at 18:22; I starred this track | Yes, by name |
| **What it means here** | a disc: this library has it, on this release | No: each machine works it out, again after every scan |
| **Where it is** | the file's path, a row in the database | Never |

Everything below follows from that table.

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
until the mix turns up in a scan, and can be read in the meantime. nplay never
creates an `.ndj` without audio beside it.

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

## 8. Stars

**A star means "of interest".** One mark, one meaning, and why it is of interest
is the listener's own business. What follows from it is only whether you have
the track:

| | Of interest | Want |
|---|---|---|
| About | the music | your collection |
| Once you have the track | still true | finished |
| On your other machines | the same | depends on what each one has |
| Told to others | "this is worth hearing" | "can anyone help me find this?" |

**A want needs no mark of its own.** A starred track that is not in this library
is of interest and not here: a want. Each machine works that out for itself, as
it does the disc, and the want ends by itself when the track arrives. The star
stays.

**The star goes beside the disc.** The two say different things, so both show,
and a track you own can be starred.

**What is sent.** One event for all stars, private like the tracklists, with
`d` = `nplay:stars`. For each star: artist and title as written, the mix it was
starred in (its `[ar:]` and `[ti:]`), on or off, and when that last changed.

- **Names, not nplay's matching key.** The rules behind the key keep improving,
  and two versions of nplay would disagree. Each machine makes its own key.
- **Not whether the track is owned.** That differs per machine (§ 1), and what
  someone owns is not ours to send.

**Merging is easier than for tracklists.** Each star stands alone: the latest
change to it wins, and nobody is asked. The worst case is one star to click
again. "Off" has to be kept and sent, or a removed star comes back from the
other machine.

**What had to change first.** Built in `stars.rs`, with a new table, `stars`. The
older one, `starred`, is copied from and never changed.

| Before | Now |
|---|---|
| Removing a star deletes its row | Keep the row, marked off, with the time |
| The mix is kept as a file path | Keep its artist and title |
| Stars are found by a stored key, so a change to the matching rules can lose one | Make the keys again from the stored names when the rules change |
| An unknown track ("ID - ID") is starred by path and line number, so moving the file or adding a line above it moves or loses the star | The lines before and after are kept too, and the mix's names |
| "(X Mix)" and "(Remixed by X)" are one track for the disc but two for the star | One rule for both |
| Stars show only inside a mix that has the track | A list of all stars, each with the mix it came from |
| The disc hides the star | Both show |

A star on an unknown track whose line can't be told for certain is listed as
such, not moved to another line.

In the list, "not in this library" is a filter, and that is the wants list. The
list is useful without any sync, and is what makes a star worth sending to
a machine without the mix.

**Unknown tracks stay behind at first.** One has no name to travel by. The lines
either side of it hold it in place on one machine, but two machines may have
corrected those lines differently. Send named tracks only, until this has proved
itself.

**Size.** NIP-44 as first defined holds 64 KB, which is some hundreds of stars.
Past that, split them over several events.

---

## 9. Data that does not depend on the library

The same idea reaches past stars: anything said about music should still mean
something to someone who does not have that music. Four rules for whatever nplay
or the suite shares next:

1. **Name the thing in full.** Artist and title as written, and the release,
   label and catalogue number when known. Never a path, a row number or a bare
   hash: a hash can be compared but not read.
2. **"Not here" is a normal answer.** Show it, keep it, and pass it on. Never
   drop an entry because it matches nothing.
3. **Work out matches on arrival, and again after every scan.** Something that
   means nothing today finds its track the day that track is added.
4. **Keep what you do not understand**, so that an older app does not strip what
   a newer one wrote.

`.ndj` already follows these: it is names and times, and reads as well without
the audio. ndisc releases carry their own names too.

**How far it can go:**

| | |
|---|---|
| **Works now** | Reading a tracklist without having its tracks; different discs per machine |
| **Clearly possible** | Your own tracklists and stars on your own machines: small data, one person, names already spelled the same |
| **Possible, never complete** | Matching by name. Spellings differ, white labels have none, and two tracks can share one. Rule 2 is what makes a miss harmless: the entry still reads |
| **Not solved** | One identity for a track that everyone agrees on |

For that last one the suite has a start. ndisc's **master-release key**
(`schema/master-release-key-design-2026-07-19.md` there) is worked out from
artist and title, so two people get the same key for the same *release* without
asking anyone. It is not on the wire yet. A track key could be made the same
way, but nplay's matching is looser than ndisc's now, so the two would first have
to agree on one rule, with shared test cases. It would go beside the names, never
in place of them.

---

## 10. Publishing stays separate

NIP-78 says its kinds are not for exchange between apps, so a public tracklist
needs a kind of its own, agreed across the suite. No tracklist kind was found in
the NIPs or the registry of kinds on 2026-12-29.

**A star and a want are published differently.** Both stay private until their
owner chooses otherwise.

- **A star** can be the same one, made public. The suite already has public
  votes on releases, but those point at a published release. A single track has
  nothing published to point at yet, so this needs designing.
- **A want** is a request, and it tells others what you do not have. It is
  always sent on purpose, never because a track was starred.

**A tracklist** needs nothing here undone. The `.ndj` text would be the same; it
would be signed in the open and could link to releases. A private tracklist must
never become public as a side effect: publishing would be its own action, one
mix at a time.

---

## 11. Order of work

Steps 1 and 2 need no key and no network, and are worth having alone.

1. **Stars that can travel**: the changes in § 8, and the list of all stars.
   *Built 2026-12-29.*
2. **Merge, on its own.** The table in § 6 as a pure function with tests. It is
   the part that can lose work. *Built 2027-01-01*, with a file to save and load:
   see [`my-listening.md`](my-listening.md).
3. **The key**, in the keyring, off by default.
4. **Send and fetch**, by a button: the stars first, as they are the easier
   merge, then one mix.
5. **Automatic**, once the button has proved itself.

---

## 12. Open questions

1. **May nplay hold a key at all?** The other way is for ndisc, which has one,
   to carry the files. That needs ndisc on every machine.
2. **How often do marks really happen on two machines?** If the answer is
   "hardly ever", step 4 with its button may be all this needs.
3. **Are the lines either side enough to send a star on an unknown track?** (§ 8)
4. **What makes the `d` tag?** § 5 uses the user's secret key, but the suite has
   phones sign only through the remote signer, which never gives the key out. A
   phone could not find the same record. It needs a secret both can have, such as
   one made once and stored encrypted to yourself. Settle it before step 4.
