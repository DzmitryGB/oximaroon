//! Formatting that changes inside one text: stretches of the text with their own font, size,
//! weight, slant, letter spacing, underline or strikethrough.
//!
//! A [`TextStyle`] holds the formatting of the whole text and, on top of it, a list of [`Run`]s:
//! byte ranges that override some of those properties. Every function here keeps that list tidy
//! (sorted, without overlaps, without runs that say nothing, with neighbours that say the same
//! thing merged) so equal formatting always looks equal. Byte offsets are on character
//! boundaries; anything that is not (a damaged file) is ignored when laying out.

use serde::{Deserialize, Serialize};

use crate::TextStyle;

/// The most runs a text keeps; the rest are ignored.
pub const MAX_RUNS: usize = 2000;

/// Where a stretch sits against the line: on it, raised and smaller, or lowered and smaller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Baseline {
    #[default]
    Normal,
    Super,
    Sub,
}

/// How much smaller a superscript or subscript is drawn than the text around it.
pub const SCRIPT_SCALE: f64 = 0.7;

/// The properties a run can override; `None` leaves the text's own value in force.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// The colour of the letters (and their underline) as red, green, blue, alpha; without one the
    /// object's own fill is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Baseline>,
}

/// A stretch of the text, as byte offsets `start..end`, with its own formatting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    #[serde(flatten)]
    pub style: RunStyle,
}

/// One formatting property and its value.
#[derive(Clone, Debug, PartialEq)]
pub enum Prop {
    Family(String),
    Size(f64),
    Weight(f32),
    Italic(bool),
    LetterSpacing(f64),
    Underline(bool),
    Strike(bool),
    /// A colour for the letters; `None` goes back to the object's fill.
    Color(Option<[u8; 4]>),
    Baseline(Baseline),
}

impl Prop {
    /// The value clamped to what layout accepts (a NaN or an absurd size would break it).
    pub fn sanitized(self) -> Prop {
        let finite =
            |x: f64, lo: f64, hi: f64, d: f64| if x.is_finite() { x.clamp(lo, hi) } else { d };
        match self {
            Prop::Size(x) => Prop::Size(finite(x, 1.0, 2000.0, 24.0)),
            Prop::Weight(x) => Prop::Weight(if x.is_finite() {
                x.clamp(1.0, 1000.0)
            } else {
                400.0
            }),
            Prop::LetterSpacing(x) => Prop::LetterSpacing(finite(x, -100.0, 500.0, 0.0)),
            other => other,
        }
    }
}

impl RunStyle {
    pub fn is_empty(&self) -> bool {
        *self == RunStyle::default()
    }

    pub fn set(&mut self, p: &Prop) {
        match p {
            Prop::Family(v) => self.family = Some(v.clone()),
            Prop::Size(v) => self.size = Some(*v),
            Prop::Weight(v) => self.weight = Some(*v),
            Prop::Italic(v) => self.italic = Some(*v),
            Prop::LetterSpacing(v) => self.letter_spacing = Some(*v),
            Prop::Underline(v) => self.underline = Some(*v),
            Prop::Strike(v) => self.strike = Some(*v),
            Prop::Color(v) => self.color = *v,
            Prop::Baseline(v) => self.baseline = Some(*v),
        }
    }

    /// Forget the override of the property `p` names (its value does not matter).
    pub fn unset(&mut self, p: &Prop) {
        match p {
            Prop::Family(_) => self.family = None,
            Prop::Size(_) => self.size = None,
            Prop::Weight(_) => self.weight = None,
            Prop::Italic(_) => self.italic = None,
            Prop::LetterSpacing(_) => self.letter_spacing = None,
            Prop::Underline(_) => self.underline = None,
            Prop::Strike(_) => self.strike = None,
            Prop::Color(_) => self.color = None,
            Prop::Baseline(_) => self.baseline = None,
        }
    }

