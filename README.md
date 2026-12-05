> **WARNING:** This is a hobby aid. It is not a medical device, not a hearing aid, and not an alarm. It can
> give the wrong direction or no signal, and it cannot tell front from back. Do not use it to decide when it
> is safe to cross a road or move near vehicles or machines. Keep listed smoke and CO alarms.

# sound-direction-haptics-rs

[![ci](https://github.com/andrew-myers-collab/sound-direction-haptics-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/andrew-myers-collab/sound-direction-haptics-rs/actions/workflows/ci.yml)

Rust port of the Python project `sound-direction-haptics`. Same rules, rule IDs, rounding, output
fields and exit codes; the golden tests compare this port with output of the original.

## Problem
A person with hearing loss on one side, or in both ears, often cannot tell where a sound comes from.
This tool uses two microphones to estimate the direction of a sound from the time difference of arrival
(TDOA) and gives a left or right vibration cue. It is tested on synthetic stereo sound only.
Standard library only: no crates.

## How it works
1. **TDOA.** A sound from the right reaches the right microphone first. The left channel is later by a
   lag of `l` samples.
2. **Events.** Per 32 ms frame (hop 16 ms, Hann window) the level is measured. A floor follows the
   quiet level. A frame 15 dB over the floor is an event frame. Runs of 0.05 s or more form an event.
3. **GCC-PHAT.** For each event frame the cross spectrum `G[k] = X_L[k] conj(X_R[k])` is kept for bins
   in 300 to 4000 Hz that are within 30 dB of the strongest bin. Each bin is scaled to unit length. The
   score `R[l]` is the mean of `Re(G/|G| e^(j 2 pi k l / N))` over those bins for lags up to
   `ceil(d / c x 32000) + 1`. A pure delay gives `R = 1.0` at that lag.
4. **Angle.** The peak lag is refined by a parabola. `angle = asin(c x (l / 32000) / d)` with
   `c = 331.3 + 0.606 T` m/s, spacing `d`, and 0 deg straight ahead, positive to the right.
5. **Sector.** The median angle of the accepted frames gives LEFT (<= -15 deg), CENTER, or RIGHT (>= 15 deg).

## Quick start
```
cargo test
cargo run --quiet -- demo
cargo run --quiet -- generate samples-wav
cargo run --quiet -- locate samples-wav/burst_r30.wav samples-wav/two_sources.wav --cues
cargo run --quiet -- calibrate samples-wav/cal_c0.wav -o cal.json
cargo run --quiet -- locate samples-wav/r30_off.wav --cal cal.json --format json
```
Input is a 32 kHz, 16-bit, stereo WAV (left channel first). Options of `locate`: `--spacing-m` (0.05 to
0.30, default 0.15), `--temp-c` (default 20), `--cal FILE`, `--cues`, `--format text|json`, `-o OUT`.
Exit codes: `locate` 0 no event, 1 any event, 2 usage, WAV or calibration file error.
`calibrate` 0 file written, 1 CAL001 (no file), 2 usage or WAV error.

`cal.json` holds three numbers: `offset_samples`, `conf`, `spacing_m`. If `--spacing-m` is not given,
`locate` uses the spacing from the calibration file.

## Sample output
Real output of `cargo run --quiet -- locate golden/inputs/two_sources.wav golden/inputs/burst_r30.wav --cues`
(the same text as `golden/clean.txt` from the original):
```
two_sources.wav: LEFT -45.0 deg at 0.48 s (conf 1.00)
  cue 0.53 s left motor 3 x 120 ms duty 1.00
two_sources.wav: RIGHT +45.0 deg at 1.98 s (conf 1.00)
  cue 2.03 s right motor 3 x 120 ms duty 1.00
burst_r30.wav: RIGHT +30.0 deg at 0.98 s (conf 1.00)
  cue 1.02 s right motor 3 x 120 ms duty 1.00
```
`t` is the start of the first event frame. The cue time is that start plus 48 ms.

Demo output of the original (`golden/demo.txt`; the demo test requires the same text from the port):
```
calibration: offset 2.0 samples (conf 1.00)
burst_l60.wav    LEFT -60.0  expected LEFT -60 +/-5  OK
burst_l30.wav    LEFT -30.0  expected LEFT -30 +/-5  OK
burst_c0.wav     CENTER +0.0  expected CENTER +0 +/-5  OK
burst_r30.wav    RIGHT +30.0  expected RIGHT +30 +/-5  OK
burst_r60.wav    RIGHT +60.0  expected RIGHT +60 +/-5  OK
clap_r45.wav     RIGHT +45.0  expected RIGHT +45 +/-6  OK
voice_l20.wav    LEFT -20.0  expected LEFT -20 +/-6  OK
noisy_r30.wav    RIGHT +30.1  expected RIGHT +30 +/-10  OK
echo_l40.wav     LEFT -40.0  expected LEFT -40 +/-10  OK
diffuse.wav      UNKNOWN DIR002  expected UNKNOWN DIR002  OK
tone3k_r30.wav   UNKNOWN DIR005  expected UNKNOWN DIR005  OK
two_sources.wav  LEFT -45.0, RIGHT +45.0  expected LEFT -45 +/-10, RIGHT +45 +/-10  OK
quiet.wav        no event  expected no event  OK
r30_off.wav      RIGHT +30.0  expected RIGHT +30 +/-5  OK
14 file(s): 14 OK, 0 mismatch
```
These results come from clean synthetic sound with exact delays, so they are the best case.

## Rules
| ID | Rule |
|---|---|
| EVT001 | Event: frames 15 dB over the floor, run of 0.05 s or more, gaps up to 0.1 s joined |
| DIR002 | Frame rejected: peak `R` under 0.3 (no common source, diffuse noise), or no usable bins |
| DIR003 | Frame rejected: `abs(sin)` over 1.05 (impossible delay: wrong spacing or swapped wires) |
| DIR005 | Frame rejected: another local maximum, 3+ lags away, at 0.8 x the peak or more (aliasing) |
| HAP001 | Cue: LEFT or RIGHT = that motor, 3 x 120 ms on / 120 ms off. CENTER = both, 2 x 250 ms. UNKNOWN = none |
| HAP002 | No new cue within 1 s of the last cue start. Each motor on at most 50 % of any 2 s window |
| CAL001 | Calibration refused: fewer than 3 accepted frames, or offset over 4 samples |

An event with fewer than 3 accepted frames is UNKNOWN. Its code is the most common frame rejection
(ties: DIR002, DIR003, DIR005). If no frame was rejected, the code is `EVT001` (event too short).
Duty = 0.4 + 0.6 x clamp((peak level - floor - 15) / 25, 0, 1).

## Design notes
- One library crate (`src/`) and a thin binary (`src/main.rs`). Modules: `dsp` (Hann, FFT), `gcc`,
  `events`, `direction`, `haptics`, `wav`, `synth`, `json`, `cli`.
- Rule codes, sectors and motors are enums; frame results and events are structs, not maps.
- The JSON writer gives the same text as Python `json.dumps` (indent 1, key order kept, Python float
  text). A small reader parses `cal.json`. No crates.
- `rng.rs` is a Mersenne Twister with the seeding, `random()`, `uniform()` and `gauss()` of the Python
  `random` module, so `generate` makes the same scenes as the original. `util::py_sum` copies the
  compensated sum of Python 3.12+ `sum()`. A test checks the scenes against the WAV files of the original
  (each sample within 1 LSB).
- Rounding: Python `round(x, n)` is done as exact decimal formatting, then the shortest float text.
- Tests: unit tests next to the code, `tests/golden.rs` (output equals the golden files of the original)
  and `tests/cli.rs` (exit codes for missing, empty and bad files, bad values and wrong options).

## Differences from the original
- Firmware left out: `firmware/main.py` (MicroPython, I2S microphones, PWM motors, button) is not
  ported. The privacy rule PRV001 is about that firmware and the Python package (no network imports); it
  is not a rule of this port. This port has no network code and stores no audio, except the synthetic
  files that `generate` and `demo` write.
- The Python tests that read the Python source (AST import checks, firmware checks) are not ported.
- Option parsing is hand-written. It accepts the same options and unique prefixes of long options, but
  the help and error texts are shorter than those of Python `argparse`.
- Error texts for bad WAV or calibration files are similar but not word for word. Exit codes are the same.
- A file write error (for example `-o` to a folder that does not exist) gives exit 2 with a message. The
  original stops with a Python traceback (exit 1).
- `cal.json` reader: strings are read with Rust float rules; the Python literals `NaN` and `Infinity`
  are not accepted (exit 2).
- No HTML or SVG output exists in the original, so none is left out.

## Limits
- Front and back cannot be told apart. Two microphones give one lag, so a sound behind you reads as
  its mirror in front.
- One source at a time. Two sounds at once give one blended answer or no answer.
- Reverberant rooms add echoes and can move the lag. Echo in the sample set is only one weak reflection.
- Motor noise can reach the microphones. Keep the motors away from them.
- No elevation, no distance, no sound type, no alarm detection.
- Sample data has exact delays and white noise. Real microphones add gain and phase differences.
- Results equal the original after rounding. Math library functions (sin, cos, log) can differ in the
  last bit between platforms; this can change a 16-bit sample by 1 LSB at most in rare cases.
- The demo writes 15 WAV files (about 5.8 MB) to `demo-out/` in the current folder.

## Human verification status
Not done. The original lists bench tests that a person must do (speaker at -60 to +60 deg, real
microphone spacing and offset, reverberant rooms, wind, motor wear). None is done. This port changes none
of that: it was tested on synthetic sound only.

## All data is synthetic
All data is synthetic. All sound files come from `generate` (seed 7). No recording of a real person,
place or device is used.

## License
MIT. Copyright (c) 2026 Andrew Myers. See `LICENSE`.

## References
1. Knapp and Carter, IEEE Trans. ASSP 24(4):320-327, 1976, doi 10.1109/TASSP.1976.1162830: GCC-PHAT.
2. HyperPhysics (Georgia State Univ.): speed of sound in dry air, c = 331.3 + 0.606 T.
3. Aalto Univ., Introduction to Speech Processing, TDoA and DoA chapter: angle = asin(c tau / d).
4. ISO 9241-910:2011, framework for tactile and haptic interaction: terms used here.
