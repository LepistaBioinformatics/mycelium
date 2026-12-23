use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::{Mutex, MutexGuard},
};

const STRIPE_COUNT: usize = 64;

/// Short critical sections that make a multi-key consume atomic in memory.
///
/// Every key of one decision shares its subject tag, so they share a stripe.
pub struct SubjectLockStripes {
    stripes: Vec<Mutex<()>>,
}

impl SubjectLockStripes {
    pub fn new() -> Self {
        Self {
            stripes: (0..STRIPE_COUNT).map(|_| Mutex::new(())).collect(),
        }
    }

    pub fn lock_for(&self, key: &str) -> MutexGuard<'_, ()> {
        let index = stripe_index(subject_tag_of(key));
        let stripe = &self.stripes[index];

        stripe
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for SubjectLockStripes {
    fn default() -> Self {
        Self::new()
    }
}

/// The `{tag}` of a rate limit key, or the whole key when it has none.
pub fn subject_tag_of(key: &str) -> &str {
    key.split_once('{')
        .and_then(|(_, rest)| rest.split_once('}'))
        .map_or(key, |(tag, _)| tag)
}

fn stripe_index(tag: &str) -> usize {
    let mut hasher = DefaultHasher::new();
    tag.hash(&mut hasher);

    usize::try_from(hasher.finish() % STRIPE_COUNT as u64).unwrap_or(0)
}
