//! Spawns and their positions on in-game maps.

use crate::{MapId, UiMapId};

/// Whether a spawn is an NPC or a game object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SpawnKind {
    /// NPC.
    Npc,
    /// Game object.
    Object,
}

/// A position on a zone map, in percent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Location {
    /// UI map.
    pub ui_map: UiMapId,
    /// Percent from the left edge.
    pub x_pct: f64,
    /// Percent from the top edge.
    pub y_pct: f64,
}

/// A spawn point of an NPC or object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spawn {
    /// NPC or object.
    pub kind: SpawnKind,
    /// NPC or object ID.
    pub entity_id: u32,
    /// Spawn number for this entity.
    pub n: u32,
    /// World map.
    pub map: MapId,
    /// World x (north).
    pub x: f64,
    /// World y (west).
    pub y: f64,
    /// World z.
    pub z: Option<f64>,
    /// Position on a zone map, when one contains it.
    pub location: Option<Location>,
}
