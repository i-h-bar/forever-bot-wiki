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

impl SpawnKind {
    /// Database spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Npc => "npc",
            Self::Object => "object",
        }
    }
}

/// The world-coordinate rectangle a UI map covers. World `x` points north and
/// `y` points west, so `left > right` and `top > bottom`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapFrame {
    /// UI map.
    pub ui_map: UiMapId,
    /// World map it lies on.
    pub map: MapId,
    /// Largest world `y`.
    pub left: f64,
    /// Smallest world `y`.
    pub right: f64,
    /// Largest world `x`.
    pub top: f64,
    /// Smallest world `x`.
    pub bottom: f64,
}

impl MapFrame {
    fn contains(&self, map: MapId, x: f64, y: f64) -> bool {
        self.map == map
            && (self.bottom..=self.top).contains(&x)
            && (self.right..=self.left).contains(&y)
    }

    fn area(&self) -> f64 {
        (self.top - self.bottom) * (self.left - self.right)
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Finds the smallest UI map containing a world point and the point's
/// position on it in percent, rounded to one decimal.
#[must_use]
pub fn locate(map: MapId, x: f64, y: f64, frames: &[MapFrame]) -> Option<Location> {
    let frame = frames
        .iter()
        .filter(|f| f.contains(map, x, y) && f.area() > 0.0)
        .min_by(|a, b| a.area().total_cmp(&b.area()))?;
    Some(Location {
        ui_map: frame.ui_map,
        x_pct: round1((frame.left - y) / (frame.left - frame.right) * 100.0),
        y_pct: round1((frame.top - x) / (frame.top - frame.bottom) * 100.0),
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn f(ui: u32, map: u32, left: f64, right: f64, top: f64, bottom: f64) -> MapFrame {
        MapFrame {
            ui_map: UiMapId::new(ui),
            map: MapId::new(map),
            left,
            right,
            top,
            bottom,
        }
    }

    #[test]
    fn locates_a_real_spawn() {
        // forever-db 2026.12.1: ui_map 1411 and 1412 on map 1, npc 2 spawn 1.
        let frames = [
            f(1411, 1, -1962.5, -7250.0, 1808.333, -1716.667),
            f(1412, 1, 2479.167, -3675.0, 266.666, -3835.416),
        ];
        let loc = locate(MapId::new(1), 1480.5, -4405.5, &frames).unwrap();
        assert_eq!(loc.ui_map, UiMapId::new(1411));
        assert!((loc.x_pct - 46.2).abs() < 1e-9 && (loc.y_pct - 9.3).abs() < 1e-9);
    }

    #[test]
    fn prefers_the_smallest_containing_frame() {
        let frames = [
            f(10, 0, 100.0, -100.0, 100.0, -100.0),
            f(11, 0, 10.0, -10.0, 10.0, -10.0),
        ];
        assert_eq!(
            locate(MapId::new(0), 0.0, 0.0, &frames).unwrap().ui_map,
            UiMapId::new(11)
        );
    }

    #[test]
    fn ignores_other_maps_and_outside_points() {
        let frames = [f(10, 0, 100.0, -100.0, 100.0, -100.0)];
        assert!(locate(MapId::new(1), 0.0, 0.0, &frames).is_none());
        assert!(locate(MapId::new(0), 500.0, 0.0, &frames).is_none());
    }

    #[test]
    fn spawn_kinds_have_database_spellings() {
        assert_eq!(SpawnKind::Npc.as_str(), "npc");
        assert_eq!(SpawnKind::Object.as_str(), "object");
    }
}
