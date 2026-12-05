//! Hann window and a radix-2 FFT.

use std::f64::consts::PI;

/// A complex spectrum as two lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    pub re: Vec<f64>,
    pub im: Vec<f64>,
}

/// Periodic Hann window of length n.
pub fn hann(n: usize) -> Vec<f64> {
    let nf = n as f64;
    (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / nf).cos()).collect()
}

/// Radix-2 FFT of a complex signal. The length must be a power of 2.
pub fn fft(x_re: &[f64], x_im: &[f64]) -> Spectrum {
    let n = x_re.len();
    assert!(n >= 2 && n.is_power_of_two(), "length must be a power of 2");
    assert!(x_im.len() == n, "re and im must have the same length");
    let mut re = x_re.to_vec();
    let mut im = x_im.to_vec();
    // Bit-reversal permutation.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    // Butterflies, one stage per block size.
    let mut size = 2usize;
    while size <= n {
        let half = size / 2;
        let sf = size as f64;
        let wr: Vec<f64> = (0..half).map(|k| (-2.0 * PI * k as f64 / sf).cos()).collect();
        let wi: Vec<f64> = (0..half).map(|k| (-2.0 * PI * k as f64 / sf).sin()).collect();
        for start in (0..n).step_by(size) {
            for k in 0..half {
                let a = start + k;
                let b = a + half;
                let tr = re[b] * wr[k] - im[b] * wi[k];
                let ti = re[b] * wi[k] + im[b] * wr[k];
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        size *= 2;
    }
    Spectrum { re, im }
}

/// FFT of a real signal.
pub fn fft_real(x: &[f64]) -> Spectrum {
    let zeros = vec![0.0; x.len()];
    fft(x, &zeros)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_equals_direct_dft() {
        let n = 16usize;
        let x: Vec<f64> = (0..n).map(|i| ((i * 7 % 5) as f64) - 2.0 + 0.1 * i as f64).collect();
        let s = fft_real(&x);
        for k in 0..n {
            let mut dr = 0.0;
            let mut di = 0.0;
            for (i, v) in x.iter().enumerate() {
                let ang = -2.0 * PI * (k * i) as f64 / n as f64;
                dr += v * ang.cos();
                di += v * ang.sin();
            }
            assert!((s.re[k] - dr).abs() < 1e-9, "re bin {}", k);
            assert!((s.im[k] - di).abs() < 1e-9, "im bin {}", k);
        }
    }

    #[test]
    fn hann_window_shape() {
        let w = hann(8);
        assert_eq!(w[0], 0.0);
        assert!((w[4] - 1.0).abs() < 1e-12);
        assert!((w[2] - 0.5).abs() < 1e-12);
        assert!((w[1] - w[7]).abs() < 1e-12);
    }

    #[test]
    #[should_panic]
    fn fft_rejects_bad_length() {
        fft_real(&[1.0, 2.0, 3.0]);
    }
}
