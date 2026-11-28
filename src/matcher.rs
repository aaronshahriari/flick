//! Fuzzy matching with nucleo (Helix's matcher). Supports fzf syntax:
//! `foo bar` (all terms), `'exact`, `^prefix`, `suffix$`, `!not`.

use crate::model::Item;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher as Nucleo};
use std::ops::Range;

pub struct Matcher {
    nucleo: Nucleo,
    pattern: Pattern,
    empty: bool,
    indices: Vec<u32>,
}

impl Matcher {
    pub fn new() -> Self {
        Self {
            nucleo: Nucleo::new(Config::DEFAULT),
            pattern: Pattern::default(),
            empty: true,
            indices: Vec::new(),
        }
    }

    pub fn set_query(&mut self, q: &str) {
        self.pattern = Pattern::parse(q, CaseMatching::Smart, Normalization::Smart);
        self.empty = q.trim().is_empty();
    }

    pub fn is_empty(&self) -> bool {
        self.empty
    }

    pub fn score(&mut self, item: &Item) -> Option<u32> {
        if self.empty {
            return Some(0);
        }
        self.pattern.score(item.haystack.slice(..), &mut self.nucleo)
    }

    /// Byte ranges of `item.title` to highlight.
    pub fn highlights(&mut self, item: &Item) -> Vec<Range<usize>> {
        if self.empty || item.title_chars == 0 {
            return vec![];
        }
        self.indices.clear();
        self.pattern
            .indices(item.haystack.slice(..), &mut self.nucleo, &mut self.indices);
        self.indices.sort_unstable();
        self.indices.dedup();

        // char index -> byte range in the title, merging runs.
        let title = item.title.as_ref();
        let offsets: Vec<(usize, usize)> = title
            .char_indices()
            .map(|(b, c)| (b, b + c.len_utf8()))
            .collect();
        let mut out: Vec<Range<usize>> = vec![];
        for &ci in &self.indices {
            if ci >= item.title_chars {
                break;
            }
            let Some(&(start, end)) = offsets.get(ci as usize) else {
                break;
            };
            match out.last_mut() {
                Some(last) if last.end == start => last.end = end,
                _ => out.push(start..end),
            }
        }
        out
    }
}
