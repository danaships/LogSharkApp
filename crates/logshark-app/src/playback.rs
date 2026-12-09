//! Real-time log playback: a playhead that advances with wall-clock time at a
//! chosen speed. Shared by the chart (draws and follows the playhead), the
//! transport bar and the gauges.

use std::time::{Duration, Instant};

use gpui_kit::{Context, EventEmitter, Task};

/// Playback speeds offered in the UI.
pub const SPEEDS: [f64; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
const TICK: Duration = Duration::from_millis(16);

/// Pure playback state, separated from GPUI for testing.
#[derive(Debug, Clone, PartialEq)]
pub struct Clock {
    /// Playhead time in log seconds. `None` until first set.
    pub time: Option<f64>,
    pub playing: bool,
    pub speed: f64,
    /// Playable range (union of open logs).
    pub range: Option<(f64, f64)>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            time: None,
            playing: false,
            speed: 1.0,
            range: None,
        }
    }
}

impl Clock {
    /// Advance by `elapsed` wall-clock seconds. Stops at the end of the range.
    pub fn advance(&mut self, elapsed: f64) {
        let (Some((lo, hi)), true) = (self.range, self.playing) else {
            return;
        };
        let t = self.time.unwrap_or(lo) + elapsed * self.speed;
        if t >= hi {
            self.time = Some(hi);
            self.playing = false;
        } else {
            self.time = Some(t.max(lo));
        }
    }

    /// Start or pause. Playing from the end restarts at the beginning.
    pub fn toggle(&mut self) {
        let Some((lo, hi)) = self.range else { return };
        if self.playing {
            self.playing = false;
            return;
        }
        let t = self.time.unwrap_or(lo);
        self.time = Some(if t >= hi - 1e-9 { lo } else { t.clamp(lo, hi) });
        self.playing = true;
    }

    pub fn seek(&mut self, t: f64) {
        if let Some((lo, hi)) = self.range {
            self.time = Some(t.clamp(lo, hi));
        }
    }

    pub fn set_range(&mut self, range: Option<(f64, f64)>) {
        self.range = range;
        match range {
            None => {
                self.time = None;
                self.playing = false;
            }
            Some((lo, hi)) => {
                if let Some(t) = self.time {
                    self.time = Some(t.clamp(lo, hi));
                }
            }
        }
    }

    /// Fraction of the range played, `0..=1`.
    pub fn progress(&self) -> f32 {
        match (self.range, self.time) {
            (Some((lo, hi)), Some(t)) if hi > lo => ((t - lo) / (hi - lo)).clamp(0.0, 1.0) as f32,
            _ => 0.0,
        }
    }
}

pub enum PlaybackEvent {
    /// The playhead moved (tick, seek or range change).
    Moved,
}

/// GPUI entity wrapping [`Clock`] with a ~60 Hz tick task while playing.
pub struct Playback {
    clock: Clock,
    ticker: Option<Task<()>>,
}

impl EventEmitter<PlaybackEvent> for Playback {}

impl Playback {
    pub fn new() -> Self {
        Self {
            clock: Clock::default(),
            ticker: None,
        }
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.clock.toggle();
        self.sync_ticker(cx);
        self.moved(cx);
    }

    pub fn seek(&mut self, t: f64, cx: &mut Context<Self>) {
        self.clock.seek(t);
        self.moved(cx);
    }

    pub fn jump_to_start(&mut self, cx: &mut Context<Self>) {
        if let Some((lo, _)) = self.clock.range {
            self.seek(lo, cx);
        }
    }

    pub fn set_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.clock.speed = speed.clamp(0.01, 1000.0);
        cx.notify();
    }

    pub fn set_range(&mut self, range: Option<(f64, f64)>, cx: &mut Context<Self>) {
        if self.clock.range != range {
            self.clock.set_range(range);
            self.sync_ticker(cx);
            self.moved(cx);
        }
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        cx.emit(PlaybackEvent::Moved);
        cx.notify();
    }

    /// Run the tick loop exactly while playing.
    fn sync_ticker(&mut self, cx: &mut Context<Self>) {
        if !self.clock.playing {
            self.ticker = None;
            return;
        }
        if self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(TICK).await;
                let now = Instant::now();
                let elapsed = (now - last).as_secs_f64();
                last = now;
                let keep_going = this
                    .update(cx, |p, cx| {
                        p.clock.advance(elapsed);
                        p.moved(cx);
                        if !p.clock.playing {
                            p.ticker = None;
                        }
                        p.clock.playing
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Clock {
        Clock {
            range: Some((0.0, 10.0)),
            ..Clock::default()
        }
    }

    #[test]
    fn advances_at_speed_and_stops_at_end() {
        let mut c = clock();
        c.toggle();
        assert!(c.playing);
        c.speed = 2.0;
        c.advance(1.5);
        assert_eq!(c.time, Some(3.0));
        c.advance(100.0);
        assert_eq!(c.time, Some(10.0));
        assert!(!c.playing);
    }

    #[test]
    fn paused_clock_does_not_move() {
        let mut c = clock();
        c.seek(4.0);
        c.advance(1.0);
        assert_eq!(c.time, Some(4.0));
    }

    #[test]
    fn play_from_end_restarts() {
        let mut c = clock();
        c.seek(10.0);
        c.toggle();
        assert_eq!(c.time, Some(0.0));
        assert!(c.playing);
    }

    #[test]
    fn seek_and_range_clamp() {
        let mut c = clock();
        c.seek(-5.0);
        assert_eq!(c.time, Some(0.0));
        c.seek(8.0);
        c.set_range(Some((0.0, 5.0)));
        assert_eq!(c.time, Some(5.0));
        c.set_range(None);
        assert_eq!(c.time, None);
        c.toggle();
        assert!(!c.playing, "nothing to play without a range");
    }

    #[test]
    fn progress_fraction() {
        let mut c = clock();
        c.seek(2.5);
        assert_eq!(c.progress(), 0.25);
    }
}
