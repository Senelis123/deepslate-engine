//! A generational arena: dense storage, and ids that cannot be used after their entity is gone.
//!
//! The alternative designs both fail somewhere. Storing entities in a `Vec` and handing out indices means
//! an index outlives its entity and silently names whatever took its place, which is the bug that shows up
//! as "the zombie is being ticked as a boat". Storing them behind `Rc<RefCell<..>>` costs a pointer chase
//! on every field read and pushes borrow failures to run time. A generation per slot costs four bytes and
//! turns the stale-handle bug into `None`.

/// A handle to an entity: a slot index plus the generation the slot was in when the handle was issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    index: u32,
    generation: u32,
}

impl EntityId {
    /// The slot index, for arrays that are indexed alongside the arena.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.index
    }

    /// The generation this handle was issued in.
    #[must_use]
    pub const fn generation(self) -> u32 {
        self.generation
    }

    /// Build a handle from its parts. Only the arena that issued it can resolve it.
    #[must_use]
    pub const fn from_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }
}

#[derive(Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// A dense arena whose slots are reused, with a generation bumped on every reuse.
#[derive(Debug)]
pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    live: usize,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Arena<T> {
    /// An empty arena.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }

    /// How many entities are live.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.live
    }

    /// Whether the arena holds nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// The slot count, live and free, which is what an array indexed alongside the arena must cover.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Put a value in the arena and return its handle.
    pub fn insert(&mut self, value: T) -> EntityId {
        self.live += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            debug_assert!(slot.value.is_none(), "a free slot holds a value");
            slot.value = Some(value);
            EntityId {
                index,
                generation: slot.generation,
            }
        } else {
            let index =
                u32::try_from(self.slots.len()).expect("the arena has fewer than 2^32 slots");
            self.slots.push(Slot {
                generation: 0,
                value: Some(value),
            });
            EntityId {
                index,
                generation: 0,
            }
        }
    }

    /// The value behind a handle, or `None` if the handle is stale or foreign.
    #[must_use]
    pub fn get(&self, id: EntityId) -> Option<&T> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.value.as_ref()
    }

    /// The value behind a handle, mutably.
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.value.as_mut()
    }

    /// Whether a handle still resolves.
    #[must_use]
    pub fn contains(&self, id: EntityId) -> bool {
        self.get(id).is_some()
    }

    /// Take the value out and retire the handle. The generation is bumped, so the old handle stays dead
    /// even after the slot is handed out again.
    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        let value = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.index);
        self.live -= 1;
        Some(value)
    }

    /// Every live entity, in slot order. The order is a function of the arena's history, not of hashing,
    /// which is what makes a tick reproducible.
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.value.as_ref().map(|value| {
                (
                    EntityId {
                        index: u32::try_from(index).expect("fewer than 2^32 slots"),
                        generation: slot.generation,
                    },
                    value,
                )
            })
        })
    }

    /// The handle a live slot is currently known by, which is how a pass that indexes arrays can rebuild
    /// the id it needs.
    #[must_use]
    pub fn id_at(&self, index: u32) -> Option<EntityId> {
        let slot = self.slots.get(index as usize)?;
        slot.value.as_ref()?;
        Some(EntityId {
            index,
            generation: slot.generation,
        })
    }
}
