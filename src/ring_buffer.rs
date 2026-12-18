//! Bounded telemetry history. All channels share a monotonic timeline.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::config::{ChartWindow, MIN_POLL_MS};
use crate::telemetry::TelemetryFrame;

// Include both endpoints of a five-minute window at the fastest supported cadence.
pub const HISTORY_CAP: usize = ChartWindow::Long.seconds() * 1000 / MIN_POLL_MS as usize + 1;

#[derive(Clone, Debug)]
pub struct Ring<T>(VecDeque<T>);

impl<T> Default for Ring<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Ring<T> {
    pub fn new() -> Self {
        Self(VecDeque::with_capacity(HISTORY_CAP))
    }

    pub fn push(&mut self, value: T) {
        if self.len() == HISTORY_CAP {
            self.0.pop_front();
        }
        self.0.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

pub type RingChannel = Ring<f32>;

impl RingChannel {
    pub fn get(&self, idx: usize) -> f32 {
        self.0.get(idx).copied().unwrap_or(f32::NAN)
    }

    /// Last N readings, excluding missing or invalid values.
    pub fn stats(&self, count: usize) -> Option<(f32, f32, f32)> {
        let start = self.len().saturating_sub(count);
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.0f64;
        let mut n = 0;
        for &v in self.0.range(start..).filter(|v| v.is_finite()) {
            min = min.min(v);
            max = max.max(v);
            sum += f64::from(v);
            n += 1;
        }
        (n > 0).then(|| (min, (sum / n as f64) as f32, max))
    }
}

#[derive(Clone, Default)]
pub struct HistoryStore {
    times: Ring<Instant>,
    pub cpu_load: RingChannel,
    pub cpu_temp: RingChannel,
    pub cpu_clock: RingChannel,
    pub gpu_load: RingChannel,
    pub gpu_temp: RingChannel,
    pub gpu_vram: RingChannel,
    pub ram_pct: RingChannel,
    pub swap_pct: RingChannel,
    pub disk_read_mbps: RingChannel,
    pub disk_write_mbps: RingChannel,
    pub net_rx_mbps: RingChannel,
    pub net_tx_mbps: RingChannel,
}

impl HistoryStore {
    pub fn push(&mut self, now: Instant, frame: &TelemetryFrame) {
        let gpu = &frame.gpu;
        let vram_pct = match (gpu.vram_used, gpu.vram_total) {
            (Some(u), Some(t)) if t > 0 => (u as f64 / t as f64 * 100.0) as f32,
            _ => f32::NAN,
        };
        // Throughput needs a previous counter reading to be meaningful.
        let first = self.times.len() == 0;
        let rate = |bps: f64| {
            if first {
                f32::NAN
            } else {
                (bps / 1048576.0) as f32
            }
        };
        self.times.push(now);
        self.cpu_load.push(frame.cpu.total_load);
        self.cpu_clock.push(frame.cpu.avg_freq_mhz.unwrap_or(f32::NAN));
        self.cpu_temp.push(frame.cpu.temp_c.unwrap_or(f32::NAN));
        self.gpu_load.push(gpu.load_pct.unwrap_or(f32::NAN));
        self.gpu_temp.push(gpu.temp_c.unwrap_or(f32::NAN));
        self.gpu_vram.push(vram_pct);
        self.ram_pct.push(frame.mem.percent_used);
        self.swap_pct.push(frame.mem.swap_pct);
        self.disk_read_mbps.push(rate(frame.storage.total_read_bps));
        self.disk_write_mbps
            .push(rate(frame.storage.total_write_bps));
        self.net_rx_mbps.push(rate(frame.net.rx_bps));
        self.net_tx_mbps.push(rate(frame.net.tx_bps));
    }

    pub fn window(&self, window: ChartWindow) -> TimeWindow<'_> {
        let times = &self.times.0;
        let span = Duration::from_secs(window.seconds() as u64);
        let start = times.back().map_or(0, |end| {
            times.partition_point(|t| end.duration_since(*t) > span)
        });
        TimeWindow { times, start }
    }
}

/// Indices are chronological and refer to the same samples in every channel.
#[derive(Clone, Copy)]
pub struct TimeWindow<'a> {
    times: &'a VecDeque<Instant>,
    start: usize,
}

impl TimeWindow<'_> {
    pub fn indices(self) -> std::ops::Range<usize> {
        self.start..self.times.len()
    }

    pub fn age(self, idx: usize) -> Duration {
        self.times[self.times.len() - 1].duration_since(self.times[idx])
    }

    pub fn span(self) -> Duration {
        self.indices()
            .next()
            .map_or(Duration::ZERO, |i| self.age(i))
    }

    pub fn position(self, idx: usize) -> f32 {
        let span = self.span().as_secs_f32();
        if span == 0.0 {
            1.0
        } else {
            1.0 - self.age(idx).as_secs_f32() / span
        }
    }

    pub fn nearest(self, position: f32) -> Option<usize> {
        let last = self.indices().next_back()?;
        let target = self.times[self.start] + self.span().mul_f32(position.clamp(0.0, 1.0));
        let right = self
            .times
            .partition_point(|t| *t < target)
            .clamp(self.start, last);
        if right > self.start
            && target.duration_since(self.times[right - 1])
                < self.times[right].duration_since(target)
        {
            Some(right - 1)
        } else {
            Some(right)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_windows_follow_elapsed_time_after_wraparound() {
        let mut h = HistoryStore::default();
        let start = Instant::now();
        let mut frame = TelemetryFrame::default();
        for i in 0..=HISTORY_CAP {
            frame.cpu.total_load = i as f32;
            frame.gpu.load_pct = Some(i as f32);
            h.push(start + Duration::from_millis(i as u64 * 250), &frame);
        }
        for window in ChartWindow::ALL {
            let view = h.window(window);
            assert_eq!(view.span().as_secs(), window.seconds() as u64);
            assert_eq!(view.indices().len(), window.seconds() * 4 + 1);
            let first = view.nearest(0.0).unwrap();
            assert_eq!(first, HISTORY_CAP - view.indices().len());
            assert_eq!(h.cpu_load.get(first), (first + 1) as f32);
            assert_eq!(h.gpu_load.get(first), h.cpu_load.get(first));
            assert_eq!(view.nearest(1.0), Some(HISTORY_CAP - 1));
        }
    }

    #[test]
    fn irregular_samples_and_gaps_share_one_cursor() {
        let mut h = HistoryStore::default();
        let start = Instant::now();
        assert_eq!(h.window(ChartWindow::Short).nearest(0.5), None);
        let mut f = TelemetryFrame::default();
        for (seconds, temp) in [
            (0, Some(99.0)),
            (2, None),
            (4, Some(40.0)),
            (12, Some(60.0)),
            (62, None),
        ] {
            f.cpu.temp_c = temp;
            h.push(start + Duration::from_secs(seconds), &f);
        }
        let view = h.window(ChartWindow::Short);
        assert_eq!(view.indices(), 1..5);
        assert_eq!(view.nearest(0.04), Some(2));
        assert_eq!(view.nearest(0.20), Some(3));
        assert!((view.position(3) - 1.0 / 6.0).abs() < 0.0001);
        assert_eq!(
            h.cpu_temp.stats(view.indices().len()),
            Some((40.0, 50.0, 60.0))
        );
        assert_eq!(h.gpu_temp.stats(5), None);
        assert!(h.disk_read_mbps.get(0).is_nan());
        assert_eq!(h.disk_read_mbps.get(1), 0.0);
    }
}
