//! Game objects.

use crate::ObjectId;

/// A game object such as a chest, herb or quest sign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObject {
    /// ID.
    pub id: ObjectId,
    /// Name.
    pub name: Option<String>,
    /// Object type.
    pub object_type: Option<u32>,
}
