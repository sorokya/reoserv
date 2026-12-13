use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};

/// First player id handed out. Matches the seed previously used by
/// `World::get_next_player_id`.
pub const FIRST_PLAYER_ID: i32 = 300;

/// Highest player id that still fits the EO "short" (2-byte) encoding.
pub const MAX_PLAYER_ID: i32 = eolib::data::SHORT_MAX - 1;

#[derive(Debug)]
struct Inner {
    /// Ids that have been released, oldest first. Reused first-in first-out so a
    /// just-released id is not handed straight to the next connection while stale
    /// references to it may still be in flight.
    free: VecDeque<i32>,
    /// Next never-allocated id (high-water mark).
    next: i32,
    /// Ids currently allocated. Guards against double-release creating duplicates.
    allocated: HashSet<i32>,
}

/// O(1) player id allocator shared between the accept loops and the world actor.
///
/// Allocating and releasing are synchronous, so the accept loops no longer have to
/// wait on the world actor for every new connection.
#[derive(Debug)]
pub struct PlayerIdAllocator {
    inner: Mutex<Inner>,
}

impl PlayerIdAllocator {
    pub fn new() -> Self {
        Self::with_start(FIRST_PLAYER_ID)
    }

    pub fn with_start(start: i32) -> Self {
        Self {
            inner: Mutex::new(Inner {
                free: VecDeque::new(),
                next: start,
                allocated: HashSet::new(),
            }),
        }
    }

    /// Allocates the longest-released id (or the next fresh one), or `None` when the protocol range is exhausted.
    pub fn allocate(&self) -> Option<i32> {
        let mut inner = self.lock();

        let id = match inner.free.pop_front() {
            Some(id) => id,
            None if inner.next <= MAX_PLAYER_ID => {
                let id = inner.next;
                inner.next += 1;
                id
            }
            None => return None,
        };

        inner.allocated.insert(id);
        Some(id)
    }

    /// Returns `id` to the pool. Releasing an id that is not currently allocated
    /// (including releasing the same id twice) is a no-op.
    pub fn release(&self, id: i32) {
        let mut inner = self.lock();
        if inner.allocated.remove(&id) {
            inner.free.push_back(id);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A panic while holding the lock must not poison player id allocation.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for PlayerIdAllocator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_sequentially_from_start() {
        let allocator = PlayerIdAllocator::new();
        assert_eq!(allocator.allocate(), Some(FIRST_PLAYER_ID));
        assert_eq!(allocator.allocate(), Some(FIRST_PLAYER_ID + 1));
        assert_eq!(allocator.allocate(), Some(FIRST_PLAYER_ID + 2));
    }

    #[test]
    fn reuses_released_id() {
        let allocator = PlayerIdAllocator::new();
        let first = allocator.allocate().unwrap();
        let second = allocator.allocate().unwrap();
        assert_ne!(first, second);

        allocator.release(first);
        assert_eq!(allocator.allocate(), Some(first));
        // The high-water mark did not move backwards.
        assert_eq!(allocator.allocate(), Some(second + 1));
    }

    #[test]
    fn released_ids_are_reused_oldest_first() {
        let allocator = PlayerIdAllocator::new();
        let a = allocator.allocate().unwrap();
        let b = allocator.allocate().unwrap();
        allocator.release(a);
        allocator.release(b);
        assert_eq!(allocator.allocate(), Some(a));
        assert_eq!(allocator.allocate(), Some(b));
    }

    #[test]
    fn exhaustion_returns_none() {
        let allocator = PlayerIdAllocator::with_start(MAX_PLAYER_ID);
        assert_eq!(allocator.allocate(), Some(MAX_PLAYER_ID));
        assert_eq!(allocator.allocate(), None);
        assert_eq!(allocator.allocate(), None);

        allocator.release(MAX_PLAYER_ID);
        assert_eq!(allocator.allocate(), Some(MAX_PLAYER_ID));
        assert_eq!(allocator.allocate(), None);
    }

    #[test]
    fn many_allocate_release_cycles_never_duplicate() {
        let allocator = PlayerIdAllocator::new();
        let mut held = Vec::new();

        for _ in 0..10_000 {
            // Take a small working set, then release half of it in a rotating fashion.
            for _ in 0..16 {
                if let Some(id) = allocator.allocate() {
                    held.push(id);
                }
            }

            let released = held.drain(..held.len() / 2).collect::<Vec<_>>();
            for id in &released {
                allocator.release(*id);
            }

            let unique: HashSet<_> = held.iter().copied().collect();
            assert_eq!(unique.len(), held.len(), "allocated duplicate ids");
        }
    }

    #[test]
    fn double_release_does_not_create_duplicates() {
        let allocator = PlayerIdAllocator::new();
        let id = allocator.allocate().unwrap();

        allocator.release(id);
        allocator.release(id);
        allocator.release(id);

        // The first release makes the id available exactly once.
        assert_eq!(allocator.allocate(), Some(id));
        // The duplicate releases must not have queued it again; the next id is fresh.
        assert_eq!(allocator.allocate(), Some(FIRST_PLAYER_ID + 1));
    }

    #[test]
    fn releasing_unknown_id_is_ignored() {
        let allocator = PlayerIdAllocator::new();
        allocator.release(0);
        allocator.release(MAX_PLAYER_ID + 1);
        assert_eq!(allocator.allocate(), Some(FIRST_PLAYER_ID));
    }
}
