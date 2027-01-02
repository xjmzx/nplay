//! Which of two copies of a tracklist or playlist to keep (docs/my-listening.md).
//! No files and no database here: this is the part that could lose work.
//!
//! Every saved copy is a `Version`, and carries the ids of the ones it came
//! from. So nplay can tell a copy that is merely older from one changed on both
//! sides, over any number of devices and without trusting their clocks.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Version {
    pub id: String,
    /// The versions this one came from, the oldest first.
    #[serde(default)]
    pub after: Vec<String>,
    pub text: String,
}

/// How many earlier texts a file brings along. With three devices or more, the
/// last version two of them share may be one that a third made.
pub const PAST: usize = 8;

/// FNV-1a, 128 bits: the same on every device, and nobody is out to forge one.
pub fn id_of(parts: &[&str]) -> String {
    let mut h: u128 = 0x6c62272e07bb014262b821756295c58d;
    for p in parts {
        for b in p.bytes().chain([0]) {
            h = (h ^ b as u128).wrapping_mul(0x0000000001000000000000000000013b);
        }
    }
    format!("{h:032x}")
}

impl Version {
    /// One that comes from nothing known. Equal texts get equal ids, so two
    /// devices that began with the same file know it.
    pub fn first(text: &str) -> Self {
        Version { id: id_of(&[text]), after: Vec::new(), text: text.into() }
    }

    /// This one, changed.
    pub fn then(&self, text: &str) -> Self {
        let mut after = self.after.clone();
        after.push(self.id.clone());
        Version { id: id_of(&[text, &self.id]), after, text: text.into() }
    }

    /// Both settled as `text`: neither will be taken for news again.
    pub fn settled(&self, other: &Version, text: &str) -> Self {
        let mut after = self.after.clone();
        after.push(self.id.clone());
        for id in other.after.iter().chain([&other.id]) {
            if !after.contains(id) {
                after.push(id.clone());
            }
        }
        // In one order, so that the same settlement on two devices is one version.
        let (a, b) = if self.id < other.id { (&self.id, &other.id) } else { (&other.id, &self.id) };
        Version { id: id_of(&[text, a, b]), after, text: text.into() }
    }

    fn knows(&self, id: &str) -> bool {
        self.id == id || self.after.iter().any(|a| a == id)
    }
}

/// Why nplay can't choose.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// They have nothing in common to compare with.
    NoBase,
    /// One track has another time on each.
    SameTrack,
    /// The tracks themselves differ.
    Lines,
    /// Put together, the times would be out of order.
    Order,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Same,
    /// Theirs is older, or says nothing.
    Keep,
    Take,
    /// Both changed: this has both sets of changes.
    Both(String),
    Ask(Why),
}

/// What to do with `theirs`. `text_of` gives the text of a version seen before.
pub fn compare(
    mine: &Version,
    theirs: &Version,
    same: impl Fn(&str, &str) -> bool,
    empty: impl Fn(&str) -> bool,
    text_of: impl Fn(&str) -> Option<String>,
    merge: impl Fn(&str, &str, &str) -> Result<String, Why>,
) -> Step {
    if mine.id == theirs.id || same(&mine.text, &theirs.text) {
        return Step::Same;
    }
    // An empty list is a device that has nothing, never a wish to delete.
    if empty(&theirs.text) {
        return Step::Keep;
    }
    if empty(&mine.text) {
        return Step::Take;
    }
    // The last version both have been through.
    let base = mine.after.iter().chain([&mine.id]).rev().find(|id| theirs.knows(id));
    let Some(base) = base else { return Step::Ask(Why::NoBase) };
    if *base == mine.id {
        return Step::Take;
    }
    if *base == theirs.id {
        return Step::Keep;
    }
    let Some(base) = text_of(base) else { return Step::Ask(Why::NoBase) };
    if same(&base, &mine.text) {
        return Step::Take;
    }
    if same(&base, &theirs.text) {
        return Step::Keep;
    }
    match merge(&base, &mine.text, &theirs.text) {
        Ok(text) if same(&text, &mine.text) => Step::Keep,
        Ok(text) => Step::Both(text),
        Err(why) => Step::Ask(why),
    }
}

// --- Tracklists (schema/ndj-v1.md), read as src/lib/ndj.ts does --------------

#[derive(Debug, PartialEq, Clone)]
pub struct Ndj {
    headers: Vec<String>,
    /// Milliseconds, or none while not timed; and the line.
    cues: Vec<(Option<u64>, String)>,
}

