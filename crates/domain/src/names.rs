//! Names of places and factions from the client tables.

use crate::{AreaId, FactionId, MapId, UiMapId};

/// A zone map with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedZone {
    /// UI map.
    pub ui_map: UiMapId,
    /// World map it lies on.
    pub map: MapId,
    /// Name.
    pub name: String,
}

/// An area with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedArea {
    /// ID.
    pub id: AreaId,
    /// Name.
    pub name: String,
}

/// A faction with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedFaction {
    /// ID.
    pub id: FactionId,
    /// Name.
    pub name: String,
}

/// A world map with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedMap {
    /// ID.
    pub id: MapId,
    /// Name.
    pub name: String,
}
