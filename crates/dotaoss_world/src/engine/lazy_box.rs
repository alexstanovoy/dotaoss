//! Lazily heap-allocated state slot (`8 B` inline) for cold/hero runtime state on [`World`].

use std::ops::{Deref, DerefMut};

#[cfg(test)]
use crate::engine::Specimen;
use crate::engine::{Fnv, StateHash};

/// Provides a shared read-only default instance for [`LazyBox::deref`] without allocating.
pub trait LazyDefault: Default + Sync + 'static {
    /// Whether `Self::default()` emits zero bytes into [`StateHash`].
    const EMPTY_HASH_ZERO: bool = true;

    /// Returns a shared immutable default instance.
    fn empty() -> &'static Self;
}

/// Lazily heap-allocated box (`8 B` inline).
///
/// Starts as `None` (zero heap allocation in `World::new()` and for absent heroes).
/// Reading via [`Deref`] returns a shared default `&T` without allocating; writing via
/// [`DerefMut`] allocates `Box::default()` on first mutation.
#[derive(Clone, Debug)]
pub struct LazyBox<T>(Option<Box<T>>);

const _: () = assert!(std::mem::size_of::<LazyBox<[u64; 32]>>() == std::mem::size_of::<usize>());

impl<T> Default for LazyBox<T> {
    #[inline]
    fn default() -> Self {
        Self(None)
    }
}

impl<T> From<T> for LazyBox<T> {
    #[inline]
    fn from(value: T) -> Self {
        Self(Some(Box::new(value)))
    }
}

impl<T> LazyBox<T> {
    /// Creates an empty, unallocated slot.
    #[inline]
    pub const fn new() -> Self {
        Self(None)
    }

    /// Whether the backing heap allocation has been initialized.
    #[inline]
    pub const fn is_init(&self) -> bool {
        self.0.is_some()
    }

    /// Returns the inner reference only if already allocated.
    #[inline]
    pub fn as_option(&self) -> Option<&T> {
        self.0.as_deref()
    }

    /// Returns a mutable reference only if already allocated, avoiding allocation on no-op cleanup.
    #[inline]
    pub fn get_if_init(&mut self) -> Option<&mut T> {
        self.0.as_deref_mut()
    }

    /// Releases the backing allocation, returning the slot to its default state.
    #[inline]
    pub fn reset(&mut self) {
        self.0 = None;
    }

    /// Unwraps the inner value, returning `T::default()` if uninitialized.
    #[inline]
    pub fn into_inner(self) -> T
    where
        T: Default,
    {
        self.0.map_or_else(T::default, |boxed| *boxed)
    }
}

impl<T: LazyDefault> Deref for LazyBox<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        match &self.0 {
            Some(inner) => inner,
            None => T::empty(),
        }
    }
}

impl<T: LazyDefault> DerefMut for LazyBox<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        self.0.get_or_insert_with(Box::default)
    }
}

impl<T: LazyDefault + PartialEq> PartialEq for LazyBox<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(left), Some(right)) => left == right,
            _ => **self == **other,
        }
    }
}

impl<T: LazyDefault + Eq> Eq for LazyBox<T> {}

impl<T: LazyDefault + StateHash> StateHash for LazyBox<T> {
    #[inline]
    fn state_hash(&self, fnv: &mut Fnv) {
        if let Some(inner) = &self.0 {
            inner.state_hash(fnv);
        } else if !T::EMPTY_HASH_ZERO {
            T::empty().state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl<T: LazyDefault + Specimen> Specimen for LazyBox<T> {
    fn low() -> Self {
        Self(Some(Box::new(T::low())))
    }

    fn high() -> Self {
        Self(Some(Box::new(T::high())))
    }
}

macro_rules! impl_lazy_default {
    ($($ty:ty),* $(,)?) => {
        $(
            impl $crate::engine::LazyDefault for $ty {
                const EMPTY_HASH_ZERO: bool = true;
                #[inline]
                fn empty() -> &'static Self {
                    static EMPTY: std::sync::LazyLock<$ty> = std::sync::LazyLock::new(<$ty>::default);
                    &EMPTY
                }
            }
        )*
    };
    (non_zero: $($ty:ty),* $(,)?) => {
        $(
            impl $crate::engine::LazyDefault for $ty {
                const EMPTY_HASH_ZERO: bool = false;
                #[inline]
                fn empty() -> &'static Self {
                    static EMPTY: std::sync::LazyLock<$ty> = std::sync::LazyLock::new(<$ty>::default);
                    &EMPTY
                }
            }
        )*
    };
}
pub(crate) use impl_lazy_default;