/// `[mm:ss.xx]`, `[h:mm:ss]` and the like, and what follows it.
fn stamp(line: &str) -> Option<(u64, &str)> {
    let (inside, rest) = line.strip_prefix('[')?.split_once(']')?;
    let (whole, part) = inside.split_once('.').map_or((inside, None), |(w, p)| (w, Some(p)));
    let digits = |s: &str, max: usize| {
        ((1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().ok())?
    };
    let nums: Vec<&str> = whole.split(':').collect();
    let secs = match nums[..] {
        [m, s] => digits(m, 3)? * 60 + digits(s, 2)?,
        [h, m, s] => digits(h, 2)? * 3600 + digits(m, 3)? * 60 + digits(s, 2)?,
        _ => return None,
    };
    let ms = match part {
        Some(p) => digits(p, 3)? * 10u64.pow(3 - p.len() as u32),
        None => 0,
    };
    Some((secs * 1000 + ms, rest.trim_start()))
}

fn is_header(line: &str) -> bool {
    let inside = line.strip_prefix('[').and_then(|l| l.strip_suffix(']'));
    inside.and_then(|i| i.split_once(':')).is_some_and(|(name, _)| {
        let mut c = name.chars();
        c.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '#')
            && c.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '#')
    })
}

pub fn parse_ndj(text: &str) -> Ndj {
    let mut doc = Ndj { headers: Vec::new(), cues: Vec::new() };
    for line in text.trim_start_matches('\u{feff}').split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()) {
        if let Some((t, rest)) = stamp(line) {
            doc.cues.push((Some(t), rest.to_string()));
        } else if doc.cues.is_empty() && is_header(line) {
            doc.headers.push(line.to_string());
        } else {
            doc.cues.push((None, line.to_string()));
        }
    }
    doc
}

fn format_ndj(doc: &Ndj) -> String {
    let mut out: String = doc.headers.iter().map(|h| format!("{h}\n")).collect();
    if !out.is_empty() {
        out.push('\n');
    }
    for (t, text) in &doc.cues {
        if let Some(t) = t {
            let cs = (t + 5) / 10;
            out.push_str(&format!("[{:02}:{:02}.{:02}]", cs / 6000, cs / 100 % 60, cs % 100));
        }
        out.push_str(text);
        out.push('\n');
    }
    out
}

pub fn same_ndj(a: &str, b: &str) -> bool {
    parse_ndj(a) == parse_ndj(b)
}

pub fn empty_ndj(text: &str) -> bool {
    parse_ndj(text).cues.is_empty()
}

/// Tracks with a time, and all of them.
pub fn timed(text: &str) -> (usize, usize) {
    let doc = parse_ndj(text);
    (doc.cues.iter().filter(|(t, _)| t.is_some()).count(), doc.cues.len())
}

