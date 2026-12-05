//! Strongly-typed identifiers used across the Tuneross project model.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! define_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            pub const fn new(raw: u64) -> Self {
                Self(raw)
            }

            pub const fn raw(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
    };
}

define_id!(TrackId);
define_id!(PatternId);
define_id!(ClipId);
define_id!(NoteId);
define_id!(FxSlotId);
define_id!(AutomationLaneId);
define_id!(AutomationPointId);
define_id!(LinkGroupId);

/// Monotonic ID generator persisted with the project so IDs never collide after undo/load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdGenerator {
    next: u64,
}

impl Default for IdGenerator {
    fn default() -> Self {
        Self { next: 1 }
    }
}

impl IdGenerator {
    pub fn new(start: u64) -> Self {
        Self { next: start.max(1) }
    }

    pub fn next_raw(&mut self) -> u64 {
        let id = self.next;
        self.next = self.next.saturating_add(1);
        id
    }

    pub fn next_track(&mut self) -> TrackId {
        TrackId::new(self.next_raw())
    }

    pub fn next_pattern(&mut self) -> PatternId {
        PatternId::new(self.next_raw())
    }

    pub fn next_clip(&mut self) -> ClipId {
        ClipId::new(self.next_raw())
    }

    pub fn next_note(&mut self) -> NoteId {
        NoteId::new(self.next_raw())
    }

    pub fn next_fx_slot(&mut self) -> FxSlotId {
        FxSlotId::new(self.next_raw())
    }

    pub fn next_automation_lane(&mut self) -> AutomationLaneId {
        AutomationLaneId::new(self.next_raw())
    }

    pub fn next_automation_point(&mut self) -> AutomationPointId {
        AutomationPointId::new(self.next_raw())
    }

    pub fn next_link_group(&mut self) -> LinkGroupId {
        LinkGroupId::new(self.next_raw())
    }

    pub fn next_sync_id(&mut self) -> u64 {
        self.next_raw()
    }
}
