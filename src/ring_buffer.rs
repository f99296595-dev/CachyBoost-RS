//! Ultra-compact fixed-capacity f32 ring buffers (zero heap churn, ~4 KiB per channel).

pub const HISTORY_CAP: usize = 300; // 5 full minutes at 1 Hz (~1.2 KiB per channel!)

#[derive(Clone, Debug)]
pub struct RingChannel {
    buf: [f32; HISTORY_CAP],
    head: usize,
    len: usize,
}

impl Default for RingChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl RingChannel {
    pub const fn new() -> Self {
        Self {
            buf: [f32::NAN; HISTORY_CAP],
            head: 0,
            len: 0,
        }
    }

    pub fn push(&mut self, val: f32) {
        self.buf[self.head] = val;
        self.head = (self.head + 1) % HISTORY_CAP;
        if self.len < HISTORY_CAP {
            self.len += 1;
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// Chronological index `0..len()`.
    pub fn get(&self, idx: usize) -> f32 {
        if idx >= self.len {
            return f32::NAN;
        }
        if self.len < HISTORY_CAP {
            self.buf[idx]
        } else {
            self.buf[(self.head + idx) % HISTORY_CAP]
        }
    }

    /// Last `window` samples `(min, avg, max)` ignoring NaN.
    pub fn stats(&self, window: usize) -> Option<(f32, f32, f32)> {
        if self.len == 0 {
            return None;
        }
        let n = self.len.min(window.max(1));
        let start = self.len - n;
        let mut mn = f32::INFINITY;
        let mut mx = f32::NEG_INFINITY;
        let mut sum = 0.0f64;
        let mut cnt = 0usize;
        for i in start..self.len {
            let v = self.get(i);
            if v.is_nan() {
                continue;
            }
            if v < mn {
                mn = v;
            }
            if v > mx {
                mx = v;
            }
            sum += v as f64;
            cnt += 1;
        }
        if cnt == 0 {
            None
        } else {
            Some((mn, (sum / cnt as f64) as f32, mx))
        }
    }
}

#[derive(Default)]
pub struct HistoryStore {
    pub cpu_load: RingChannel,
    pub cpu_temp: RingChannel,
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