/// The times marked on both sides since `base`.
pub fn merge_ndj(base: &str, mine: &str, theirs: &str) -> Result<String, Why> {
    fn pick<T: PartialEq + Clone>(base: &T, mine: &T, theirs: &T) -> Option<T> {
        if mine == theirs || theirs == base {
            Some(mine.clone())
        } else {
            (mine == base).then(|| theirs.clone())
        }
    }
    let (base, mine, theirs) = (parse_ndj(base), parse_ndj(mine), parse_ndj(theirs));
    let lines = |d: &Ndj| d.cues.iter().map(|(_, l)| l.clone()).collect::<Vec<_>>();
    if lines(&base) != lines(&mine) || lines(&base) != lines(&theirs) {
        return Err(Why::Lines);
    }
    let headers = pick(&base.headers, &mine.headers, &theirs.headers).ok_or(Why::Lines)?;
    let mut cues = Vec::with_capacity(mine.cues.len());
    for (i, (m, line)) in mine.cues.iter().enumerate() {
        let t = pick(&base.cues[i].0, m, &theirs.cues[i].0).ok_or(Why::SameTrack)?;
        cues.push((t, line.clone()));
    }
    let times: Vec<u64> = cues.iter().filter_map(|(t, _)| *t).collect();
    if times.windows(2).any(|w| w[1] <= w[0]) {
        return Err(Why::Order);
    }
    Ok(format_ndj(&Ndj { headers, cues }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// A device: what it has now, and every text it has seen.
    #[derive(Clone)]
    struct Device {
        now: Version,
        seen: HashMap<String, String>,
    }

    impl Device {
        fn with(text: &str) -> Self {
            let now = Version::first(text);
            Device { seen: HashMap::from([(now.id.clone(), now.text.clone())]), now }
        }
        fn edit(&mut self, text: &str) {
            self.hold(self.now.then(text));
        }
        fn hold(&mut self, v: Version) {
            self.seen.insert(v.id.clone(), v.text.clone());
            self.now = v;
        }
        /// As saved: with the last of the earlier texts.
        fn save(&self) -> (Version, HashMap<String, String>) {
            let past = self.now.after.iter().rev().take(PAST);
            (self.now.clone(), past.filter_map(|id| Some((id.clone(), self.seen.get(id)?.clone()))).collect())
        }
        fn load_saved(&mut self, (file, past): &(Version, HashMap<String, String>)) -> Step {
            self.seen.extend(past.clone());
            self.load(file)
        }
        fn load(&mut self, file: &Version) -> Step {
            let step = compare(&self.now, file, same_ndj, empty_ndj, |id| self.seen.get(id).cloned(), merge_ndj);
            self.seen.insert(file.id.clone(), file.text.clone());
            match &step {
                Step::Same if self.now.id != file.id => self.hold(self.now.settled(file, &self.now.text.clone())),
                Step::Take => self.hold(file.clone()),
                Step::Both(t) => self.hold(self.now.settled(file, t)),
                _ => {}
            }
            step
        }
    }

    /// Three tracks, with these times.
    fn mix(t: [&str; 3]) -> String {
        let line = |t: &str, l: &str| if t.is_empty() { format!("{l}\n") } else { format!("[{t}]{l}\n") };
        format!("[ar:X]\n\n{}{}{}", line(t[0], "a - one"), line(t[1], "b - two"), line(t[2], "c - three"))
    }

    #[test]
    fn a_phone_with_one_mark_does_not_erase_an_evening() {
        let mut pc = Device::with(&mix(["", "", ""]));
        let mut phone = pc.clone();
        phone.edit(&mix(["", "", "20:00.00"]));
        pc.edit(&mix(["00:01.00", "05:00.00", ""]));
        assert!(matches!(pc.load(&phone.now), Step::Both(_)));
        assert_eq!(pc.now.text, mix(["00:01.00", "05:00.00", "20:00.00"]));
        // And back: the phone takes it whole, and both are at rest.
        assert_eq!(phone.load(&pc.now), Step::Take);
        assert_eq!((phone.load(&pc.now), pc.load(&phone.now)), (Step::Same, Step::Same));
    }

    #[test]
    fn an_older_copy_never_wins_however_late_it_comes() {
        let mut pc = Device::with(&mix(["", "", ""]));
        let old = pc.now.clone();
        pc.edit(&mix(["00:01.00", "", ""]));
        let older = pc.now.clone();
        pc.edit(&mix(["00:02.00", "05:00.00", ""]));
        assert_eq!((pc.load(&old), pc.load(&older)), (Step::Keep, Step::Keep));
        // Nor does one that was gone back from.
        pc.edit(&mix(["00:01.00", "", ""]));
        pc.edit(&mix(["", "", ""]));
        assert_eq!(pc.load(&older), Step::Keep);
        assert_eq!(pc.now.text, mix(["", "", ""]));
    }

    #[test]
    fn one_side_changed_is_taken_removals_too() {
        let mut pc = Device::with(&mix(["00:01.00", "05:00.00", ""]));
        let mut phone = pc.clone();
        phone.edit(&mix(["00:01.00", "", ""]));
        assert_eq!(pc.load(&phone.now), Step::Take);
        assert_eq!(pc.now.text, mix(["00:01.00", "", ""]));
    }

    #[test]
    fn what_cannot_be_settled_is_asked_and_left_alone() {
        let begin = mix(["00:01.00", "05:00.00", ""]);
        let on_both = |a: String, b: String| {
            let mut pc = Device::with(&begin);
            let mut phone = pc.clone();
            pc.edit(&a);
            phone.edit(&b);
            let step = pc.load(&phone.now);
            assert_eq!(pc.now.text, a, "nothing changed");
            step
        };
        assert_eq!(on_both(mix(["00:02.00", "05:00.00", ""]), mix(["00:03.00", "05:00.00", ""])), Step::Ask(Why::SameTrack));
        // A time moved on one and taken away on the other.
        assert_eq!(on_both(mix(["00:02.00", "05:00.00", ""]), mix(["", "05:00.00", ""])), Step::Ask(Why::SameTrack));
        assert_eq!(on_both(mix(["00:02.00", "05:00.00", ""]), begin.replace("two", "2")), Step::Ask(Why::Lines));
        assert_eq!(on_both(mix(["00:01.00", "09:00.00", ""]), mix(["00:01.00", "05:00.00", "07:00.00"])), Step::Ask(Why::Order));
        let mut a = Device::with(&mix(["00:01.00", "", ""]));
        assert_eq!(a.load(&Version::first(&mix(["", "05:00.00", ""]))), Step::Ask(Why::NoBase));
    }

    #[test]
    fn once_settled_it_is_not_asked_again() {
        let mut pc = Device::with(&mix(["00:01.00", "", ""]));
        let mut phone = Device::with(&mix(["00:09.00", "", ""]));
        assert_eq!(pc.load(&phone.now), Step::Ask(Why::NoBase));
        // "Keep mine".
        pc.hold(pc.now.settled(&phone.now, &pc.now.text.clone()));
        assert_eq!(pc.load(&phone.now), Step::Keep);
        assert_eq!(phone.load(&pc.now), Step::Take);
        // A later mark on the phone joins without a question.
        phone.edit(&mix(["00:01.00", "", "20:00.00"]));
        pc.edit(&mix(["00:01.00", "05:00.00", ""]));
        assert!(matches!(pc.load(&phone.now), Step::Both(_)));
    }

    #[test]
    fn nothing_is_never_a_deletion() {
        let mut pc = Device::with(&mix(["00:01.00", "", ""]));
        let mut phone = pc.clone();
        for nothing in ["", "[ar:X]\n\n"] {
            phone.edit(nothing);
            assert_eq!(pc.load(&phone.now), Step::Keep);
        }
        assert_eq!(phone.load(&pc.now), Step::Take);
    }

    #[test]
    fn two_that_began_with_the_same_file_know_it() {
        let mut pc = Device::with(&mix(["", "", ""]));
        let mut mac = Device::with(&mix(["", "", ""]));
        mac.edit(&mix(["00:01.00", "", ""]));
        pc.edit(&mix(["", "05:00.00", ""]));
        assert!(matches!(pc.load(&mac.now), Step::Both(_)));
    }

    /// Any order of marking and carrying files between three devices: a mark
    /// that nobody took away is never lost, and all end up alike.
    #[test]
    fn marks_survive_any_order_of_sync() {
        let n = 12;
        let blank: String = (0..n).map(|i| format!("a - {i}\n")).collect();
        let with = |text: &str, i: usize| {
            let mut doc = parse_ndj(text);
            doc.cues[i].0 = Some((i as u64 + 1) * 60_000);
            format_ndj(&doc)
        };
        let mut seed: u64 = 7;
        let mut next = |below: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % below
        };
        for round in 0..400 {
            let mut d = vec![Device::with(&blank); 3];
            // Files lying about, some of them old.
            let mut files = Vec::new();
            let mut marked = HashSet::new();
            for _ in 0..30 {
                let who = next(3);
                match next(3) {
                    0 => {
                        let i = next(n);
                        if parse_ndj(&d[who].now.text).cues[i].0.is_none() {
                            let t = with(&d[who].now.text, i);
                            d[who].edit(&t);
                            marked.insert(i);
                        }
                    }
                    1 => files.push(d[who].save()),
                    _ if !files.is_empty() => {
                        let f = files[next(files.len())].clone();
                        let step = d[who].load_saved(&f);
                        assert!(!matches!(step, Step::Ask(_)), "round {round}: {step:?}");
                    }
                    _ => {}
                }
            }
            for _ in 0..2 {
                for (a, b) in [(0, 1), (1, 2), (2, 0), (1, 0)] {
                    let f = d[a].save();
                    d[b].load_saved(&f);
                }
            }
            for x in &d {
                let has: HashSet<usize> =
                    parse_ndj(&x.now.text).cues.iter().enumerate().filter(|(_, c)| c.0.is_some()).map(|(i, _)| i).collect();
                assert_eq!(has, marked, "round {round}");
            }
        }
    }

    #[test]
    fn a_tracklist_reads_and_writes_as_in_the_app() {
        let t = "\u{feff}[ar:X: Y]\r\n[00:01.5]a\r\n[1:02:03]b\n[72:30.256]c\nd\n[late:header]\n[ab:cd.ef]x\n";
        let doc = parse_ndj(t);
        assert_eq!(doc.headers, ["[ar:X: Y]"]);
        let times: Vec<_> = doc.cues.iter().map(|c| c.0).collect();
        assert_eq!(times, [Some(1500), Some(3_723_000), Some(4_350_256), None, None, None]);
        assert_eq!(format_ndj(&doc).lines().nth(4), Some("[72:30.26]c"));
        assert!(same_ndj("a\n\nb", "a\r\nb\r\n") && !same_ndj("a\nb", "b\na"));
        assert_eq!(timed(t), (3, 6));
    }
}
