//! Shared constants. The values are the same as in the original.

/// Sample rate, Hz.
pub const FS: usize = 32000;
/// Sample rate as a float, Hz.
pub const FS_F: f64 = 32000.0;
/// Frame length, samples (32 ms).
pub const FRAME_N: usize = 1024;
/// Hop, samples (16 ms).
pub const HOP: usize = 512;
/// GCC band, Hz.
pub const BAND_LO: f64 = 300.0;
pub const BAND_HI: f64 = 4000.0;
/// Drop bins this far below the strongest band bin, dB.
pub const MASK_DB: f64 = 30.0;
/// Lowest accepted R at the peak.
pub const CONF_MIN: f64 = 0.3;
/// A second peak this close to the first means alias.
pub const AMBIG_RATIO: f64 = 0.8;
/// LEFT / RIGHT edge, degrees.
pub const SECTOR_DEG: f64 = 15.0;
/// Level above the noise floor that starts an event, dB.
pub const EVENT_DB: f64 = 15.0;
/// Accepted frames needed for an answer.
pub const MIN_FRAMES: usize = 3;
/// Lowest time between cue starts, s.
pub const HOLDOFF_S: f64 = 1.0;
/// Largest accepted |sin(angle)| before DIR003.
pub const CLAMP_TOL: f64 = 1.05;
/// Floor rise factor per non-event frame.
pub const FLOOR_RISE: f64 = 0.01;
/// Shortest event, s.
pub const MIN_EVENT_S: f64 = 0.05;
/// Gaps up to this length stay inside one event, s.
pub const GAP_S: f64 = 0.1;
/// Allowed microphone spacing, m.
pub const SPACING_MIN: f64 = 0.05;
pub const SPACING_MAX: f64 = 0.30;
pub const SPACING_DEFAULT: f64 = 0.15;
