//! Per-frame analysis (DIR002, DIR003, DIR005), event classification and CAL001.

use crate::config::{CLAMP_TOL, CONF_MIN, FRAME_N, FS_F, HOP, MIN_FRAMES, SECTOR_DEG};
use crate::dsp::{fft_real, hann};
use crate::events::{find_events, frame_levels};
use crate::gcc::{ambiguous, gcc_phat, lag_to_angle, lag_window, peak_lag, speed_of_sound};
use crate::util::median;

/// Direction sector of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sector {
    Left,
    Center,
    Right,
    Unknown,
}

impl Sector {
    pub fn as_str(self) -> &'static str {
        match self {
            Sector::Left => "LEFT",
            Sector::Center => "CENTER",
            Sector::Right => "RIGHT",
            Sector::Unknown => "UNKNOWN",
        }
    }
}

/// Rule IDs that explain an UNKNOWN event or a rejected frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Evt001,
    Dir002,
    Dir003,
    Dir005,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Evt001 => "EVT001",
            Code::Dir002 => "DIR002",
            Code::Dir003 => "DIR003",
            Code::Dir005 => "DIR005",
        }
    }
}

/// Result of one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameResult {
    pub ok: bool,
    pub code: Option<Code>,
    pub r: f64,
    pub lag: Option<f64>,
    pub angle: Option<f64>,
}

/// One located event.
#[derive(Clone, Debug, PartialEq)]
pub struct LocatedEvent {
    /// Start of the first event frame, s.
    pub t_s: f64,
    pub sector: Sector,
    pub angle_deg: Option<f64>,
    pub conf: f64,
    pub code: Option<Code>,
    pub frames: usize,
    pub peak_db: f64,
    pub floor_db: f64,
    pub results: Vec<FrameResult>,
}

/// Result of a calibration.
#[derive(Clone, Debug, PartialEq)]
pub struct Calibration {
    pub offset_samples: f64,
    pub conf: f64,
    pub spacing_m: f64,
}

/// LEFT, CENTER or RIGHT from an angle in degrees.
pub fn sector(angle: f64) -> Sector {
    if angle <= -SECTOR_DEG {
        Sector::Left
    } else if angle >= SECTOR_DEG {
        Sector::Right
    } else {
        Sector::Center
    }
}

/// Analyze one frame of both channels.
pub fn analyze_frame(fl: &[f64], fr: &[f64], lmax: i64, c: f64, spacing_m: f64, offset: f64) -> FrameResult {
    let w = hann(fl.len());
    let wl: Vec<f64> = fl.iter().zip(w.iter()).map(|(a, b)| a * b).collect();
    let wr: Vec<f64> = fr.iter().zip(w.iter()).map(|(a, b)| a * b).collect();
    let (r, count) = gcc_phat(&fft_real(&wl), &fft_real(&wr), lmax);
    let mut res = FrameResult { ok: false, code: None, r: 0.0, lag: None, angle: None };
    if count == 0 {
        res.code = Some(Code::Dir002);
        return res;
    }
    let (lag, i0, r0) = peak_lag(&r, lmax);
    res.r = r0;
    res.lag = Some(lag);
    if r0 < CONF_MIN {
        res.code = Some(Code::Dir002);
        return res;
    }
    let (angle, s) = lag_to_angle(lag - offset, c, spacing_m);
    res.angle = Some(angle);
    if s.abs() > CLAMP_TOL {
        res.code = Some(Code::Dir003);
        return res;
    }
    if ambiguous(&r, i0) {
        res.code = Some(Code::Dir005);
        return res;
    }
    res.ok = true;
    res
}

/// Returns (sector, angle, conf, code) from the frame results of one event.
pub fn classify_event(results: &[FrameResult]) -> (Sector, Option<f64>, f64, Option<Code>) {
    let good: Vec<&FrameResult> = results.iter().filter(|x| x.ok).collect();
    if good.len() >= MIN_FRAMES {
        let angles: Vec<f64> = good.iter().map(|x| x.angle.unwrap_or(0.0)).collect();
        let rs: Vec<f64> = good.iter().map(|x| x.r).collect();
        let angle = median(&angles).unwrap_or(0.0);
        let conf = median(&rs).unwrap_or(0.0);
        return (sector(angle), Some(angle), conf, None);
    }
    let all_r: Vec<f64> = results.iter().map(|x| x.r).collect();
    let conf = median(&all_r).unwrap_or(0.0);
    // Most common rejection; ties go to the first in this order.
    let mut code = Code::Evt001;
    let mut best = 0usize;
    for name in [Code::Dir002, Code::Dir003, Code::Dir005] {
        let n = results.iter().filter(|x| !x.ok && x.code == Some(name)).count();
        if n > best {
            best = n;
            code = name;
        }
    }
    (Sector::Unknown, None, conf, Some(code))
}

/// Find the events of a recording and the direction of each.
pub fn locate_events(left: &[f64], right: &[f64], spacing_m: f64, temp_c: f64, offset: f64) -> Vec<LocatedEvent> {
    let c = speed_of_sound(temp_c);
    let lmax = lag_window(spacing_m, temp_c);
    let levels = frame_levels(left, right);
    let mut out = Vec::new();
    for ev in find_events(&levels) {
        let results: Vec<FrameResult> = ev
            .frames
            .iter()
            .map(|&i| {
                let a = i * HOP;
                analyze_frame(&left[a..a + FRAME_N], &right[a..a + FRAME_N], lmax, c, spacing_m, offset)
            })
            .collect();
        let (sec, angle_deg, conf, code) = classify_event(&results);
        out.push(LocatedEvent {
            t_s: (ev.start * HOP) as f64 / FS_F,
            sector: sec,
            angle_deg,
            conf,
            code,
            frames: ev.frames.len(),
            peak_db: ev.peak_db,
            floor_db: ev.floor_db,
            results,
        });
    }
    out
}

