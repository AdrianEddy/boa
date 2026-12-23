//! Implements a set type that preserves insertion order.

#[cfg(test)]
use crate::builtins::map::ordered_map::INDEX_READS;
use crate::{
    JsData, JsValue,
    builtins::map::ordered_map::{CollectionLock, MapKey},
};
use boa_gc::{Finalize, Trace, custom_trace};
use indexmap::IndexSet;
use std::{fmt::Debug, rc::Rc};

/// A type wrapping `indexmap::IndexSet`
#[derive(Default, Finalize, JsData)]
pub struct OrderedSet {
    inner: IndexSet<MapKey>,
    lock: Option<Rc<()>>,
    /// The number of empty elements in `inner`.
    empty_count: usize,
    /// The number of elements that were cleared since the set is locked, whose indices are still taken.
    ///
    /// Nothing but time bounds it, so it and the indices are 64 bits wide on every target.
    cleared: u64,
}

impl Clone for OrderedSet {
    /// Clones the elements only: the clone has no empty elements and no locks.
    fn clone(&self) -> Self {
        let mut inner = self.inner.clone();
        if self.empty_count > 0 {
            inner.retain(|k| matches!(k, MapKey::Key(_)));
        }
        Self {
            inner,
            lock: None,
            empty_count: 0,
            cleared: 0,
        }
    }
}

unsafe impl Trace for OrderedSet {
    custom_trace!(this, mark, {
        for v in &this.inner {
            if let MapKey::Key(v) = v {
                mark(v);
            }
        }
    });
}

impl Debug for OrderedSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        self.inner.fmt(formatter)
    }
}

impl OrderedSet {
    /// Creates a new empty `OrderedSet`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new empty `OrderedSet` with the specified capacity.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: IndexSet::with_capacity(capacity),
            lock: None,
            empty_count: 0,
            cleared: 0,
        }
    }

    /// Return the number of elements in the set, including empty elements and the ones that were
    /// cleared while the set is locked.
    ///
    /// Computes in **O(1)** time.
    #[must_use]
    pub fn full_len(&self) -> u64 {
        self.cleared + self.inner.len() as u64
    }

    /// The index of the first element that `clear` hasn't removed.
    ///
    /// Computes in **O(1)** time.
    pub(crate) fn first_index(&self) -> u64 {
        self.cleared
    }

    /// Acts as if so many elements had been cleared while the set is locked.
    #[cfg(test)]
    pub(crate) fn set_first_index(&mut self, index: u64) {
        self.cleared = index;
    }

    /// The number of elements in the table, including empty ones.
    #[cfg(test)]
    pub(crate) fn table_len(&self) -> usize {
        self.inner.len()
    }

    /// Return the number of elements in the set.
    ///
    /// Computes in **O(1)** time.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.len() - self.empty_count
    }

    /// Returns true if the set contains no elements.
    ///
    /// Computes in **O(1)** time.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Insert a value pair in the set.
    ///
    /// If an equivalent value already exists in the set, returns `false` leaving
    /// original value in the set and without altering its insertion order.
    ///
    /// If no equivalent value existed in the set, returns `true` and inserts
    /// the new value at the end of the set.
    ///
    /// Computes in **O(1)** time (amortized average).
    pub fn add(&mut self, value: JsValue) -> bool {
        self.compact();
        self.inner.insert(MapKey::Key(value))
    }

    /// Delete the `value` from the set and return true if successful
    ///
    /// Return `false` if `value` is not in set.
    ///
    /// Computes in **O(n)** time (average).
    pub fn delete(&mut self, value: &JsValue) -> bool {
        self.compact();
        if !self.is_locked() {
            self.inner.shift_remove(value)
        } else if self.inner.contains(value) {
            self.inner.insert(MapKey::Empty(self.empty_count));
            self.empty_count += 1;
            self.inner.swap_remove(value)
        } else {
            false
        }
    }

    /// Removes all elements from the set.
    ///
    /// While the set is locked, the indices of the removed elements stay taken.
    pub fn clear(&mut self) {
        self.cleared = if self.is_locked() { self.full_len() } else { 0 };
        self.inner.clear();
        self.inner.shrink_to_fit();
        self.empty_count = 0;
    }

    /// Checks if a given value is present in the set
    ///
    /// Return `true` if `value` is present in set, false otherwise.
    ///
    /// Computes in **O(n)** time (average).
    #[must_use]
    pub fn contains(&self, value: &JsValue) -> bool {
        self.inner.contains(value)
    }

    /// Get a key-value pair by index
    /// Valid indices are 0 <= `index` < `self.full_len()`
    /// Computes in O(1) time.
    #[must_use]
    pub fn get_index(&self, index: u64) -> Option<&JsValue> {
        #[cfg(test)]
        INDEX_READS.set(INDEX_READS.get() + 1);

        let index = usize::try_from(index.checked_sub(self.cleared)?).ok()?;
        if let MapKey::Key(value) = self.inner.get_index(index)? {
            Some(value)
        } else {
            None
        }
    }

    /// Return an iterator over the values of the set, in their order
    pub fn iter(&self) -> impl Iterator<Item = &JsValue> {
        self.inner.iter().filter_map(|v| {
            if let MapKey::Key(v) = v {
                Some(v)
            } else {
                None
            }
        })
    }

    /// Locks the set until the returned lock is dropped.
    ///
    /// This allows objects to be removed from the set during iteration without affecting the indexes until the iteration has completed.
    /// The empty entries left by removals are dropped by the next mutation after the last lock is released.
    pub(crate) fn lock(&mut self) -> CollectionLock {
        self.compact();
        CollectionLock::new(&mut self.lock)
    }

    /// Returns `true` if a lock on the set is alive.
    fn is_locked(&self) -> bool {
        self.lock
            .as_ref()
            .is_some_and(|lock| Rc::strong_count(lock) > 1)
    }

    /// Removes all empty elements and gives the indices of cleared ones free, unless the set is locked.
    fn compact(&mut self) {
        if (self.empty_count > 0 || self.cleared > 0) && !self.is_locked() {
            if self.empty_count > 0 {
                self.inner.retain(|k| matches!(k, MapKey::Key(_)));
                self.empty_count = 0;
            }
            self.cleared = 0;
        }
    }
}