    /// `other`'s overrides laid over these.
    pub fn overlay(&mut self, other: &RunStyle) {
        if other.family.is_some() {
            self.family.clone_from(&other.family);
        }
        self.size = other.size.or(self.size);
        self.weight = other.weight.or(self.weight);
        self.italic = other.italic.or(self.italic);
        self.letter_spacing = other.letter_spacing.or(self.letter_spacing);
        self.underline = other.underline.or(self.underline);
        self.strike = other.strike.or(self.strike);
        self.color = other.color.or(self.color);
        self.baseline = other.baseline.or(self.baseline);
    }

    /// Drop the overrides that say what `base` already says.
    fn without_defaults_of(mut self, base: &TextStyle) -> RunStyle {
        if self.family.as_deref() == Some(base.family.as_str()) {
            self.family = None;
        }
        if self.size.is_some_and(|v| v == base.size) {
            self.size = None;
        }
        if self.weight.is_some_and(|v| v == base.weight) {
            self.weight = None;
        }
        if self.italic == Some(base.italic) {
            self.italic = None;
        }
        if self
            .letter_spacing
            .is_some_and(|v| v == base.letter_spacing)
        {
            self.letter_spacing = None;
        }
        if self.underline == Some(base.underline) {
            self.underline = None;
        }
        if self.strike == Some(base.strike) {
            self.strike = None;
        }
        if self.baseline == Some(Baseline::Normal) {
            self.baseline = None;
        }
        self
    }
}

/// A byte range of the text and what it overrides.
type Piece = (usize, usize, RunStyle);

fn prev_char_start(text: &str, index: usize) -> usize {
    let i = index.min(text.len());
    text[..i].char_indices().next_back().map_or(0, |(p, _)| p)
}

