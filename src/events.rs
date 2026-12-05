//! Frame levels, the noise floor and EVT001 event runs.

use crate::config::{EVENT_DB, FLOOR_RISE, FRAME_N, FS_F, GAP_S, HOP, MIN_EVENT_S};

/// One event: a run of event frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Index of the first event frame.
    pub start: usize,
    /// Indexes of the event frames.
    pub frames: Vec<usize>,
    /// Highest frame level in the run, dB.
    pub peak_db: f64,
    /// Floor at the start frame, dB.
    pub floor_db: f64,
}

/// Number of whole frames in a signal.
pub fn frame_count(n_samples: usize) -> usize {
    if n_samples < FRAME_N {
        0
    } else {
        (n_samples - FRAME_N) / HOP + 1
    }
}

/// Level in dB of one frame (both channels). A full-scale sine reads 0 dB.
pub fn frame_level(left: &[f64], right: &[f64]) -> f64 {
    let mut ss = 0.0_f64;
    for v in left {
        ss += v * v;
    }
    for v in right {
        ss += v * v;
    }
    10.0 * (ss / (2.0 * left.len() as f64) + 1e-12).log10() + 3.01
}

/// Level of each frame.
pub fn frame_levels(left: &[f64], right: &[f64]) -> Vec<f64> {
    (0..frame_count(left.len()))
        .map(|i| {
            let a = i * HOP;
            frame_level(&left[a..a + FRAME_N], &right[a..a + FRAME_N])
        })
        .collect()
}

/// One floor step. Returns (new floor, is event frame).
pub fn step_floor(floor: f64, level: f64) -> (f64, bool) {
    if level >= floor + EVENT_DB {
        (floor, true)
    } else if level < floor {
        (level, false)
    } else {
        (floor + FLOOR_RISE * (level - floor), false)
    }
}

/// EVT001: find events. Gaps up to GAP_S join; runs under MIN_EVENT_S drop.
pub fn find_events(levels: &[f64]) -> Vec<Event> {
    let gap_max = (GAP_S * FS_F / HOP as f64) as usize;
    let mut floor = match levels.first() {
        Some(&v) => v,
        None => return Vec::new(),
    };
    let mut floors: Vec<f64> = Vec::with_capacity(levels.len());
    let mut hits: Vec<usize> = Vec::new();
    for (i, &lv) in levels.iter().enumerate() {
        floors.push(floor);
        let (next, hit) = step_floor(floor, lv);
        floor = next;
        if hit {
            hits.push(i);
        }
    }
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for i in hits {
        let join = match runs.last() {
            Some(run) => i - run[run.len() - 1] - 1 <= gap_max,
            None => false,
        };
        if join {
            let last = runs.len() - 1;
            runs[last].push(i);
        } else {
            runs.push(vec![i]);
        }
    }
    let mut events = Vec::new();
    for run in runs {
        let first = run[0];
        let last = run[run.len() - 1];
        let dur = ((last - first) * HOP + FRAME_N) as f64 / FS_F;
        if dur < MIN_EVENT_S {
            continue;
        }
        let peak_db = run.iter().map(|&i| levels[i]).fold(f64::NEG_INFINITY, f64::max);
        events.push(Event { start: first, peak_db, floor_db: floors[first], frames: run });
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn run(idx: &[usize]) -> Vec<Event> {
        let mut lv = vec![-60.0; 60];
        for &i in idx {
            lv[i] = -30.0;
        }
        find_events(&lv)
    }

    #[test]
    fn floor_rules() {
        assert_eq!(step_floor(-50.0, -55.0), (-55.0, false));
        let (fl, hit) = step_floor(-50.0, -40.0);
        assert!(!hit);
        assert!((fl - (-50.0 + 0.01 * 10.0)).abs() < 1e-12);
        assert_eq!(step_floor(-50.0, -35.0), (-50.0, true));
        let mut lv = vec![-60.0, -60.0, -30.0, -30.0, -30.0];
        lv.extend(vec![-60.0; 3]);
        assert_eq!(find_events(&lv)[0].floor_db, -60.0);
    }

    #[test]
    fn evt001_bridge_and_minimum() {
        assert_eq!(run(&[10, 11, 12, 19]).len(), 1); // gap of 6 frames: joined
        assert_eq!(run(&[10, 11, 12, 20, 21, 22]).len(), 2); // gap of 7 frames: split
        assert_eq!(run(&[10, 11]).len(), 0); // 0.048 s: too short
        assert_eq!(run(&[10, 11, 12]).len(), 1);
        assert_eq!(run(&[10, 11, 12, 19])[0].frames, vec![10, 11, 12, 19]);
    }

    #[test]
    fn full_scale_sine_level() {
        let x: Vec<f64> = (0..FRAME_N).map(|i| (2.0 * PI * 1000.0 * i as f64 / FS_F).sin()).collect();
        assert!(frame_level(&x, &x).abs() < 0.05);
        assert_eq!(frame_count(FRAME_N - 1), 0);
        assert_eq!(frame_count(FRAME_N + HOP), 2);
    }
}
