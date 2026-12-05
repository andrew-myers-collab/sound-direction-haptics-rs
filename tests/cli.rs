//! Input and usage tests: each gives the documented exit code.

mod common;

use common::{golden, input, run, temp_dir};

#[test]
fn missing_file_gives_2() {
    let (code, _, err) = run(&["locate", &input("missing.wav")]);
    assert_eq!(code, 2);
    assert!(err.starts_with("error: "));
}

#[test]
fn empty_file_gives_2() {
    let dir = temp_dir("empty");
    let path = dir.join("empty.wav").to_string_lossy().to_string();
    std::fs::write(&path, b"").unwrap();
    assert_eq!(run(&["locate", &path]).0, 2);
    assert_eq!(run(&["calibrate", &path, "-o", "x.json"]).0, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn not_a_wav_gives_2() {
    assert_eq!(run(&["locate", &golden("expected.json")]).0, 2);
}

#[test]
fn bad_spacing_value_gives_2() {
    let wav = input("burst_r30.wav");
    assert_eq!(run(&["locate", &wav, "--spacing-m", "0.5"]).0, 2);
    assert_eq!(run(&["locate", &wav, "--spacing-m", "0.01"]).0, 2);
    let (code, _, err) = run(&["locate", &wav, "--spacing-m", "wide"]);
    assert_eq!(code, 2);
    assert!(err.contains("not a number"));
    assert_eq!(run(&["locate", &wav, "--temp-c", "warm"]).0, 2);
}

#[test]
fn wrong_option_gives_2() {
    let wav = input("quiet.wav");
    assert_eq!(run(&["locate", &wav, "--bogus"]).0, 2);
    assert_eq!(run(&["locate", &wav, "--format", "xml"]).0, 2);
    assert_eq!(run(&["locate", &wav, "--spacing-m"]).0, 2);
    assert_eq!(run(&["locate"]).0, 2);
    assert_eq!(run(&["demo", "extra"]).0, 2);
}

#[test]
fn command_errors_and_help() {
    assert_eq!(run(&[]).0, 2);
    assert_eq!(run(&["listen"]).0, 2);
    let (code, out, _) = run(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("locate"));
    assert_eq!(run(&["locate", "-h"]).0, 0);
}

#[test]
fn bad_calibration_file_gives_2() {
    let wav = input("burst_r30.wav");
    assert_eq!(run(&["locate", &wav, "--cal", &golden("nope.json")]).0, 2);
    let dir = temp_dir("badcal");
    let path = dir.join("cal.json").to_string_lossy().to_string();
    std::fs::write(&path, "{\"conf\": 1.0}").unwrap();
    assert_eq!(run(&["locate", &wav, "--cal", &path]).0, 2);
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(run(&["locate", &wav, "--cal", &path]).0, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cal001_refuses_diffuse_and_writes_no_file() {
    let dir = temp_dir("cal001");
    let path = dir.join("cal.json");
    let path_s = path.to_string_lossy().to_string();
    let (code, _, err) = run(&["calibrate", &input("diffuse.wav"), "-o", &path_s]);
    assert_eq!(code, 1);
    assert!(err.starts_with("CAL001"));
    assert!(!path.exists());
    // Quiet: no event at all. Burst at +30 deg: offset over 4 samples.
    assert_eq!(run(&["calibrate", &input("quiet.wav"), "-o", &path_s]).0, 1);
    assert_eq!(run(&["calibrate", &input("burst_r30.wav"), "-o", &path_s]).0, 1);
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn calibrate_usage_errors_give_2() {
    assert_eq!(run(&["calibrate", &input("cal_c0.wav")]).0, 2); // no -o
    assert_eq!(run(&["calibrate", "-o", "x.json"]).0, 2); // no wav
    assert_eq!(run(&["calibrate", &input("missing.wav"), "-o", "x.json"]).0, 2);
}

#[test]
fn locate_exit_codes_0_and_1() {
    assert_eq!(run(&["locate", &input("quiet.wav")]).0, 0);
    let (code, out, _) = run(&["locate", &input("quiet.wav"), &input("diffuse.wav")]);
    assert_eq!(code, 1);
    assert_eq!(out, "quiet.wav: no event\ndiffuse.wav: UNKNOWN at 0.98 s (DIR002)\n");
}

#[test]
fn generate_writes_15_wavs_and_expected_json() {
    let dir = temp_dir("gen");
    let target = dir.join("g").to_string_lossy().to_string();
    let (code, out, _) = run(&["generate", &target, "--seed", "3"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("wrote 15 WAV files and expected.json to "));
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 16);
    assert_eq!(run(&["generate", &target, "--seed", "x"]).0, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seed_changes_the_scenes() {
    let a = sounddir::synth::build(7);
    let b = sounddir::synth::build(8);
    assert_eq!(a[3].0, "burst_r30.wav");
    assert_ne!(a[3].1, b[3].1);
}
