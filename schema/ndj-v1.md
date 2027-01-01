# ndj — tracklists for DJ mixes — v1

An `.ndj` file says which track is playing at which point of a mix. It is a
plain text file **beside the audio, with the same name**:

```
01 - Rob Hall - Vacant-Engaged.mp3
01 - Rob Hall - Vacant-Engaged.ndj
```

The audio is never cut, re-encoded or tagged.

## Shape

```
[ar:Rob Hall]
[ti:Vacant/Engaged]

[00:00.00]mr 76ix - games people play
[03:12.40]sounguarehouse - skreetbeet
machinedrum - machinedrum (brothomstates remix)
nmb allstars - bug ep track 4
```

- **One track per line, in the order played.** The order of the lines is the
  order of the mix.
- **The time is where the track comes in**, in front of the line, as
  `[mm:ss.xx]`. Minutes run past 59: 72 and a half minutes is `[72:30.00]`.
- **A line without a time is a track not timed yet.** It is still in the list,
  in its place. A file with no times at all is valid: that is how one starts.
- The rest of the line is free text. **Write `artist - title` where both are
  known**; a reader may then divide it at the first ` - ` (a hyphen with a space
  either side). A line without one is shown whole: edits, white labels and
  unknowns have to fit too.
- A reader should also take a long dash (`–`, `—`) with a space or tab on at
  least one side, which is what text copied from a web page often has. Not a tab
  alone, a comma, a colon or a slash: those belong to names and track lengths.
- **Headers** (`[ar:…]`, `[ti:…]` and any other `[name:…]`) may come before the
  first track. Keep the ones you do not know.
- UTF-8, one line ending style, blank lines ignored.

## What a time means

**The point where you can tell the new track has come in**, by ear. Mixes blend,
so it is a place to jump to, not an edit point. A track counts as playing until
the next timed one starts; nothing says when it really ends.

## Rules for readers

- Also accept `[h:mm:ss]` and `[h:mm:ss.xx]`. Three numbers are always hours,
  minutes and seconds.
- Times should increase down the file. If they do not, say so, and still show
  the list.
- If tracks without a time follow the current one, any of them may be what is
  heard. Do not claim more than the file does.
- A missing file is normal, not an error.

## Rules for writers

- Write `[mm:ss.xx]`, never hours.
- Refuse a time that is out of order or past the end of the audio.
- Write to a temporary file and rename it, so a crash cannot lose the times.

## Next to `.lrc`

The line format is that of `.lrc` lyrics on purpose: a fully timed `.ndj`
renamed to `.lrc` works in players that show synced lyrics. It has its own
extension because lyrics readers drop lines without a time, and read
`[01:12:30]` as one minute twelve.

## Not in v1

Links to ndisc releases, end times, confidence, and writing chapters into the
audio file.