impl TextStyle {
    /// The runs that make sense for `text`: inside it, on character boundaries, not empty.
    pub fn valid_runs<'a>(&'a self, text: &'a str) -> impl Iterator<Item = &'a Run> + 'a {
        self.runs.iter().take(MAX_RUNS).filter(move |r| {
            r.start < r.end
                && r.end <= text.len()
                && text.is_char_boundary(r.start)
                && text.is_char_boundary(r.end)
        })
    }

    /// `text` cut into consecutive pieces, each with what the runs say there (later runs win over
    /// earlier ones where they overlap); gaps and unformatted parts have an empty style.
    fn pieces(&self, text: &str) -> Vec<Piece> {
        let len = text.len();
        let runs: Vec<&Run> = self.valid_runs(text).collect();
        let mut cuts: Vec<usize> = vec![0, len];
        for r in &runs {
            cuts.push(r.start);
            cuts.push(r.end);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut out = Vec::with_capacity(cuts.len());
        for w in cuts.windows(2) {
            let (s, e) = (w[0], w[1]);
            let mut st = RunStyle::default();
            for r in &runs {
                if r.start <= s && e <= r.end {
                    st.overlay(&r.style);
                }
            }
            out.push((s, e, st));
        }
        out
    }

    /// The stretches of `a..b` (a line, say) with what each overrides: consecutive, covering all
    /// of `a..b`, cut where the formatting changes. Unformatted stretches have an empty style.
    pub fn segments_in(&self, text: &str, a: usize, b: usize) -> Vec<(usize, usize, RunStyle)> {
        let (a, b) = (a.min(text.len()), b.min(text.len()));
        let mut out: Vec<Piece> = Vec::new();
        for (s, e, st) in self.pieces(text) {
            let (s, e) = (s.max(a), e.min(b));
            if s >= e {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.2 == st => last.1 = e,
                _ => out.push((s, e, st)),
            }
        }
        out
    }

    /// Store `pieces` as the runs: clamped to `text`, without overrides that match the text's own
    /// formatting, without empty ones, with equal neighbours merged.
    fn store(&mut self, pieces: Vec<Piece>, text: &str) {
        let len = text.len();
        let mut runs: Vec<Run> = Vec::new();
        for (s, e, st) in pieces {
            let (s, e) = (s.min(len), e.min(len));
            if s >= e || !text.is_char_boundary(s) || !text.is_char_boundary(e) {
                continue;
            }
            let st = st.without_defaults_of(self);
            if st.is_empty() {
                continue;
            }
            match runs.last_mut() {
                Some(last) if last.end == s && last.style == st => last.end = e,
                _ => runs.push(Run {
                    start: s,
                    end: e,
                    style: st,
                }),
            }
        }
        runs.truncate(MAX_RUNS);
        self.runs = runs;
    }

    /// Make the runs tidy again for `text` (after loading, or any change that was not made here).
    pub fn tidy_runs(&mut self, text: &str) {
        if self.runs.is_empty() {
            return;
        }
        let p = self.pieces(text);
        self.store(p, text);
    }

    /// The formatting of the character at byte `index`, as a style of its own (no runs).
    pub fn resolved_at(&self, text: &str, index: usize) -> TextStyle {
        let mut s = self.without_runs();
        for r in self.valid_runs(text) {
            if r.start <= index && index < r.end {
                s.apply_run(&r.style);
            }
        }
        s
    }

    /// The formatting to show for the selection `a..b`: where it is the same all through, that
    /// value; where it is mixed, the first character's. An empty selection (a caret) shows the
    /// character before it.
    pub fn resolved_over(&self, text: &str, a: usize, b: usize) -> TextStyle {
        let (a, b) = (a.min(b).min(text.len()), a.max(b).min(text.len()));
        if self.runs.is_empty() || text.is_empty() {
            return self.without_runs();
        }
        if a == b {
            return self.resolved_at(text, prev_char_start(text, a));
        }
        let mut first: Option<TextStyle> = None;
        for (s, e, st) in self.pieces(text) {
            if e <= a || s >= b {
                continue;
            }
            let mut piece = self.without_runs();
            piece.apply_run(&st);
            if first.is_none() {
                first = Some(piece);
            }
        }
        first.unwrap_or_else(|| self.without_runs())
    }

    /// The colour and baseline to show for the selection `a..b`, chosen like `resolved_over`
    /// chooses the rest: the first character's, or the character before a caret.
    pub fn marks_over(&self, text: &str, a: usize, b: usize) -> (Option<[u8; 4]>, Baseline) {
        let (a, b) = (a.min(b).min(text.len()), a.max(b).min(text.len()));
        if self.runs.is_empty() || text.is_empty() {
            return (None, Baseline::Normal);
        }
        let at = if a == b { prev_char_start(text, a) } else { a };
        let mut st = RunStyle::default();
        for r in self.valid_runs(text) {
            if r.start <= at && at < r.end {
                st.overlay(&r.style);
            }
        }
        (st.color, st.baseline.unwrap_or_default())
    }

    fn without_runs(&self) -> TextStyle {
        TextStyle {
            runs: Vec::new(),
            ..self.clone()
        }
    }

    /// These overrides laid over the text's own properties.
    pub fn apply_run(&mut self, r: &RunStyle) {
        if let Some(v) = &r.family {
            self.family.clone_from(v);
        }
        self.size = r.size.unwrap_or(self.size);
        self.weight = r.weight.unwrap_or(self.weight);
        self.italic = r.italic.unwrap_or(self.italic);
        self.letter_spacing = r.letter_spacing.unwrap_or(self.letter_spacing);
        self.underline = r.underline.unwrap_or(self.underline);
        self.strike = r.strike.unwrap_or(self.strike);
    }

    /// Set a property for the whole text: the text's own value changes and no run keeps its own.
    pub fn set_all(&mut self, p: &Prop) {
        let p = p.clone().sanitized();
        match &p {
            Prop::Family(v) => self.family.clone_from(v),
            Prop::Size(v) => self.size = *v,
            Prop::Weight(v) => self.weight = *v,
            Prop::Italic(v) => self.italic = *v,
            Prop::LetterSpacing(v) => self.letter_spacing = *v,
            Prop::Underline(v) => self.underline = *v,
            Prop::Strike(v) => self.strike = *v,
            // The whole text's colour is the object's fill, which is not part of the style.
            Prop::Color(_) | Prop::Baseline(_) => {}
        }
        for r in &mut self.runs {
            r.style.unset(&p);
        }
        self.runs.retain(|r| !r.style.is_empty());
        // Neighbours that now say the same thing become one run.
        let mut merged: Vec<Run> = Vec::with_capacity(self.runs.len());
        for r in self.runs.drain(..) {
            match merged.last_mut() {
                Some(last) if last.end == r.start && last.style == r.style => last.end = r.end,
                _ => merged.push(r),
            }
        }
        self.runs = merged;
    }

    /// Set a property for the characters `a..b` of `text`.
    pub fn set_range(&mut self, text: &str, a: usize, b: usize, p: &Prop) {
        let (a, b) = (a.min(b).min(text.len()), a.max(b).min(text.len()));
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            return;
        }
        let p = p.clone().sanitized();
        let mut pieces = self.pieces(text);
        split_at(&mut pieces, a);
        split_at(&mut pieces, b);
        for (s, e, st) in &mut pieces {
            if *s >= a && *e <= b {
                st.set(&p);
            }
        }
        self.store(pieces, text);
    }

    /// Keep the runs right after the characters `a..b` of the old text were replaced by
    /// `inserted` bytes, giving `new_text`. The new characters take the formatting of the first
    /// replaced character, or of the one before the insertion point, with `typing` laid over it.
    pub fn splice(
        &mut self,
        old_text: &str,
        a: usize,
        b: usize,
        inserted: usize,
        new_text: &str,
        typing: &RunStyle,
    ) {
        if self.runs.is_empty() && typing.is_empty() {
            return;
        }
        let old_len = old_text.len();
        let (a, b) = (a.min(b).min(old_len), a.max(b).min(old_len));
        let old = self.pieces(old_text);
        let at = |i: usize| {
            old.iter()
                .find(|(s, e, _)| *s <= i && i < *e)
                .map(|p| p.2.clone())
        };
        let mut inherit = if a < b {
            at(a)
        } else if a > 0 {
            at(prev_char_start(old_text, a))
        } else {
            at(0)
        }
        .unwrap_or_default();
        inherit.overlay(typing);
        let delta = inserted as isize - (b - a) as isize;
        let mut out: Vec<Piece> = Vec::with_capacity(old.len() + 2);
        for (s, e, st) in &old {
            if *s < a {
                out.push((*s, (*e).min(a), st.clone()));
            }
        }
        if inserted > 0 {
            out.push((a, a + inserted, inherit));
        }
        for (s, e, st) in &old {
            if *e > b {
                let (s2, e2) = ((*s).max(b), *e);
                out.push((
                    (s2 as isize + delta) as usize,
                    (e2 as isize + delta) as usize,
                    st.clone(),
                ));
            }
        }
        self.store(out, new_text);
    }
}

