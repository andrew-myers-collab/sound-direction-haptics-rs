//! GCC-PHAT cross-correlation, peak search and lag-to-angle.

use std::f64::consts::PI;

use crate::config::{AMBIG_RATIO, BAND_HI, BAND_LO, FS, FS_F, MASK_DB};
use crate::dsp::Spectrum;

/// Speed of sound in dry air, m/s.
pub fn speed_of_sound(temp_c: f64) -> f64 {
    331.3 + 0.606 * temp_c
}

/// Largest lag (samples) the search covers.
pub fn lag_window(spacing_m: f64, temp_c: f64) -> i64 {
    (spacing_m / speed_of_sound(temp_c) * FS_F).ceil() as i64 + 1
}

/// GCC-PHAT for lags -lmax..=lmax. Returns (R, used bin count).
/// R[i] belongs to lag i - lmax. A positive lag means the left channel is later.
pub fn gcc_phat(left: &Spectrum, right: &Spectrum, lmax: i64) -> (Vec<f64>, usize) {
    let n = left.re.len();
    // Cross spectrum of each band bin: (k, re, im, magnitude).
    let mut bins: Vec<(usize, f64, f64, f64)> = Vec::new();
    let mut peak = 0.0_f64;
    for k in 0..(n / 2 + 1) {
        let f = (k * FS) as f64 / n as f64;
        if f < BAND_LO || f > BAND_HI {
            continue;
        }
        let gr = left.re[k] * right.re[k] + left.im[k] * right.im[k];
        let gi = left.im[k] * right.re[k] - left.re[k] * right.im[k];
        let mag = (gr * gr + gi * gi).sqrt();
        bins.push((k, gr, gi, mag));
        if mag > peak {
            peak = mag;
        }
    }
    if peak <= 0.0 {
        return (Vec::new(), 0);
    }
    // Keep bins within MASK_DB of the strongest one, scaled to unit length.
    let limit = peak * 10f64.powf(-MASK_DB / 10.0);
    let used: Vec<(usize, f64, f64)> = bins
        .iter()
        .filter(|b| b.3 >= limit && b.3 > 0.0)
        .map(|b| (b.0, b.1 / b.3, b.2 / b.3))
        .collect();
    if used.is_empty() {
        return (Vec::new(), 0);
    }
    let nf = n as f64;
    let cs: Vec<f64> = (0..n).map(|i| (2.0 * PI * i as f64 / nf).cos()).collect();
    let sn: Vec<f64> = (0..n).map(|i| (2.0 * PI * i as f64 / nf).sin()).collect();
    let count = used.len() as f64;
    let n_i = n as i64;
    let out: Vec<f64> = (-lmax..=lmax)
        .map(|lag| {
            let mut acc = 0.0_f64;
            for &(k, ur, ui) in used.iter() {
                let idx = (k as i64 * lag).rem_euclid(n_i) as usize;
                acc += ur * cs[idx] - ui * sn[idx];
            }
            acc / count
        })
        .collect();
    (out, used.len())
}

/// Peak offset (samples) from three R values around the maximum.
pub fn parabolic(rm: f64, r0: f64, rp: f64) -> f64 {
    let den = rm - 2.0 * r0 + rp;
    if den == 0.0 {
        return 0.0;
    }
    0.5 * (rm - rp) / den
}

/// Returns (lag, index, value) of the peak. The lag is refined unless at the window edge.
pub fn peak_lag(r: &[f64], lmax: i64) -> (f64, usize, f64) {
    let mut i0 = 0usize;
    for i in 1..r.len() {
        if r[i] > r[i0] {
            i0 = i;
        }
    }
    let mut lag = (i0 as i64 - lmax) as f64;
    if i0 > 0 && i0 + 1 < r.len() {
        lag += parabolic(r[i0 - 1], r[i0], r[i0 + 1]);
    }
    (lag, i0, r[i0])
}

/// True if another local maximum, 3 or more lags away, is close to the peak.
pub fn ambiguous(r: &[f64], i0: usize) -> bool {
    let top = r[i0] * AMBIG_RATIO;
    let last = r.len() - 1;
    (0..r.len()).any(|i| {
        let far = i.abs_diff(i0) >= 3;
        let rises = i == 0 || r[i] > r[i - 1];
        let falls = i == last || r[i] >= r[i + 1];
        far && r[i] >= top && rises && falls
    })
}

