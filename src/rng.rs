//! Mersenne Twister (MT19937) with the same seed, `random()`, `uniform()` and `gauss()`
//! results as the Python `random.Random` class. The synthetic scenes need it to give
//! the same sound files as the original.

use std::f64::consts::PI;

const N: usize = 624;
const M: usize = 397;
const MATRIX_A: u32 = 0x9908_b0df;
const UPPER: u32 = 0x8000_0000;
const LOWER: u32 = 0x7fff_ffff;

/// Random source with the Python `random.Random(seed)` sequence.
#[derive(Clone, Debug)]
pub struct PyRandom {
    mt: Vec<u32>,
    index: usize,
    gauss_next: Option<f64>,
}

impl PyRandom {
    /// Seed from an integer, as `random.Random(seed)` does (the sign is ignored).
    pub fn new(seed: i64) -> PyRandom {
        let mut key: Vec<u32> = Vec::new();
        let mut v = seed.unsigned_abs();
        while v > 0 {
            key.push((v & 0xffff_ffff) as u32);
            v >>= 32;
        }
        if key.is_empty() {
            key.push(0);
        }
        let mut mt = vec![0u32; N];
        mt[0] = 19_650_218;
        for i in 1..N {
            let prev = mt[i - 1];
            mt[i] = 1_812_433_253u32.wrapping_mul(prev ^ (prev >> 30)).wrapping_add(i as u32);
        }
        let mut i = 1usize;
        let mut j = 0usize;
        let mut k = if N > key.len() { N } else { key.len() };
        while k > 0 {
            let prev = mt[i - 1];
            mt[i] = (mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_664_525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        k = N - 1;
        while k > 0 {
            let prev = mt[i - 1];
            mt[i] = (mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            k -= 1;
        }
        mt[0] = 0x8000_0000;
        PyRandom { mt, index: N, gauss_next: None }
    }

    fn twist(&mut self) {
        for kk in 0..N {
            let y = (self.mt[kk] & UPPER) | (self.mt[(kk + 1) % N] & LOWER);
            let mag = if y & 1 == 1 { MATRIX_A } else { 0 };
            self.mt[kk] = self.mt[(kk + M) % N] ^ (y >> 1) ^ mag;
        }
        self.index = 0;
    }

    /// Next 32-bit output.
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// Float in [0, 1) with 53 random bits.
    pub fn random(&mut self) -> f64 {
        let a = (self.next_u32() >> 5) as f64;
        let b = (self.next_u32() >> 6) as f64;
        (a * 67_108_864.0 + b) * (1.0 / 9_007_199_254_740_992.0)
    }

    /// Float in [a, b).
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }

    /// Normal value (Box-Muller pair; the second value is kept for the next call).
    pub fn gauss(&mut self, mu: f64, sigma: f64) -> f64 {
        let z = match self.gauss_next.take() {
            Some(z) => z,
            None => {
                let x2pi = self.random() * (2.0 * PI);
                let g2rad = (-2.0 * (1.0 - self.random()).ln()).sqrt();
                self.gauss_next = Some(x2pi.sin() * g2rad);
                x2pi.cos() * g2rad
            }
        };
        mu + z * sigma
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_sequence_as_python_random() {
        // Values from Python: random.Random(7).
        let mut r = PyRandom::new(7);
        assert_eq!(r.next_u32(), 1_390_851_128);
        let mut r = PyRandom::new(7);
        assert_eq!(r.random(), 0.32383276483316237);
        assert_eq!(r.random(), 0.15084917392450192);
        assert_eq!(r.random(), 0.6509344730398537);
        let mut g = PyRandom::new(7);
        let want = [-0.2558802884476004, 0.511431512516514, -0.2260961647831047];
        for w in want {
            assert!((g.gauss(0.0, 1.0) - w).abs() < 1e-14);
        }
    }

    #[test]
    fn negative_seed_equals_positive() {
        let mut a = PyRandom::new(-7);
        let mut b = PyRandom::new(7);
        assert_eq!(a.random(), b.random());
        let mut c = PyRandom::new(8);
        assert_ne!(PyRandom::new(7).random(), c.random());
    }
}
