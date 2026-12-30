//! The text as paragraphs of words. Each word keeps its time and how sure the recognizer was, so the screen can show
//! timestamps and mark words to check. Recognition adds to the open session at the end; the user edits a paragraph
//! at a time. Every change the user makes can be undone.

/// A word. `text` "\n" is a line break inside a paragraph.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    /// Seconds from the start of the recording or file.
    pub t: f32,
    pub end: f32,
    /// 0..1; words the user typed or confirmed are 1.
    pub conf: f32,
    /// No space before it.
    pub join: bool,
    /// Which audio file it came from (0: dictation or typed): its audio can be played while that file is the last.
    pub src: u32,
}

impl Word {
    fn typed(text: &str) -> Word {
        Word { text: text.into(), t: 0.0, end: 0.0, conf: 1.0, join: false, src: 0 }
    }

    pub fn is_break(&self) -> bool {
        self.text == "\n"
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Para {
    /// Where the paragraph starts in the audio file (shown in the margin); None for dictation.
    pub time: Option<f32>,
    pub words: Vec<Word>,
}

impl Para {
    pub fn text(&self) -> String {
        let mut s = String::new();
        for w in &self.words {
            if w.is_break() {
                s.push('\n');
                continue;
            }
            if !s.is_empty() && !s.ends_with('\n') && !w.join {
                s.push(' ');
            }
            s.push_str(&w.text);
        }
        s
    }
}

/// Below this, a word is one to check.
pub const UNSURE: f32 = 0.25;

/// A recording or file being added at the end.
#[derive(Clone, Debug)]
struct Session {
    /// Its first paragraph.
    from: usize,
    /// Paragraphs get start times (files).
    timed: bool,
    /// The user changed its text: a later rewrite by the recognizer (language switch) must not undo that.
    edited: bool,
    src: u32,
}

const UNDO_MAX: usize = 100;

#[derive(Default)]
pub struct Doc {
    pub paras: Vec<Para>,
    sess: Option<Session>,
    undo: Vec<Vec<Para>>,
    redo: Vec<Vec<Para>>,
}

/// Where a word is: paragraph, word.
pub type At = (usize, usize);

impl Doc {
    pub fn is_empty(&self) -> bool {
        self.paras.iter().all(|p| p.words.is_empty())
    }

    pub fn text(&self) -> String {
        self.paras.iter().filter(|p| !p.words.is_empty()).map(Para::text).collect::<Vec<_>>().join("\n\n")
    }


    fn snapshot(&mut self) {
        self.undo.push(self.paras.clone());
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(p) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.paras, p));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(p) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.paras, p));
        true
    }

    // --- recognition

    /// A recording or file starts: a new paragraph after the text. One undo step takes the whole session away.
    pub fn begin(&mut self, timed: bool, src: u32) {
        self.snapshot();
        self.trim_empty();
        self.paras.push(Para::default());
        self.sess = Some(Session { from: self.paras.len() - 1, timed, edited: false, src });
    }

    pub fn end(&mut self) {
        self.sess = None;
        self.trim_empty();
    }


    /// The paragraph recognition writes into (not to be edited meanwhile).
    pub fn live_para(&self) -> Option<usize> {
        self.sess.as_ref().map(|_| self.paras.len().saturating_sub(1))
    }

    fn trim_empty(&mut self) {
        while self.paras.last().is_some_and(|p| p.words.is_empty()) && self.paras.len() > self.sess.as_ref().map_or(0, |s| s.from + 1) {
            self.paras.pop();
        }
    }

    /// Final words from the recognizer, at the end. "\n\n" starts a paragraph, "\n" breaks the line.
    pub fn add(&mut self, ws: &[tinyasr::Word]) {
        if self.sess.is_none() {
            self.begin(false, 0);
        }
        let timed = self.sess.as_ref().is_some_and(|s| s.timed);
        let src = self.sess.as_ref().map_or(0, |s| s.src);
        for w in ws {
            let t = w.text.as_str();
            if t.starts_with("\n\n") || (t.starts_with('\n') && self.paras.last().is_some_and(|p| p.words.is_empty())) {
                if self.paras.last().is_some_and(|p| !p.words.is_empty()) {
                    self.paras.push(Para::default());
                }
                continue;
            }
            if t.starts_with('\n') {
                self.paras.last_mut().unwrap().words.push(Word { text: "\n".into(), t: w.start, end: w.start, conf: 1.0, join: true, src });
                continue;
            }
            if t.trim().is_empty() {
                continue;
            }
            let p = self.paras.last_mut().unwrap();
            if p.words.is_empty() && timed {
                p.time = Some(w.start);
            }
            p.words.push(Word { text: t.trim().to_string(), t: w.start, end: w.end, conf: w.conf, join: w.join, src });
        }
    }

    /// The recognizer rewrote the session (language switch, paragraphs): its text becomes `ws`, unless the user has
    /// edited it meanwhile; then theirs stays.
    pub fn replace(&mut self, ws: &[tinyasr::Word]) {
        match &self.sess {
            Some(s) if !s.edited => {
                let from = s.from;
                self.paras.truncate(from);
                self.paras.push(Para::default());
                self.add(ws);
            }
            Some(_) => {}
            None => self.add(ws),
        }
    }

    // --- the user's changes

    /// Paragraph `i` now reads `s` (blank lines split it). Words that stayed keep their time and marks.
    pub fn set_para(&mut self, i: usize, s: &str) {
        if i >= self.paras.len() || self.paras[i].text() == s {
            return;
        }
        self.snapshot();
        self.touch(i);
        let old = std::mem::take(&mut self.paras[i]);
        let mut parts: Vec<Para> = s
            .replace("\r\n", "\n")
            .split("\n\n")
            .map(|b| b.trim_matches('\n'))
            .filter(|b| !b.trim().is_empty())
            .map(|b| Para { time: None, words: tokens(b) })
            .collect();
        // keep what did not change: time, confidence
        let all_new: Vec<&mut Word> = parts.iter_mut().flat_map(|p| p.words.iter_mut()).collect();
        keep_marks(&old.words, all_new);
        if let Some(first) = parts.first_mut() {
            first.time = old.time;
        }
        let n = parts.len();
        self.paras.splice(i..=i, parts);
        if n == 0 && self.paras.is_empty() {
            self.paras.push(Para::default());
        }
        if let Some(s) = self.sess.as_mut() {
            if i < s.from {
                s.from = (s.from + n).saturating_sub(1);
            }
        }
    }

    /// A paragraph at the end for the user to type into; its index.
    pub fn new_para(&mut self) -> usize {
        if self.paras.last().is_none_or(|p| !p.words.is_empty()) || self.sess.is_some() {
            self.paras.push(Para::default());
        }
        self.paras.len() - 1
    }

    /// Drop empty paragraphs the user left (not the session's).
    pub fn tidy(&mut self) {
        let from = self.sess.as_ref().map(|s| s.from);
        let mut k = 0;
        let mut removed_before = 0;
        self.paras.retain(|p| {
            let keep = !p.words.is_empty() || from.is_some_and(|f| k >= f);
            if !keep && from.is_some_and(|f| k < f) {
                removed_before += 1;
            }
            k += 1;
            keep
        });
        if let Some(s) = self.sess.as_mut() {
            s.from -= removed_before;
        }
    }

    fn touch(&mut self, i: usize) {
        if let Some(s) = self.sess.as_mut() {
            if i >= s.from {
                s.edited = true;
            }
        }
    }

    pub fn clear(&mut self) {
        if self.is_empty() {
            return;
        }
        self.snapshot();
        self.paras.clear();
        self.sess = None;
    }

    // --- words to check

    pub fn unsure(&self) -> Vec<At> {
        let mut v = Vec::new();
        for (pi, p) in self.paras.iter().enumerate() {
            for (wi, w) in p.words.iter().enumerate() {
                if w.conf < UNSURE && !w.is_break() {
                    v.push((pi, wi));
                }
            }
        }
        v
    }

    pub fn word(&self, at: At) -> Option<&Word> {
        self.paras.get(at.0).and_then(|p| p.words.get(at.1))
    }

    /// The unsure words that read like the one at `at`.
    pub fn same_unsure(&self, at: At) -> Vec<At> {
        let Some(w) = self.word(at) else { return Vec::new() };
        let key = bare(&w.text);
        self.unsure().into_iter().filter(|&a| self.word(a).is_some_and(|x| bare(&x.text) == key)).collect()
    }

    /// Write `new` for the word at each of `ats` (punctuation around the old word stays); they are then sure.
    pub fn correct(&mut self, ats: &[At], new: &str) {
        let new = new.trim();
        if ats.is_empty() {
            return;
        }
        self.snapshot();
        for &(pi, wi) in ats {
            self.touch(pi);
            if let Some(w) = self.paras.get_mut(pi).and_then(|p| p.words.get_mut(wi)) {
                if !new.is_empty() {
                    let (pre, _, post) = split_punct(&w.text);
                    w.text = format!("{pre}{new}{post}");
                }
                w.conf = 1.0;
            }
        }
        // a correction to nothing removes the words
        if new.is_empty() {
            let mut ats = ats.to_vec();
            ats.sort();
            for &(pi, wi) in ats.iter().rev() {
                self.paras[pi].words.remove(wi);
            }
        }
    }

    /// The words at `ats` are right as they are.
    pub fn accept(&mut self, ats: &[At]) {
        if ats.is_empty() {
            return;
        }
        self.snapshot();
        for &(pi, wi) in ats {
            if let Some(w) = self.paras.get_mut(pi).and_then(|p| p.words.get_mut(wi)) {
                w.conf = 1.0;
            }
        }
    }

    // --- find and replace

    pub fn count(&self, q: &str) -> usize {
        if q.is_empty() {
            return 0;
        }
        self.paras.iter().map(|p| p.text().matches(q).count()).sum()
    }

    /// Every `q` becomes `r`; one undo step.
    pub fn replace_all(&mut self, q: &str, r: &str) -> usize {
        let n = self.count(q);
        if n == 0 {
            return 0;
        }
        self.snapshot();
        let undo = self.undo.len();
        for i in (0..self.paras.len()).rev() {
            let t = self.paras[i].text();
            if t.contains(q) {
                self.set_para(i, &t.replace(q, r));
            }
        }
        self.undo.truncate(undo); // the paragraphs' own steps: one step for all
        n
    }
}