/// CAL001: returns (offset, conf), or None when the frames are not usable.
pub fn cal_from_results(results: &[FrameResult]) -> Option<(f64, f64)> {
    let good: Vec<&FrameResult> = results.iter().filter(|x| x.ok).collect();
    if good.len() < MIN_FRAMES {
        return None;
    }
    let lags: Vec<f64> = good.iter().filter_map(|x| x.lag).collect();
    let offset = median(&lags)?;
    if offset.abs() > 4.0 {
        return None;
    }
    let rs: Vec<f64> = good.iter().map(|x| x.r).collect();
    Some((offset, median(&rs)?))
}

/// Measure the lag offset of a 0 degree source. None means CAL001.
pub fn calibrate(left: &[f64], right: &[f64], spacing_m: f64, temp_c: f64) -> Option<Calibration> {
    let events = locate_events(left, right, spacing_m, temp_c, 0.0);
    if events.is_empty() {
        return None;
    }
    // The event with the most frames; a tie goes to the higher peak, then the first.
    let mut best = 0usize;
    for i in 1..events.len() {
        let a = &events[i];
        let b = &events[best];
        if a.frames > b.frames || (a.frames == b.frames && a.peak_db > b.peak_db) {
            best = i;
        }
    }
    let (offset_samples, conf) = cal_from_results(&events[best].results)?;
    Some(Calibration { offset_samples, conf, spacing_m })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::PyRandom;

    fn res(ok: bool, code: Option<Code>, r: f64, angle: f64) -> FrameResult {
        FrameResult { ok, code, r, lag: Some(1.0), angle: Some(angle) }
    }

    fn good(r: f64, angle: f64) -> FrameResult {
        res(true, None, r, angle)
    }

    fn bad(code: Code) -> FrameResult {
        FrameResult { ok: false, code: Some(code), r: 0.9, lag: Some(1.0), angle: None }
    }

    #[test]
    fn median_angle_and_conf() {
        let rs = vec![good(0.9, 10.0), good(0.8, 12.0), good(0.7, 50.0), good(0.95, 11.0), good(0.6, 13.0)];
        assert_eq!(classify_event(&rs), (Sector::Center, Some(12.0), 0.8, None));
    }

    #[test]
    fn min_frames() {
        let two = vec![good(0.9, 10.0), good(0.9, 10.0), bad(Code::Dir002)];
        assert_eq!(classify_event(&two).0, Sector::Unknown);
        let three = vec![good(0.9, 10.0), good(0.9, 10.0), good(0.9, 10.0)];
        assert_eq!(classify_event(&three).0, Sector::Center);
        assert_eq!(classify_event(&[good(0.9, 10.0), good(0.9, 10.0)]).3, Some(Code::Evt001));
    }

    #[test]
    fn unknown_code_tie_order() {
        let all = vec![bad(Code::Dir005), bad(Code::Dir003), bad(Code::Dir002)];
        assert_eq!(classify_event(&all).3, Some(Code::Dir002));
        let two = vec![bad(Code::Dir005), bad(Code::Dir003)];
        assert_eq!(classify_event(&two).3, Some(Code::Dir003));
        let most = vec![bad(Code::Dir005), bad(Code::Dir005), bad(Code::Dir003)];
        assert_eq!(classify_event(&most).3, Some(Code::Dir005));
    }

    #[test]
    fn sector_edges() {
        assert_eq!(sector(-15.0), Sector::Left);
        assert_eq!(sector(-14.99), Sector::Center);
        assert_eq!(sector(14.99), Sector::Center);
        assert_eq!(sector(15.0), Sector::Right);
        assert_eq!(sector(0.0), Sector::Center);
    }

    #[test]
    fn dir002_zero_frame_and_uncorrelated_noise() {
        let z = vec![0.0; FRAME_N];
        let c = speed_of_sound(20.0);
        let r = analyze_frame(&z, &z, 15, c, 0.15, 0.0);
        assert!(!r.ok);
        assert_eq!(r.code, Some(Code::Dir002));
        let mut rng = PyRandom::new(5);
        for _ in 0..20 {
            let fl: Vec<f64> = (0..FRAME_N).map(|_| rng.gauss(0.0, 0.1)).collect();
            let fr: Vec<f64> = (0..FRAME_N).map(|_| rng.gauss(0.0, 0.1)).collect();
            let r = analyze_frame(&fl, &fr, 15, c, 0.15, 0.0);
            assert_eq!(r.code, Some(Code::Dir002));
            assert!(r.r < CONF_MIN);
        }
    }

    #[test]
    fn cal001_needs_three_frames_and_small_offset() {
        let ok3 = vec![good(0.9, 0.0), good(0.8, 0.0), good(1.0, 0.0)];
        assert_eq!(cal_from_results(&ok3), Some((1.0, 0.9)));
        assert_eq!(cal_from_results(&ok3[..2]), None);
        let far: Vec<FrameResult> = (0..3)
            .map(|_| FrameResult { ok: true, code: None, r: 0.9, lag: Some(4.5), angle: Some(0.0) })
            .collect();
        assert_eq!(cal_from_results(&far), None);
    }
}
