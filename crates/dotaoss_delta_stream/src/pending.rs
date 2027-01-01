//! Steps that came before the one they follow.

/// Steps by their numbers, each once. However many are put in, and whatever their numbers, it holds at most `COUNT` of them and
/// `max_bytes` of their bytes.
pub(crate) struct Pending<T, const COUNT: usize> {
    /// In no order: they are too few for one to pay.
    waiting: Vec<Waiting<T>>,
    bytes: usize,
    max_bytes: usize,
}

struct Waiting<T> {
    seq: u64,
    bytes: usize,
    step: T,
}

impl<T, const COUNT: usize> Pending<T, COUNT> {
    pub const fn new(max_bytes: usize) -> Self {
        Self {
            waiting: Vec::new(),
            bytes: 0,
            max_bytes,
        }
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.bytes = 0;
    }

    pub const fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Keeps a step of `bytes` bytes. Whether it was not there yet. When there are too many, the last ones go: the next one is
    /// needed first. One that is too large alone is not kept.
    pub fn insert(&mut self, seq: u64, bytes: usize, step: T) -> bool {
        if self.waiting.iter().any(|waiting| waiting.seq == seq) {
            return false;
        }
        let sum = self.bytes.checked_add(bytes);
        let Some(sum) = sum.filter(|_| bytes <= self.max_bytes) else {
            return true;
        };
        self.waiting.push(Waiting { seq, bytes, step });
        self.bytes = sum;
        while self.waiting.len() > COUNT || self.bytes > self.max_bytes {
            let last = self.waiting.iter().map(|waiting| waiting.seq).max();
            if self.take(|seq| Some(seq) == last).is_none() {
                break;
            }
        }
        true
    }

    /// Takes the step that follows `have` and drops those before it.
    pub fn take_next(&mut self, have: u64) -> Option<T> {
        while self.take(|seq| seq <= have).is_some() {}
        let next = have.checked_add(1)?;
        self.take(|seq| seq == next)
    }

    /// Takes one step whose number is a wanted one.
    fn take(&mut self, wanted: impl Fn(u64) -> bool) -> Option<T> {
        let at = self
            .waiting
            .iter()
            .position(|waiting| wanted(waiting.seq))?;
        let taken = self.waiting.swap_remove(at);
        self.bytes = self.bytes.saturating_sub(taken.bytes);
        Some(taken.step)
    }

    #[cfg(any(test, kani))]
    pub fn held(&self) -> (usize, usize) {
        (self.waiting.len(), self.bytes)
    }

    #[cfg(kani)]
    pub fn holds(&self, seq: u64) -> bool {
        self.waiting.iter().any(|waiting| waiting.seq == seq)
    }

    /// Whether no step is there twice, and the steps and their bytes are as many as they may be and as they are counted.
    #[cfg(kani)]
    pub fn holds_its_bounds(&self) -> bool {
        let counted = self
            .waiting
            .iter()
            .try_fold(0usize, |sum, waiting| sum.checked_add(waiting.bytes));
        self.waiting.len() <= COUNT
            && self.waiting.iter().enumerate().all(|(nth, one)| {
                self.waiting
                    .iter()
                    .skip(nth + 1)
                    .all(|other| one.seq != other.seq)
            })
            && counted == Some(self.bytes)
            && self.bytes <= self.max_bytes
    }
}

#[cfg(kani)]
impl<const COUNT: usize> Pending<(), COUNT> {
    /// Any `count` steps.
    pub fn any(count: usize) -> Self {
        let mut waiting = Vec::with_capacity(COUNT + 1);
        for _ in 0..count {
            let seq = kani::any();
            let bytes = kani::any();
            let step = ();
            waiting.push(Waiting { seq, bytes, step });
        }
        Self {
            waiting,
            bytes: kani::any(),
            max_bytes: kani::any(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_come_out_in_order_and_once_however_they_went_in() {
        let mut pending = Pending::<u64, 8>::new(100);
        for (seq, new) in [
            (5, true),
            (3, true),
            (4, true),
            (3, false),
            (9, true),
            (1, true),
        ] {
            assert_eq!(pending.insert(seq, 1, seq), new, "step {seq}");
        }
        assert_eq!(pending.take_next(2), Some(3));
        assert_eq!(pending.take_next(3), Some(4));
        assert_eq!(pending.take_next(4), Some(5));
        assert_eq!(pending.take_next(5), None, "six is not there");
        assert_eq!(pending.held(), (1, 1));
    }

    #[test]
    fn the_newest_steps_go_when_the_count_or_the_bytes_are_full() {
        let mut counted = Pending::<u64, 3>::new(100);
        for seq in [7, 2, 4, 3] {
            counted.insert(seq, 1, seq);
        }
        assert_eq!(counted.held(), (3, 3));
        assert_eq!(counted.take_next(1), Some(2));
        let mut weighed = Pending::<u64, 3>::new(10);
        weighed.insert(2, 6, 2);
        weighed.insert(3, 6, 3);
        assert_eq!(weighed.held(), (1, 6));
        for too_large in [11, usize::MAX] {
            weighed.insert(1, too_large, 1);
            assert_eq!(weighed.held(), (1, 6), "it takes no other's place");
        }
    }

    #[test]
    fn nothing_follows_the_last_number() {
        let mut pending = Pending::<u64, 3>::new(100);
        pending.insert(u64::MAX, 1, 0);
        assert_eq!(pending.take_next(u64::MAX - 1), Some(0));
        pending.insert(u64::MAX, 1, 0);
        assert_eq!(pending.take_next(u64::MAX), None);
        assert!(pending.is_empty());
    }
}