/// Returns (angle in degrees, unclamped sin value). 0 deg is ahead, positive is right.
pub fn lag_to_angle(lag: f64, c: f64, spacing_m: f64) -> (f64, f64) {
    let s = c * (lag / FS_F) / spacing_m;
    let s_cl = s.clamp(-1.0, 1.0);
    (s_cl.asin() * (180.0 / PI), s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FRAME_N;

    /// Spectra whose cross phase for bin k equals a delay of delay_of(k).
    fn unit_spectra(delay_of: &dyn Fn(usize) -> f64, mag_of: &dyn Fn(usize) -> f64) -> (Spectrum, Spectrum) {
        let n = FRAME_N;
        let mut l = Spectrum { re: vec![0.0; n], im: vec![0.0; n] };
        let mut r = Spectrum { re: vec![0.0; n], im: vec![0.0; n] };
        for k in 0..(n / 2 + 1) {
            let m = mag_of(k);
            let ph = -2.0 * PI * k as f64 * delay_of(k) / n as f64;
            l.re[k] = m * ph.cos();
            l.im[k] = m * ph.sin();
            r.re[k] = 1.0;
        }
        (l, r)
    }

    #[test]
    fn integer_delay_gives_unit_peak() {
        let (l, r) = unit_spectra(&|_k: usize| 4.0, &|_k: usize| 1.0);
        let (out, k) = gcc_phat(&l, &r, 15);
        assert_eq!(k, 119);
        let (lag, i0, v) = peak_lag(&out, 15);
        assert_eq!(i0, 19);
        assert!((v - 1.0).abs() < 1e-9);
        assert!((lag - 4.0).abs() < 1e-6);
    }

    #[test]
    fn band_mask() {
        // Bins outside 300..4000 Hz carry another delay. Only the band counts.
        let (l, r) = unit_spectra(&|k: usize| if (10..=128).contains(&k) { 3.0 } else { -7.0 }, &|_k: usize| 1.0);
        let (out, k) = gcc_phat(&l, &r, 15);
        assert_eq!(k, 119); // bins 10..128 (312.5 Hz to 4000 Hz)
        assert!((out[3 + 15] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn magnitude_mask() {
        let weak = |k: usize| (40..60).contains(&k);
        let (l, r) = unit_spectra(&|k: usize| if weak(k) { -6.0 } else { 3.0 }, &|k: usize| if weak(k) { 1e-4 } else { 1.0 });
        let (out, k) = gcc_phat(&l, &r, 15);
        assert_eq!(k, 119 - 20);
        assert!((out[3 + 15] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn zero_spectra_use_no_bins() {
        let z = Spectrum { re: vec![0.0; FRAME_N], im: vec![0.0; FRAME_N] };
        assert_eq!(gcc_phat(&z, &z, 15), (Vec::new(), 0));
    }

    #[test]
    fn parabolic_formula() {
        assert_eq!(parabolic(0.5, 1.0, 0.5), 0.0);
        assert!((parabolic(0.6, 1.0, 0.4) - 0.5 * 0.2 / (0.6 - 2.0 + 0.4)).abs() < 1e-15);
        assert_eq!(parabolic(1.0, 1.0, 1.0), 0.0); // flat: no refinement
    }

    #[test]
    fn edge_peak_not_refined() {
        let r = vec![0.9, 0.5, 0.2, 0.1, 0.0];
        assert_eq!(peak_lag(&r, 2), (-2.0, 0, 0.9));
        let r = vec![0.0, 0.1, 0.2, 0.5, 0.9];
        assert_eq!(peak_lag(&r, 2), (2.0, 4, 0.9));
    }

    #[test]
    fn lag_window_and_speed() {
        assert_eq!(lag_window(0.15, 20.0), 15);
        assert_eq!(lag_window(0.05, 20.0), 6);
        assert!((speed_of_sound(20.0) - 343.42).abs() < 1e-9);
        assert!((speed_of_sound(0.0) - 331.3).abs() < 1e-12);
    }

    #[test]
    fn asin_clamp() {
        let c = speed_of_sound(20.0);
        let (angle, s) = lag_to_angle(40.0, c, 0.15);
        assert_eq!(angle, 90.0);
        assert!(s > 1.0);
        assert_eq!(lag_to_angle(-40.0, c, 0.15).0, -90.0);
        assert!(lag_to_angle(0.0, c, 0.15).0.abs() < 1e-12);
    }

    #[test]
    fn ambiguity_needs_far_local_maximum() {
        let r = vec![0.1, 0.9, 0.2, 0.1, 0.85, 0.1, 0.0];
        assert!(ambiguous(&r, 1));
        let r = vec![0.1, 0.9, 0.85, 0.1, 0.2, 0.1, 0.0];
        assert!(!ambiguous(&r, 1)); // close lag only
        let r = vec![0.1, 0.9, 0.2, 0.1, 0.5, 0.1, 0.0];
        assert!(!ambiguous(&r, 1)); // under 0.8 x the peak
    }
}
