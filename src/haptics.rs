//! HAP001 cue patterns and the HAP002 limiter.

use crate::config::{EVENT_DB, FS_F, HOLDOFF_S, HOP, MIN_FRAMES};
use crate::direction::Sector;
use crate::util::py_sum;

/// Which motor a cue drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motor {
    Left,
    Right,
    Both,
}

impl Motor {
    pub fn as_str(self) -> &'static str {
        match self {
            Motor::Left => "left",
            Motor::Right => "right",
            Motor::Both => "both",
        }
    }
}

/// One haptic cue.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub t_s: f64,
    pub sector: Sector,
    pub motor: Motor,
    pub count: u32,
    pub on_ms: u32,
    pub off_ms: u32,
    pub duty: f64,
}

/// HAP001 pattern of a sector: (motor, pulses, on ms, off ms). None for UNKNOWN.
pub fn pattern(sector: Sector) -> Option<(Motor, u32, u32, u32)> {
    match sector {
        Sector::Left => Some((Motor::Left, 3, 120, 120)),
        Sector::Right => Some((Motor::Right, 3, 120, 120)),
        Sector::Center => Some((Motor::Both, 2, 250, 250)),
        Sector::Unknown => None,
    }
}

/// PWM duty from 0.4 to 1.0 by how far the sound is above the event level.
pub fn duty(peak_db: f64, floor_db: f64) -> f64 {
    let x = (peak_db - floor_db - EVENT_DB) / 25.0;
    0.4 + 0.6 * x.clamp(0.0, 1.0)
}

/// Cue time: the event start plus MIN_FRAMES hops.
pub fn cue_time(start_s: f64) -> f64 {
    start_s + (MIN_FRAMES * HOP) as f64 / FS_F
}

/// HAP001: the cue for an event, or None for UNKNOWN.
pub fn make_cue(t_s: f64, sector: Sector, peak_db: f64, floor_db: f64) -> Option<Cue> {
    let (motor, count, on_ms, off_ms) = pattern(sector)?;
    Some(Cue { t_s: cue_time(t_s), sector, motor, count, on_ms, off_ms, duty: duty(peak_db, floor_db) })
}

/// On-intervals as (motor, start s, end s). Both gives the left and the right motor.
pub fn intervals(cue: &Cue) -> Vec<(Motor, f64, f64)> {
    let motors = match cue.motor {
        Motor::Both => vec![Motor::Left, Motor::Right],
        m => vec![m],
    };
    let mut out = Vec::new();
    for m in motors {
        for p in 0..cue.count {
            let a = cue.t_s + (p * (cue.on_ms + cue.off_ms)) as f64 / 1000.0;
            out.push((m, a, a + cue.on_ms as f64 / 1000.0));
        }
    }
    out
}

/// HAP002: hold-off between cues, and a cap on motor on-time.
#[derive(Clone, Debug)]
pub struct Limiter {
    pub holdoff_s: f64,
    pub window_s: f64,
    pub max_frac: f64,
    last: Option<f64>,
    on: Vec<(Motor, f64, f64)>,
}

impl Default for Limiter {
    fn default() -> Self {
        Limiter::new(HOLDOFF_S)
    }
}

impl Limiter {
    pub fn new(holdoff_s: f64) -> Limiter {
        Limiter { holdoff_s, window_s: 2.0, max_frac: 0.5, last: None, on: Vec::new() }
    }

    /// Largest on-time of one motor in any window that starts or ends at an interval edge.
    fn worst(&self, motor: Motor, items: &[(Motor, f64, f64)]) -> f64 {
        let spans: Vec<(f64, f64)> = items.iter().filter(|x| x.0 == motor).map(|x| (x.1, x.2)).collect();
        let mut starts: Vec<f64> = spans.iter().map(|s| s.0).collect();
        starts.extend(spans.iter().map(|s| s.1 - self.window_s));
        let mut worst = 0.0_f64;
        for w0 in starts {
            let w1 = w0 + self.window_s;
            let tot = py_sum(spans.iter().map(|&(a, b)| (b.min(w1) - a.max(w0)).max(0.0)));
            worst = worst.max(tot);
        }
        worst
    }

