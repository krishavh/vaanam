use crate::rowread::piece_before;
use crate::scan::{Hit, MAX_HITS};

pub const NEAR: i64 = 8_000;
pub const STEP: i64 = 4_000;

pub struct Found {
    pub hits: Vec<Hit>,
    key: String,
    cols: usize,
    first: i64,
    split: i64,
    lo: i64,
}

impl Found {
    /// Rows are first..=last. split = max(first, last + 1 - NEAR), lo = split, no hits.
    pub fn new(key: &str, cols: usize, first: i64, last: i64) -> Found {
        let split = first.max(last.saturating_add(1).saturating_sub(NEAR));
        Found {
            hits: Vec::new(),
            key: key.to_string(),
            cols,
            first,
            split,
            lo: split,
        }
    }

    pub fn split(&self) -> i64 {
        self.split
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Is this the same search in the same text? True when key and cols are equal,
    /// `first >= self.first`, `first <= self.split` and `last + 1 >= self.split`.
    /// When true: take over the new `first`: hits with start.row < first go away,
    /// lo = max(lo, first). Gives how many hits went away at the front.
    /// None = not the same: the caller makes a new `Found`.
    pub fn keep(&mut self, key: &str, cols: usize, first: i64, last: i64) -> Option<usize> {
        if self.key.as_str() != key
            || self.cols != cols
            || first < self.first
            || first > self.split
            || last.saturating_add(1) < self.split
        {
            return None;
        }
        let before = self.hits.len();
        self.hits.retain(|h| h.start.row >= first);
        let removed = before - self.hits.len();
        self.first = first;
        self.lo = self.lo.max(first);
        Some(removed)
    }

    /// The hits of the rows split..=last, found again: they replace all hits with start.row >= split.
    pub fn near(&mut self, hits: Vec<Hit>) {
        self.hits.retain(|h| h.start.row < self.split);
        self.hits.extend(hits);
    }

    /// Move the border up to a newer row, so that the near part stays small:
    /// when last + 1 - split > 2 * NEAR, split = line_start(last + 1 - NEAR)
    /// (never smaller than the old split). Only the border moves, the hits stay.
    /// Call it after `near`.
    pub fn advance(&mut self, last: i64, line_start: &dyn Fn(i64) -> i64) {
        let target = last.saturating_add(1).saturating_sub(NEAR);
        let rows = last.saturating_add(1).saturating_sub(self.split);
        if rows > 2 * NEAR {
            let new_split = line_start(target);
            if new_split > self.split {
                self.split = new_split;
            }
        }
    }

    /// The next rows to search (from, to), `to` not included: piece_before(first, lo, STEP).
    /// None when everything is searched or the list is full (`hits.len() >= MAX_HITS`).
    pub fn next(&self) -> Option<(i64, i64)> {
        if self.hits.len() >= MAX_HITS {
            return None;
        }
        piece_before(self.first, self.lo, STEP)
    }

    /// The hits of the rows from..lo, older than all others: put them in front; lo = from.
    /// When the list is then longer than MAX_HITS the OLDEST go away.
    /// Gives how many were put in front (after the cut).
    pub fn older(&mut self, from: i64, hits: Vec<Hit>) -> usize {
        let new_len = hits.len();
        let old = std::mem::take(&mut self.hits);
        let mut combined = hits;
        combined.extend(old);
        let excess = combined.len().saturating_sub(MAX_HITS);
        if excess > 0 {
            combined.drain(..excess);
        }
        let kept_new = new_len.saturating_sub(excess);
        self.hits = combined;
        self.lo = from;
        kept_new
    }

    /// Some(percent 0..=99) while rows wait, None when it is done or full.
    pub fn percent(&self) -> Option<u32> {
        if self.lo <= self.first || self.hits.len() >= MAX_HITS {
            return None;
        }
        let total = self.split - self.first;
        if total <= 0 {
            return None;
        }
        let done = self.split - self.lo;
        if done < 0 {
            return Some(0);
        }
        Some((done * 100 / total) as u32)
    }

    /// The list is full and older rows were not searched.
    pub fn cut(&self) -> bool {
        self.hits.len() >= MAX_HITS && self.lo > self.first
    }
}

/// "3 of 17" while the rest is searched: "3 of 17 · searching 40 %";
/// "" or "no match" while searching: "searching 40 %"; percent None: the text itself.
pub fn status(text: &str, percent: Option<u32>) -> String {
    match percent {
        None => text.to_string(),
        Some(p) => {
            if text.is_empty() || text == "no match" {
                format!("searching {} %", p)
            } else {
                format!("{} \u{00b7} searching {} %", text, p)
            }
        }
    }
}

/// The start of the line that holds `row`: goes up while the row before is wrapped
/// (`wrapped(r)` = the line of row r goes on in r + 1), at most 300 rows, not above `first`.
pub fn line_start(row: i64, first: i64, wrapped: &dyn Fn(i64) -> bool) -> i64 {
    let mut start = row;
    let mut steps = 0;
    while start > first && steps < 300 && wrapped(start - 1) {
        start -= 1;
        steps += 1;
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Mark;

    fn hit(row: i64) -> Hit {
        Hit {
            start: Mark { row, byte: 0 },
            end: Mark { row, byte: 1 },
        }
    }

    fn hits_in(from: i64, to: i64) -> Vec<Hit> {
        (from..to).step_by(1000).map(hit).collect()
    }

    #[test]
    fn whole_run() {
        let mut f = Found::new("needle", 80, 0, 29_999);
        assert_eq!(f.split(), 22_000);
        assert_eq!(f.percent(), Some(0));

        let near_hits: Vec<Hit> = (22_000..=29_000).step_by(1000).map(hit).collect();
        f.near(near_hits);

        let mut parts = Vec::new();
        while let Some((from, to)) = f.next() {
            parts.push((from, to));
            let part_hits = hits_in(from, to);
            let kept = f.older(from, part_hits);
            assert_eq!(kept, hits_in(from, to).len());
        }

        assert_eq!(
            parts,
            vec![
                (18_000, 22_000),
                (14_000, 18_000),
                (10_000, 14_000),
                (6_000, 10_000),
                (2_000, 6_000),
                (0, 2_000),
            ]
        );
        assert_eq!(f.hits.len(), 30);
        assert!(f.hits.windows(2).all(|w| w[0].start <= w[1].start));
        assert_eq!(f.percent(), None);
        assert!(!f.cut());
    }

    #[test]
    fn keep_same_and_other() {
        let mut f = Found::new("needle", 80, 0, 29_999);
        f.near(vec![hit(22_000)]);
        f.older(0, vec![hit(0), hit(1000), hit(2000), hit(3000)]);

        assert_eq!(f.keep("other", 80, 3000, 29_999), None);
        assert_eq!(f.keep("needle", 81, 3000, 29_999), None);
        assert_eq!(f.keep("needle", 80, 3000, 29_999), Some(3));
        assert_eq!(f.hits.len(), 2);
        assert_eq!(f.hits[0].start.row, 3000);
        assert_eq!(f.hits[1].start.row, 22_000);

        let mut cleared = Found::new("needle", 80, 0, 29_999);
        assert_eq!(cleared.keep("needle", 80, 22_001, 29_999), None);
    }

    #[test]
    fn near_twice_does_not_double() {
        let mut f = Found::new("needle", 80, 0, 29_999);
        f.near(vec![hit(22_000), hit(23_000)]);
        f.near(vec![hit(22_000), hit(23_000)]);
        assert_eq!(f.hits.len(), 2);
    }

    #[test]
    fn advance_moves_border() {
        let mut f = Found::new("needle", 80, 0, 29_999);
        assert_eq!(f.split(), 22_000);
        f.advance(39_999, &|r| r);
        assert_eq!(f.split(), 32_000);
        f.advance(35_000, &|r| r);
        assert_eq!(f.split(), 32_000);
    }

    #[test]
    fn full_list_cuts() {
        let mut f = Found::new("needle", 80, 0, 29_999);
        let many: Vec<Hit> = (0..MAX_HITS as i64).map(|i| hit(22_000 + i)).collect();
        f.near(many);
        assert_eq!(f.next(), None);
        assert!(f.cut());
        assert_eq!(f.percent(), None);
    }

    #[test]
    fn status_cases() {
        assert_eq!(status("3 of 17", Some(40)), "3 of 17 \u{00b7} searching 40 %");
        assert_eq!(status("", Some(40)), "searching 40 %");
        assert_eq!(status("no match", Some(40)), "searching 40 %");
        assert_eq!(status("3 of 17", None), "3 of 17");
    }

    #[test]
    fn line_start_stops_at_wrap() {
        let wrapped = |r: i64| r == 3 || r == 4;
        assert_eq!(line_start(5, 0, &wrapped), 3);
        assert_eq!(line_start(5, 4, &wrapped), 4);
    }
}
