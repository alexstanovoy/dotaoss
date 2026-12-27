//! What the runtime states of heroes, items and effects have in common.

use std::collections::VecDeque;

pub use dotaoss_derive::IdleState;

use crate::engine::OwnerBoundedVec;

/// Whether a value holds nothing for a tick to act on. The per-hero work of a tick is skipped while
/// its state is idle, so a state may be idle only when that work would change nothing.
pub trait IdleState {
    fn is_idle(&self) -> bool;
}

impl<T> IdleState for Vec<T> {
    #[inline]
    fn is_idle(&self) -> bool {
        self.is_empty()
    }
}

impl<T> IdleState for VecDeque<T> {
    #[inline]
    fn is_idle(&self) -> bool {
        self.is_empty()
    }
}

impl<T> IdleState for Option<T> {
    #[inline]
    fn is_idle(&self) -> bool {
        self.is_none()
    }
}

impl<T: IdleState, const COUNT: usize> IdleState for [T; COUNT] {
    #[inline]
    fn is_idle(&self) -> bool {
        self.iter().all(T::is_idle)
    }
}

impl<T, const PER_OWNER: usize, const GLOBAL: usize> IdleState
    for OwnerBoundedVec<T, PER_OWNER, GLOBAL>
{
    #[inline]
    fn is_idle(&self) -> bool {
        self.is_idle()
    }
}

impl IdleState for bool {
    #[inline]
    fn is_idle(&self) -> bool {
        !*self
    }
}

/// Walks a list of a runtime state (`retain_state!(self.kunkka.torrents, |torrent| …)`) and keeps the
/// entries the step answers `true` for. The list is out of the world meanwhile, so that the step may
/// act on the world. What the step itself adds to the list would be lost: a debug build refuses it, and
/// [`retain_growing_state!`] keeps it.
#[macro_export]
macro_rules! retain_state {
    ($list:expr, $step:expr) => {
        if !$list.is_empty() {
            let mut held = std::mem::take(&mut $list);
            held.retain_mut($step);
            debug_assert!(
                $list.is_empty(),
                "a walk added to its own list: `retain_growing_state!` keeps what it adds"
            );
            $list = held;
        }
    };
}
pub use retain_state;

/// [`retain_state!`] of a list its own step may add to: the new entries stand behind what was kept.
#[macro_export]
macro_rules! retain_growing_state {
    ($list:expr, $step:expr) => {
        if !$list.is_empty() {
            let mut held = std::mem::take(&mut $list);
            held.retain_mut($step);
            held.append(&mut $list);
            $list = held;
        }
    };
}
pub use retain_growing_state;

/// Adds to a list that holds at most `cap`: a full one lets its oldest entry go.
pub fn push_bounded<T>(list: &mut Vec<T>, cap: usize, entry: T) {
    if list.len() >= cap {
        list.remove(0);
    }
    list.push(entry);
}

#[macro_export]
macro_rules! idle_at_zero {
    ($($number:ty),*) => {
        $(impl IdleState for $number {
            #[inline]
            fn is_idle(&self) -> bool {
                *self == 0
            }
        })*
    };
}

idle_at_zero!(u8, u32, i16);

#[cfg(test)]
mod tests {
    /// Walks a list whose step adds an entry to it for each even one, and keeps the entries above 2.
    macro_rules! walk_adding {
        ($walk:ident) => {{
            let mut list = vec![1, 2, 3, 4];
            $walk!(list, |entry: &mut u32| {
                if *entry % 2 == 0 {
                    list.push(*entry * 10);
                }
                *entry > 2
            });
            list
        }};
    }

    #[test]
    fn a_growing_walk_keeps_what_its_step_adds_behind_the_rest() {
        assert_eq!(walk_adding!(retain_growing_state), [3, 4, 20, 40]);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "a walk added to its own list")]
    fn a_walk_that_adds_to_its_list_is_refused_where_the_entries_would_be_lost() {
        let _ = walk_adding!(retain_state);
    }
}