fn split_at(pieces: &mut Vec<Piece>, at: usize) {
    if let Some(i) = pieces.iter().position(|(s, e, _)| *s < at && at < *e) {
        let (s, e, st) = pieces[i].clone();
        pieces[i] = (s, at, st.clone());
        pieces.insert(i + 1, (at, e, st));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> TextStyle {
        TextStyle::default()
    }

    fn runs_of(s: &TextStyle) -> Vec<(usize, usize)> {
        s.runs.iter().map(|r| (r.start, r.end)).collect()
    }

    #[test]
    fn setting_a_range_makes_one_run() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Weight(700.0));
        assert_eq!(runs_of(&s), vec![(0, 5)]);
        assert_eq!(s.runs[0].style.weight, Some(700.0));
    }

    #[test]
    fn neighbours_with_the_same_formatting_merge() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Italic(true));
        s.set_range("hello world", 5, 11, &Prop::Italic(true));
        assert_eq!(runs_of(&s), vec![(0, 11)]);
    }

    #[test]
    fn setting_the_default_back_removes_the_run() {
        let mut s = base();
        s.set_range("hello", 0, 5, &Prop::Underline(true));
        assert_eq!(s.runs.len(), 1);
        s.set_range("hello", 0, 5, &Prop::Underline(false));
        assert!(s.runs.is_empty(), "{:?}", s.runs);
    }

    #[test]
    fn a_second_property_extends_the_same_stretch() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Weight(700.0));
        s.set_range("hello world", 3, 8, &Prop::Italic(true));
        assert_eq!(runs_of(&s), vec![(0, 3), (3, 5), (5, 8)]);
        assert_eq!(s.runs[1].style.weight, Some(700.0));
        assert_eq!(s.runs[1].style.italic, Some(true));
        assert_eq!(s.runs[2].style.weight, None);
    }

    #[test]
    fn typing_inside_a_run_stays_in_it() {
        let mut s = base();
        s.set_range("hello", 0, 5, &Prop::Weight(700.0));
        s.splice("hello", 2, 2, 3, "heXYZllo", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 8)]);
    }

    #[test]
    fn typing_after_a_run_takes_its_formatting() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Weight(700.0));
        s.splice("hello world", 5, 5, 1, "hello! world", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 6)]);
    }

    #[test]
    fn typing_at_the_start_takes_the_first_characters_formatting() {
        let mut s = base();
        s.set_range("hello", 0, 5, &Prop::Italic(true));
        s.splice("hello", 0, 0, 1, "xhello", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 6)]);
    }

    #[test]
    fn deleting_shifts_the_runs_after_it() {
        let mut s = base();
        s.set_range("hello world", 6, 11, &Prop::Italic(true));
        s.splice("hello world", 0, 6, 0, "world", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 5)]);
    }

    #[test]
    fn deleting_all_of_a_run_removes_it() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Italic(true));
        s.splice("hello world", 0, 5, 0, " world", &RunStyle::default());
        assert!(s.runs.is_empty());
    }

    #[test]
    fn replacing_a_selection_takes_the_first_replaced_characters_formatting() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Weight(700.0));
        // "ell" (3 bytes) becomes "XX" (2): the bold stretch "hello" is now "hXXo".
        s.splice("hello world", 1, 4, 2, "hXXo world", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 4)]);
    }

    #[test]
    fn pending_typing_style_is_laid_over_what_is_inherited() {
        let mut s = base();
        s.set_range("hello", 0, 5, &Prop::Weight(700.0));
        let typing = RunStyle {
            italic: Some(true),
            ..Default::default()
        };
        s.splice("hello", 5, 5, 1, "hello!", &typing);
        assert_eq!(runs_of(&s), vec![(0, 5), (5, 6)]);
        assert_eq!(s.runs[1].style.weight, Some(700.0));
        assert_eq!(s.runs[1].style.italic, Some(true));
    }

    #[test]
    fn multibyte_text_keeps_boundaries() {
        let mut s = base();
        let t = "héllo";
        s.set_range(t, 0, 3, &Prop::Italic(true)); // "hé"
        assert_eq!(runs_of(&s), vec![(0, 3)]);
        s.set_range(t, 1, 2, &Prop::Italic(false)); // inside é: not a boundary
        assert_eq!(runs_of(&s), vec![(0, 3)]);
        s.splice(t, 3, 3, 1, "hélXlo", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 4)]);
    }

    #[test]
    fn setting_for_the_whole_text_clears_what_runs_said() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Size(40.0));
        s.set_range("hello world", 6, 11, &Prop::Italic(true));
        s.set_all(&Prop::Size(30.0));
        assert_eq!(s.size, 30.0);
        assert_eq!(runs_of(&s), vec![(6, 11)]);
        assert!(s.runs[0].style.size.is_none());
    }

    #[test]
    fn what_to_show_over_a_selection() {
        let mut s = base();
        s.set_range("hello world", 0, 5, &Prop::Weight(700.0));
        assert_eq!(s.resolved_over("hello world", 0, 5).weight, 700.0);
        assert_eq!(s.resolved_over("hello world", 6, 11).weight, 400.0);
        // A caret shows the character before it.
        assert_eq!(s.resolved_over("hello world", 5, 5).weight, 700.0);
        assert_eq!(s.resolved_over("hello world", 6, 6).weight, 400.0);
        // A mixed selection shows its first character.
        assert_eq!(s.resolved_over("hello world", 3, 9).weight, 700.0);
    }

    #[test]
    fn broken_runs_are_ignored_and_tidied() {
        let mut s = base();
        s.runs = vec![
            Run {
                start: 4,
                end: 2,
                style: RunStyle {
                    italic: Some(true),
                    ..Default::default()
                },
            },
            Run {
                start: 0,
                end: 99,
                style: RunStyle {
                    italic: Some(true),
                    ..Default::default()
                },
            },
            Run {
                start: 1,
                end: 3,
                style: RunStyle {
                    italic: Some(true),
                    ..Default::default()
                },
            },
        ];
        assert_eq!(s.valid_runs("hello").count(), 1);
        s.tidy_runs("hello");
        assert_eq!(runs_of(&s), vec![(1, 3)]);
    }

    #[test]
    fn runs_survive_a_save_and_old_files_still_load() {
        let mut s = base();
        s.set_range("hello", 0, 2, &Prop::Underline(true));
        let json = serde_json::to_string(&s).unwrap();
        let back: TextStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
        let plain = serde_json::to_string(&base()).unwrap();
        assert!(!plain.contains("runs"), "{plain}");
        let old = r#"{"family":"","size":24.0,"weight":400.0,"italic":false,"line_height":1.2,"letter_spacing":0.0,"align":"Start"}"#;
        let _ =
            serde_json::from_str::<TextStyle>(old).expect("an old file has no runs or decorations");
    }

    #[test]
    fn colour_and_baseline_are_properties_like_the_rest() {
        let mut s = base();
        let red = [255, 0, 0, 255];
        s.set_range("hello world", 0, 5, &Prop::Color(Some(red)));
        s.set_range("hello world", 0, 5, &Prop::Baseline(Baseline::Super));
        assert_eq!(runs_of(&s), vec![(0, 5)]);
        assert_eq!(
            s.marks_over("hello world", 0, 5),
            (Some(red), Baseline::Super)
        );
        assert_eq!(s.marks_over("hello world", 6, 11), (None, Baseline::Normal));
        // A caret shows the character before it.
        assert_eq!(
            s.marks_over("hello world", 5, 5),
            (Some(red), Baseline::Super)
        );
        // Taking them off removes the run.
        s.set_range("hello world", 0, 5, &Prop::Color(None));
        s.set_range("hello world", 0, 5, &Prop::Baseline(Baseline::Normal));
        assert!(s.runs.is_empty(), "{:?}", s.runs);
    }

    #[test]
    fn colour_stays_with_its_characters_and_whole_text_changes_clear_it() {
        let mut s = base();
        let blue = [0, 0, 255, 255];
        s.set_range("hello world", 6, 11, &Prop::Color(Some(blue)));
        s.splice("hello world", 0, 6, 0, "world", &RunStyle::default());
        assert_eq!(runs_of(&s), vec![(0, 5)]);
        s.set_all(&Prop::Color(None));
        assert!(s.runs.is_empty());
    }

    #[test]
    fn colour_and_baseline_survive_a_save() {
        let mut s = base();
        s.set_range("hello", 0, 2, &Prop::Color(Some([1, 2, 3, 4])));
        s.set_range("hello", 2, 5, &Prop::Baseline(Baseline::Sub));
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"sub\""), "{json}");
        let back: TextStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
    }
}
