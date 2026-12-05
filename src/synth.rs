//! Synthetic test scenes. All levels are RMS values in dBFS.
//! With the same seed the scenes equal those of the original (to within 1 LSB).

use std::f64::consts::PI;

use crate::config::{FS, FS_F};
use crate::direction::{Code, Sector};
use crate::gcc::speed_of_sound;
use crate::json::Json;
use crate::rng::PyRandom;
use crate::util::py_sum;
use crate::wav::write_wav;

pub const SPACING: f64 = 0.15;
pub const TEMP_C: f64 = 20.0;
pub const SECONDS: f64 = 3.0;
pub const NOISE_DB: f64 = -60.0;
pub const SRC_DB: f64 = -20.0;
/// Whole samples, left channel later (lag +2).
pub const CAL_OFFSET: f64 = 2.0;
/// Half length of the 63-tap delay filter.
pub const TAPS: usize = 31;

/// One sound source in a scene.
#[derive(Clone, Debug)]
pub struct Source {
    pub signal: Vec<f64>,
    pub start_s: f64,
    pub angle_deg: f64,
    pub gain: f64,
}

/// One expected event of a sample file.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpectedEvent {
    pub sector: Sector,
    pub angle: Option<i64>,
    pub tol: Option<i64>,
    pub code: Option<Code>,
}