/// Words of typed text (a line break is a word "\n").
fn tokens(s: &str) -> Vec<Word> {
    let mut v = Vec::new();
    for (k, line) in s.split('\n').enumerate() {
        if k > 0 {
            v.push(Word { text: "\n".into(), t: 0.0, end: 0.0, conf: 1.0, join: true, src: 0 });
        }
        v.extend(line.split_whitespace().map(Word::typed));
    }
    v
}

/// Words that are in both, in order (longest common subsequence), take the old word's time and confidence.
fn keep_marks(old: &[Word], mut new: Vec<&mut Word>) {
    let (n, m) = (old.len(), new.len());
    if n == 0 || m == 0 || n * m > 4_000_000 {
        return;
    }
    let mut l = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            l[at(i, j)] = if old[i].text == new[j].text { l[at(i + 1, j + 1)] + 1 } else { l[at(i + 1, j)].max(l[at(i, j + 1)]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i].text == new[j].text {
            let w = &mut new[j];
            (w.t, w.end, w.conf, w.join, w.src) = (old[i].t, old[i].end, old[i].conf, old[i].join, old[i].src);
            i += 1;
            j += 1;
        } else if l[at(i + 1, j)] >= l[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Punctuation before, the word, punctuation after.
pub fn split_punct(s: &str) -> (&str, &str, &str) {
    let is_p = |c: char| !c.is_alphanumeric() && !is_mark(c);
    let start = s.char_indices().find(|&(_, c)| !is_p(c)).map_or(s.len(), |(i, _)| i);
    let end = s.char_indices().rev().find(|&(_, c)| !is_p(c)).map_or(start, |(i, c)| i + c.len_utf8());
    if start >= end {
        return ("", s, "");
    }
    (&s[..start], &s[start..end], &s[end..])
}

/// Combining signs (Indic vowel signs and virama are not alphanumeric to Rust).
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x0900..=0x0DFF | 0x200C | 0x200D)
}

/// The word without punctuation around it.
pub fn bare(s: &str) -> &str {
    split_punct(s).1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, s: f32, conf: f32) -> tinyasr::Word {
        tinyasr::Word { text: t.into(), start: s, end: s + 0.3, join: false, conf }
    }

    #[test]
    fn sessions_and_paragraphs() {
        let mut d = Doc::default();
        d.begin(true, 1);
        d.add(&[w("அனைவருக்கும்", 0.5, 0.9), w("வணக்கம்.", 1.0, 0.9)]);
        d.add(&[w("\n\n", 134.0, 1.0), w("கடந்த", 134.2, 0.9), w("விலவாசி", 135.0, 0.2), w("\n", 136.0, 1.0), w("உயர்ந்து.", 136.0, 0.9)]);
        d.end();
        assert_eq!(d.paras.len(), 2);
        assert_eq!(d.paras[0].time, Some(0.5));
        assert_eq!(d.paras[1].time, Some(134.2));
        assert_eq!(d.text(), "அனைவருக்கும் வணக்கம்.\n\nகடந்த விலவாசி\nஉயர்ந்து.");
        assert_eq!(d.unsure(), vec![(1, 1)]);
        // a dictation after it is a new paragraph, without time; one undo removes it
        d.begin(false, 0);
        d.add(&[w("இன்று", 0.0, 0.9)]);
        d.end();
        assert_eq!(d.paras.len(), 3);
        assert_eq!(d.paras[2].time, None);
        assert!(d.undo());
        assert_eq!(d.paras.len(), 2);
        assert!(d.redo());
        assert_eq!(d.paras.len(), 3);
    }

    #[test]
    fn replace_unless_edited() {
        let mut d = Doc::default();
        d.begin(false, 0);
        d.add(&[w("one", 0.0, 0.9), w("\n\n", 1.0, 1.0), w("two", 1.0, 0.9)]);
        d.replace(&[w("uno", 0.0, 0.9)]);
        assert_eq!(d.text(), "uno");
        d.add(&[w("\n\n", 1.0, 1.0), w("dos", 1.0, 0.9)]);
        d.set_para(0, "UNO");
        d.replace(&[w("eins", 0.0, 0.9)]);
        assert_eq!(d.text(), "UNO\n\ndos"); // the user's edit stays
    }

    #[test]
    fn edit_keeps_marks() {
        let mut d = Doc::default();
        d.begin(true, 1);
        d.add(&[w("a", 1.0, 0.9), w("bad", 2.0, 0.1), w("c.", 3.0, 0.9)]);
        d.end();
        d.set_para(0, "a bad new c.\n\nnext para");
        assert_eq!(d.paras.len(), 2);
        assert_eq!(d.paras[0].time, Some(1.0));
        assert_eq!(d.paras[0].words[1].conf, 0.1); // unchanged word keeps its mark
        assert_eq!(d.paras[0].words[1].t, 2.0);
        assert_eq!(d.paras[0].words[2].conf, 1.0); // typed
        assert_eq!(d.paras[1].text(), "next para");
        d.set_para(1, "");
        assert_eq!(d.paras.len(), 1);
        assert!(d.undo() && d.undo());
        assert_eq!(d.text(), "a bad c.");
    }

    #[test]
    fn correct_and_find() {
        let mut d = Doc::default();
        d.begin(false, 0);
        d.add(&[w("விலவாசி", 1.0, 0.2), w("உயர்ந்து.", 2.0, 0.9), w("\n\n", 3.0, 1.0), w("இந்த", 3.0, 0.9), w("விலவாசி,", 4.0, 0.2)]);
        d.end();
        let same = d.same_unsure((0, 0));
        assert_eq!(same, vec![(0, 0), (1, 1)]);
        d.correct(&same, "விலைவாசி");
        assert_eq!(d.text(), "விலைவாசி உயர்ந்து.\n\nஇந்த விலைவாசி,");
        assert!(d.unsure().is_empty());
        assert_eq!(d.count("விலைவாசி"), 2);
        assert_eq!(d.replace_all("இந்த", "அந்த"), 1);
        assert_eq!(d.text(), "விலைவாசி உயர்ந்து.\n\nஅந்த விலைவாசி,");
        assert!(d.undo());
        assert_eq!(d.text(), "விலைவாசி உயர்ந்து.\n\nஇந்த விலைவாசி,");
        assert!(d.undo());
        assert_eq!(d.unsure().len(), 2);
    }

    #[test]
    fn punctuation() {
        assert_eq!(split_punct("விலவாசி,"), ("", "விலவாசி", ","));
        assert_eq!(split_punct("“படிச்ச”."), ("“", "படிச்ச", "”."));
        assert_eq!(split_punct("..."), ("", "...", ""));
        assert_eq!(bare("கிடைத்தது."), "கிடைத்தது");
    }

    #[test]
    fn clear_undo() {
        let mut d = Doc::default();
        d.begin(false, 0);
        d.add(&[w("x", 0.0, 1.0)]);
        d.end();
        d.clear();
        assert!(d.is_empty());
        assert!(d.undo());
        assert_eq!(d.text(), "x");
    }
}
