//! Rendering math for LogShark, independent of any UI toolkit.
//!
//! - [`pyramid`]: min/max pyramid + per-pixel-column envelope decimation that
//!   never drops spikes.
//! - [`lttb`]: shape-preserving downsampling for sparklines.
//! - [`ticks`]: "nice number" axis ticks and label formatting.
//! - [`palette`]: curated trace colors and reserved warning colors.

pub mod geometry;
pub mod lttb;
pub mod palette;
pub mod pyramid;
pub mod ticks;

pub use palette::Rgb;
pub use pyramid::{Envelope, EnvelopeColumn, MinMaxPyramid};
