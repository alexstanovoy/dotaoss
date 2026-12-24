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

/// Adds to a list that holds at most `cap`: a full one lets its oldest entry go.
pub(crate) fn push_bounded<T>(list: &mut Vec<T>, cap: usize, entry: T) {
    if list.len() >= cap {
        list.remove(0);
    }
    list.push(entry);
}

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
