//! The least free heap of each screen, for a board short of memory: the host measures the
//! lowest free heap since its last look each time the loop tells it the screen on top
//! ([`Host::screen`](crate::Host::screen)), and the marks keep it by screen.

/// The least free heap of a screen, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapLow {
    /// While it was on top, once open.
    pub open: usize,
    /// While it was opened, the screen it replaced still in memory at first: never more than
    /// was free under that screen.
    pub opening: usize,
}

impl HeapLow {
    fn min(self, other: HeapLow) -> HeapLow {
        HeapLow { open: self.open.min(other.open), opening: self.opening.min(other.opening) }
    }
}

/// The mark of a screen: of one visit, and of all its visits since start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapMark {
    /// The name of the screen (`Shell::screen_name`).
    pub screen: &'static str,
    pub visit: HeapLow,
    pub lowest: HeapLow,
}

/// The marks of the screens shown since start.
#[derive(Debug, Default)]
pub struct HeapMarks {
    /// The screen on top and its visit.
    current: Option<(&'static str, HeapLow)>,
    /// The least of each screen, in the order they were first shown: as many as the application
    /// has names.
    lowest: Vec<(&'static str, HeapLow)>,
}

impl HeapMarks {
    /// `screen` is on top; the heap had `low` bytes free at the least since the last call and
    /// has `free` now. The time of a change of screens is the opening of the new one. Returns
    /// the mark of the screen it replaced.
    pub fn note(&mut self, screen: &'static str, low: usize, free: usize) -> Option<HeapMark> {
        let (seen, left) = match self.current {
            Some((name, visit)) if name == screen => (HeapLow { open: visit.open.min(low), ..visit }, None),
            left => (HeapLow { open: free, opening: low }, left),
        };
        self.current = Some((screen, seen));
        match self.lowest.iter_mut().find(|(name, _)| *name == screen) {
            Some((_, lowest)) => *lowest = lowest.min(seen),
            None => self.lowest.push((screen, seen)),
        }
        left.map(|(name, visit)| self.mark(name, visit))
    }

    /// The mark of the screen on top.
    pub fn current(&self) -> Option<HeapMark> {
        self.current.map(|(name, visit)| self.mark(name, visit))
    }

    /// The least of each screen since start, by name.
    pub fn lowest(&self) -> &[(&'static str, HeapLow)] {
        &self.lowest
    }

    fn mark(&self, screen: &'static str, visit: HeapLow) -> HeapMark {
        let lowest = self.lowest.iter().find(|(name, _)| *name == screen).map_or(visit, |(_, lowest)| *lowest);
        HeapMark { screen, visit, lowest }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn low(open: usize, opening: usize) -> HeapLow {
        HeapLow { open, opening }
    }

    #[test]
    fn a_screen_keeps_the_least_of_its_visits() {
        let mut marks = HeapMarks::default();
        assert_eq!(marks.current(), None);
        assert_eq!(marks.note("home", 85, 90), None);
        assert_eq!(marks.note("home", 88, 90), None, "still there");
        // The book took more to open than its page needs.
        let home = low(88, 85);
        assert_eq!(marks.note("reader", 20, 50), Some(HeapMark { screen: "home", visit: home, lowest: home }));
        assert_eq!(marks.note("reader", 45, 50), None);
        // Home again: its memory is what is free once the book is gone, not what the book left.
        let reader = low(45, 20);
        assert_eq!(marks.note("home", 48, 90), Some(HeapMark { screen: "reader", visit: reader, lowest: reader }));
        assert_eq!(marks.current(), Some(HeapMark { screen: "home", visit: low(90, 48), lowest: low(88, 48) }));
        let left = marks.note("reader", 30, 40);
        assert_eq!(left, Some(HeapMark { screen: "home", visit: low(90, 48), lowest: low(88, 48) }));
        assert_eq!(marks.current(), Some(HeapMark { screen: "reader", visit: low(40, 30), lowest: low(40, 20) }));
        assert_eq!(marks.lowest(), [("home", low(88, 48)), ("reader", low(40, 20))]);
    }
}
