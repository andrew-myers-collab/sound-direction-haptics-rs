# Golden files

All files here come from the original Python project `sound-direction-haptics`, run on this
computer with Python 3.14 on its own synthetic data (seed 7). No value was typed by hand.

Inputs (`inputs/`): seven WAV files from `python -m sounddir generate` (seed 7).

| Case | Command of the original | Exit | Output file |
|---|---|---|---|
| Clean | `locate two_sources.wav burst_r30.wav --cues --format json` | 1 | `clean.json` |
| Clean, text | `locate two_sources.wav burst_r30.wav --cues` | 1 | `clean.txt` |
| Planted defects (DIR002, DIR005) | `locate diffuse.wav tone3k_r30.wav --format json` | 1 | `defects.json` |
| Planted defect (DIR003) | `locate burst_r30.wav --spacing-m 0.05 --format json` | 1 | `dir003.json` |
| Edge: no event | `locate quiet.wav --format json` | 0 | `quiet.json` |
| Calibration | `calibrate cal_c0.wav -o calibrate.json` | 0 | `calibrate.json`, `calibrate.txt` (stdout) |
| Calibration offset | `locate r30_off.wav --cal calibrate.json --cues --format json` | 1 | `offset.json` |
| Demo | `demo` | 0 | `demo.txt` |
| Expected table | `generate` | 0 | `expected.json` |

`calibrate diffuse.wav -o x.json` gave exit 1 (CAL001) and wrote no file; a test checks this too.
The tests in `tests/golden.rs` compare the port output with each file (line ends normalized to LF).
