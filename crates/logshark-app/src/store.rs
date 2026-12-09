//! Open logs, shared by all views.

use std::sync::Arc;

use gpui_kit::{Context, EventEmitter, SharedString};
use logshark_core::{Log, LogId};
use logshark_render::MinMaxPyramid;
use logshark_render::lttb::lttb_indices;
use rayon::prelude::*;

/// Points per channel sparkline.
pub const SPARK_POINTS: usize = 48;

/// A log plus view-ready derived data. Immutable once built.
pub struct LoadedLog {
    pub log: Arc<Log>,
    pub name: SharedString,
    /// Index into the trace palette used as this log's accent.
    pub accent: usize,
    /// Per-channel sparkline, normalized to `0..=1` (NaN = gap).
    pub sparks: Vec<Vec<f32>>,
    /// Per-channel min/max pyramid for fast decimation.
    pub pyramids: Arc<Vec<MinMaxPyramid>>,
}

impl LoadedLog {
    /// Build derived data. Runs on a background thread.
    pub fn build(log: Log) -> Self {
        let name = log
            .source
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Log {}", log.id.0 + 1));
        let (sparks, pyramids): (Vec<_>, Vec<_>) = log
            .channels
            .par_iter()
            .map(|ch| {
                (
                    sparkline(&log.time, &ch.data, ch.stats.min, ch.stats.max),
                    MinMaxPyramid::build(&ch.data),
                )
            })
            .unzip();
        Self {
            log: Arc::new(log),
            name: name.into(),
            accent: 0,
            sparks,
            pyramids: Arc::new(pyramids),
        }
    }
}

fn sparkline(time: &[f64], data: &[f32], min: f32, max: f32) -> Vec<f32> {
    let idx = lttb_indices(time, data, SPARK_POINTS);
    let span = max - min;
    idx.into_iter()
        .map(|i| {
            let v = data[i];
            if !span.is_finite() || span <= 0.0 {
                0.5
            } else {
                ((v - min) / span).clamp(0.0, 1.0)
            }
        })
        .collect()
}

pub enum StoreEvent {
    Changed,
}

#[derive(Default)]
pub struct LogStore {
    logs: Vec<LoadedLog>,
    active: Option<usize>,
    next_id: u32,
}

impl EventEmitter<StoreEvent> for LogStore {}

/// Palette stride between log accents so consecutive logs differ strongly.
const ACCENT_STRIDE: usize = 5;

impl LogStore {
    pub fn next_id(&mut self) -> LogId {
        let id = LogId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn add(&mut self, mut log: LoadedLog, cx: &mut Context<Self>) {
        log.accent = (self.logs.len() * ACCENT_STRIDE) % logshark_render::palette::TRACES.len();
        self.logs.push(log);
        self.active = Some(self.logs.len() - 1);
        cx.emit(StoreEvent::Changed);
        cx.notify();
    }

    pub fn remove(&mut self, id: LogId, cx: &mut Context<Self>) {
        self.logs.retain(|l| l.log.id != id);
        self.active = if self.logs.is_empty() {
            None
        } else {
            Some(self.active.unwrap_or(0).min(self.logs.len() - 1))
        };
        cx.emit(StoreEvent::Changed);
        cx.notify();
    }

    pub fn set_active(&mut self, id: LogId, cx: &mut Context<Self>) {
        if let Some(i) = self.logs.iter().position(|l| l.log.id == id) {
            self.active = Some(i);
            cx.emit(StoreEvent::Changed);
            cx.notify();
        }
    }

    pub fn get(&self, id: LogId) -> Option<&LoadedLog> {
        self.logs.iter().find(|l| l.log.id == id)
    }

    pub fn logs(&self) -> &[LoadedLog] {
        &self.logs
    }

    pub fn active(&self) -> Option<&LoadedLog> {
        self.active.and_then(|i| self.logs.get(i))
    }

    pub fn is_empty(&self) -> bool {
        self.logs.is_empty()
    }
}