    /// Returns true and records the cue, or false when HAP002 blocks it.
    pub fn allow(&mut self, cue: &Cue) -> bool {
        if let Some(last) = self.last {
            if cue.t_s - last < self.holdoff_s {
                return false;
            }
        }
        let horizon = cue.t_s - 2.0 * self.window_s;
        let mut items: Vec<(Motor, f64, f64)> = self.on.iter().filter(|x| x.2 > horizon).copied().collect();
        items.extend(intervals(cue));
        let cap = self.max_frac * self.window_s + 1e-9;
        for motor in [Motor::Left, Motor::Right] {
            if self.worst(motor, &items) > cap {
                return false;
            }
        }
        self.on = items;
        self.last = Some(cue.t_s);
        true
    }
}

/// Returns (sent cues, cues dropped by HAP002) for cues in time order.
pub fn schedule(cues: Vec<Cue>, limiter: &mut Limiter) -> (Vec<Cue>, Vec<Cue>) {
    let mut sent = Vec::new();
    let mut dropped = Vec::new();
    for cue in cues {
        if limiter.allow(&cue) {
            sent.push(cue);
        } else {
            dropped.push(cue);
        }
    }
    (sent, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(sector: Sector, t: f64) -> Cue {
        make_cue(t, sector, -20.0, -60.0).unwrap()
    }

    #[test]
    fn hap001_patterns() {
        let left = cue(Sector::Left, 1.0);
        assert_eq!((left.motor, left.count, left.on_ms, left.off_ms), (Motor::Left, 3, 120, 120));
        let right = cue(Sector::Right, 1.0);
        assert_eq!((right.motor, right.count), (Motor::Right, 3));
        let mid = cue(Sector::Center, 1.0);
        assert_eq!((mid.motor, mid.count, mid.on_ms, mid.off_ms), (Motor::Both, 2, 250, 250));
        assert!(make_cue(1.0, Sector::Unknown, -20.0, -60.0).is_none());
        assert!((left.t_s - (1.0 + 3.0 * 512.0 / 32000.0)).abs() < 1e-12);
        assert_eq!(intervals(&left).len(), 3);
        assert_eq!(intervals(&mid).len(), 4);
        let iv = intervals(&left);
        assert!((iv[1].1 - iv[0].1 - 0.24).abs() < 1e-12);
    }

    #[test]
    fn duty_bounds() {
        assert!((duty(-45.0, -60.0) - 0.4).abs() < 1e-12); // exactly EVENT_DB above
        assert!((duty(-20.0, -60.0) - 1.0).abs() < 1e-12); // 40 dB above
        assert!((duty(0.0, -60.0) - 1.0).abs() < 1e-12); // clamped
        assert!((duty(-60.0, -60.0) - 0.4).abs() < 1e-12); // clamped
        assert!((duty(-32.5, -60.0) - 0.7).abs() < 1e-12);
    }

    #[test]
    fn hap002_holdoff() {
        let cues = vec![cue(Sector::Left, 1.0), cue(Sector::Right, 1.5), cue(Sector::Left, 2.1)];
        let (sent, dropped) = schedule(cues, &mut Limiter::default());
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].sector, Sector::Left);
        assert_eq!(sent[1].sector, Sector::Left);
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].sector, Sector::Right);
    }

    #[test]
    fn hap002_motor_window() {
        let mut lim = Limiter::new(0.0);
        let cues: Vec<Cue> = [-0.048, 0.752, 1.552].iter().map(|&t| cue(Sector::Center, t)).collect();
        assert!(lim.allow(&cues[0]));
        assert!(lim.allow(&cues[1])); // 1.0 s on in 2 s: exactly 50 %
        assert!(!lim.allow(&cues[2])); // would pass 50 %
    }
}
