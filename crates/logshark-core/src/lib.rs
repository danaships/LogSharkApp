//! LogShark core data model.
//!
//! Data is stored column-wise: every [`Channel`] owns one contiguous `Vec<f32>`
//! and every [`Log`] owns one shared `Vec<f64>` time vector (seconds from log
//! start). Missing samples are `NaN`. This crate is UI-agnostic.

mod category;
mod channel;
mod log;
mod units;

pub use category::Category;
pub use channel::{Channel, ChannelId, ChannelStats, Origin};
pub use log::{Log, LogId, SourceInfo, TimeBaseError, index_at, interpolate, median_interval};
pub use units::{Quantity, Unit};
