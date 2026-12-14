//! The ingest use case: its ports, the source records adapters produce, and
//! the pure logic that assembles and validates the catalog.

pub mod assemble;
pub mod builds;
pub mod error;
pub mod ports;
pub mod records;
pub mod run;
pub mod spell_text;
pub mod validate;