/// Expected result of one sample file.
#[derive(Clone, Debug, PartialEq)]
pub struct Expected {
    pub name: String,
    pub events: Vec<ExpectedEvent>,
    /// True when the file needs the calibration offset.
    pub cal: bool,
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// White noise with an RMS level of `db`.
pub fn noise(rng: &mut PyRandom, n: usize, db: f64) -> Vec<f64> {
    let a = amp(db);
    (0..n).map(|_| rng.gauss(0.0, a)).collect()
}

/// Delay x by d samples (d >= 0, may be fractional) with a 63-tap Hann-windowed sinc.
pub fn delay(x: &[f64], d: f64) -> Vec<f64> {
    let i = d.floor() as usize;
    let f = d - i as f64;
    let taps = TAPS as i64;
    let coef: Vec<f64> = (-taps..=taps)
        .map(|m| {
            let t = m as f64 - f;
            let s = if t == 0.0 { 1.0 } else { (PI * t).sin() / (PI * t) };
            s * 0.5 * (1.0 + (PI * m as f64 / (taps + 1) as f64).cos())
        })
        .collect();
    // rev[t] holds the tap for x[n - i - TAPS + t].
    let rev: Vec<f64> = coef.iter().rev().copied().collect();
    let pad = 64usize;
    let mut xp = vec![0.0; pad];
    xp.extend_from_slice(x);
    xp.extend(std::iter::repeat(0.0).take(pad + i + 1));
    let width = 2 * TAPS + 1;
    let out_len = x.len() + i + TAPS + 1;
    (0..out_len)
        .map(|n| {
            let a = pad + n - i - TAPS;
            py_sum(xp[a..a + width].iter().zip(rev.iter()).map(|(p, q)| p * q))
        })
        .collect()
}

fn add(buf: &mut [f64], seg: &[f64], start: usize) {
    for (j, v) in seg.iter().enumerate() {
        if start + j < buf.len() {
            buf[start + j] += *v;
        }
    }
}

/// Mix sources into two noisy channels. `extra` delays the left channel (samples).
pub fn scene(rng: &mut PyRandom, sources: &[Source], noise_db: f64, extra: f64) -> (Vec<f64>, Vec<f64>) {
    let n = (SECONDS * FS_F) as usize;
    let mut left = noise(rng, n, noise_db);
    let mut right = noise(rng, n, noise_db);
    let c = speed_of_sound(TEMP_C);
    for src in sources {
        let lag = SPACING * (src.angle_deg * (PI / 180.0)).sin() / c * FS_F;
        let dl = lag.max(0.0) + extra;
        let dr = (-lag).max(0.0);
        let s0 = (src.start_s * FS_F).round_ties_even() as usize;
        let seg_l: Vec<f64> = delay(&src.signal, dl).iter().map(|v| src.gain * v).collect();
        let seg_r: Vec<f64> = delay(&src.signal, dr).iter().map(|v| src.gain * v).collect();
        add(&mut left, &seg_l, s0);
        add(&mut right, &seg_r, s0);
    }
    (left, right)
}

/// Noise burst.
pub fn burst(rng: &mut PyRandom, seconds: f64, db: f64) -> Vec<f64> {
    noise(rng, (seconds * FS_F) as usize, db)
}

/// Clap: noise with an 80 ms decay.
pub fn clap(rng: &mut PyRandom, db: f64) -> Vec<f64> {
    let n = (0.5 * FS_F) as usize;
    let a = amp(db);
    (0..n).map(|i| rng.gauss(0.0, a) * (-(i as f64) / FS_F / 0.08).exp()).collect()
}

/// Harmonic tone. Each harmonic is 3 dB below the one before it.
pub fn voice(rng: &mut PyRandom, db: f64) -> Vec<f64> {
    let f0 = 150.0;
    let step_db = -3.0;
    let n = FS;
    let parts: Vec<(f64, f64, f64)> = (1..=20)
        .map(|h: i64| (f0 * h as f64, amp(step_db * (h - 1) as f64), rng.uniform(0.0, 2.0 * PI)))
        .collect();
    let x: Vec<f64> = (0..n)
        .map(|i| py_sum(parts.iter().map(|&(f, a, p)| a * (2.0 * PI * f * i as f64 / FS_F + p).sin())))
        .collect();
    let rms = (py_sum(x.iter().map(|v| v * v)) / n as f64).sqrt();
    x.iter().map(|v| v * amp(db) / rms).collect()
}

/// Pure tone of 1 s.
pub fn tone(freq: f64, db: f64) -> Vec<f64> {
    let a = amp(db) * 2f64.sqrt();
    (0..FS).map(|i| a * (2.0 * PI * freq * i as f64 / FS_F).sin()).collect()
}

fn src(signal: Vec<f64>, start_s: f64, angle_deg: f64, gain: f64) -> Source {
    Source { signal, start_s, angle_deg, gain }
}

fn push(out: &mut Vec<(String, Vec<f64>, Vec<f64>)>, name: &str, lr: (Vec<f64>, Vec<f64>)) {
    out.push((name.to_string(), lr.0, lr.1));
}

/// All sample files in the order of the original: (name, left, right).
pub fn build(seed: i64) -> Vec<(String, Vec<f64>, Vec<f64>)> {
    let mut rng = PyRandom::new(seed);
    let mut out: Vec<(String, Vec<f64>, Vec<f64>)> = Vec::new();
    for (name, ang) in [("burst_l60", -60.0), ("burst_l30", -30.0), ("burst_c0", 0.0), ("burst_r30", 30.0), ("burst_r60", 60.0)] {
        let sig = burst(&mut rng, 0.3, SRC_DB);
        let lr = scene(&mut rng, &[src(sig, 1.0, ang, 1.0)], NOISE_DB, 0.0);
        push(&mut out, &format!("{}.wav", name), lr);
    }
    let sig = clap(&mut rng, SRC_DB);
    let lr = scene(&mut rng, &[src(sig, 1.0, 45.0, 1.0)], NOISE_DB, 0.0);
    push(&mut out, "clap_r45.wav", lr);
    let sig = voice(&mut rng, SRC_DB);
    let lr = scene(&mut rng, &[src(sig, 1.0, -20.0, 1.0)], NOISE_DB, 0.0);
    push(&mut out, "voice_l20.wav", lr);
    let sig = burst(&mut rng, 0.3, SRC_DB);
    let lr = scene(&mut rng, &[src(sig, 1.0, 30.0, 1.0)], -40.0, 0.0);
    push(&mut out, "noisy_r30.wav", lr);
    let b = burst(&mut rng, 0.3, SRC_DB);
    let lr = scene(&mut rng, &[src(b.clone(), 1.0, -40.0, 1.0), src(b, 1.02, 50.0, amp(-12.0))], NOISE_DB, 0.0);
    push(&mut out, "echo_l40.wav", lr);
    // Diffuse: two different bursts, one per channel.
    let n = (SECONDS * FS_F) as usize;
    let mut left = noise(&mut rng, n, NOISE_DB);
    let mut right = noise(&mut rng, n, NOISE_DB);
    let bl = burst(&mut rng, 0.5, SRC_DB);
    add(&mut left, &bl, FS);
    let br = burst(&mut rng, 0.5, SRC_DB);
    add(&mut right, &br, FS);
    push(&mut out, "diffuse.wav", (left, right));
    let lr = scene(&mut rng, &[src(tone(3000.0, SRC_DB), 1.0, 30.0, 1.0)], NOISE_DB, 0.0);
    push(&mut out, "tone3k_r30.wav", lr);
    let a = burst(&mut rng, 0.3, SRC_DB);
    let b = burst(&mut rng, 0.3, SRC_DB);
    let lr = scene(&mut rng, &[src(a, 0.5, -45.0, 1.0), src(b, 2.0, 45.0, 1.0)], NOISE_DB, 0.0);
    push(&mut out, "two_sources.wav", lr);
    let lr = scene(&mut rng, &[], NOISE_DB, 0.0);
    push(&mut out, "quiet.wav", lr);
    let sig = burst(&mut rng, 0.3, SRC_DB);
    let lr = scene(&mut rng, &[src(sig, 1.0, 0.0, 1.0)], NOISE_DB, CAL_OFFSET);
    push(&mut out, "cal_c0.wav", lr);
    let sig = burst(&mut rng, 0.3, SRC_DB);
    let lr = scene(&mut rng, &[src(sig, 1.0, 30.0, 1.0)], NOISE_DB, CAL_OFFSET);
    push(&mut out, "r30_off.wav", lr);
    out
}

fn ev(sector: Sector, angle: i64, tol: i64) -> ExpectedEvent {
    ExpectedEvent { sector, angle: Some(angle), tol: Some(tol), code: None }
}

fn unknown(code: Code) -> ExpectedEvent {
    ExpectedEvent { sector: Sector::Unknown, angle: None, tol: None, code: Some(code) }
}

/// Expected results of the 14 sample files (cal_c0.wav is the calibration input).
pub fn expected() -> Vec<Expected> {
    use crate::direction::Sector::{Center, Left, Right};
    let table: Vec<(&str, Vec<ExpectedEvent>, bool)> = vec![
        ("burst_l60.wav", vec![ev(Left, -60, 5)], false),
        ("burst_l30.wav", vec![ev(Left, -30, 5)], false),
        ("burst_c0.wav", vec![ev(Center, 0, 5)], false),
        ("burst_r30.wav", vec![ev(Right, 30, 5)], false),
        ("burst_r60.wav", vec![ev(Right, 60, 5)], false),
        ("clap_r45.wav", vec![ev(Right, 45, 6)], false),
        ("voice_l20.wav", vec![ev(Left, -20, 6)], false),
        ("noisy_r30.wav", vec![ev(Right, 30, 10)], false),
        ("echo_l40.wav", vec![ev(Left, -40, 10)], false),
        ("diffuse.wav", vec![unknown(Code::Dir002)], false),
        ("tone3k_r30.wav", vec![unknown(Code::Dir005)], false),
        ("two_sources.wav", vec![ev(Left, -45, 10), ev(Right, 45, 10)], false),
        ("quiet.wav", vec![], false),
        ("r30_off.wav", vec![ev(Right, 30, 5)], true),
    ];
    table
        .into_iter()
        .map(|(name, events, cal)| Expected { name: name.to_string(), events, cal })
        .collect()
}

fn opt_int(v: Option<i64>) -> Json {
    match v {
        Some(x) => Json::Int(x),
        None => Json::Null,
    }
}

/// The expected table as the JSON document `expected.json`.
pub fn expected_json() -> Json {
    let mut files = Vec::new();
    for exp in expected() {
        let events: Vec<Json> = exp
            .events
            .iter()
            .map(|e| {
                Json::Obj(vec![
                    ("sector".to_string(), Json::Str(e.sector.as_str().to_string())),
                    ("angle".to_string(), opt_int(e.angle)),
                    ("tol".to_string(), opt_int(e.tol)),
                    ("code".to_string(), match e.code {
                        Some(c) => Json::Str(c.as_str().to_string()),
                        None => Json::Null,
                    }),
                ])
            })
            .collect();
        let body = Json::Obj(vec![("events".to_string(), Json::Arr(events)), ("cal".to_string(), Json::Bool(exp.cal))]);
        files.push((exp.name, body));
    }
    Json::Obj(files)
}

/// Write the WAV files and expected.json. Returns the sorted file names.
pub fn generate(dir: &str, seed: i64) -> std::io::Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    let base = std::path::Path::new(dir);
    let mut names = Vec::new();
    for (name, left, right) in build(seed) {
        let path = base.join(&name);
        write_wav(&path.to_string_lossy(), &left, &right)?;
        names.push(name);
    }
    let text = expected_json().pretty() + "\n";
    std::fs::write(base.join("expected.json"), text)?;
    names.sort();
    Ok(names)
}
