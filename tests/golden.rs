//! Golden tests: the port output must equal the output of the original
//! (files in golden/, made by the Python original on its synthetic data).

mod common;

use common::{golden, input, read_text, run, temp_dir};

#[test]
fn golden_clean_json_with_cues() {
    let (code, out, _) = run(&["locate", &input("two_sources.wav"), &input("burst_r30.wav"), "--cues", "--format", "json"]);
    assert_eq!(code, 1);
    assert_eq!(out, read_text(&golden("clean.json")));
}

#[test]
fn golden_clean_text_with_cues() {
    let (code, out, _) = run(&["locate", &input("two_sources.wav"), &input("burst_r30.wav"), "--cues"]);
    assert_eq!(code, 1);
    assert_eq!(out, read_text(&golden("clean.txt")));
}

#[test]
fn golden_clean_json_to_out_file() {
    let dir = temp_dir("outfile");
    let path = dir.join("clean.json").to_string_lossy().to_string();
    let (code, out, _) = run(&["locate", &input("two_sources.wav"), &input("burst_r30.wav"), "--cues", "--format", "json", "-o", &path]);
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert_eq!(read_text(&path), read_text(&golden("clean.json")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn golden_defects_dir002_and_dir005() {
    let (code, out, _) = run(&["locate", &input("diffuse.wav"), &input("tone3k_r30.wav"), "--format", "json"]);
    assert_eq!(code, 1);
    assert_eq!(out, read_text(&golden("defects.json")));
}

#[test]
fn golden_dir003_with_small_spacing() {
    let (code, out, _) = run(&["locate", &input("burst_r30.wav"), "--spacing-m", "0.05", "--format", "json"]);
    assert_eq!(code, 1);
    assert_eq!(out, read_text(&golden("dir003.json")));
}

#[test]
fn golden_edge_quiet_no_event() {
    let (code, out, _) = run(&["locate", &input("quiet.wav"), "--format", "json"]);
    assert_eq!(code, 0);
    assert_eq!(out, read_text(&golden("quiet.json")));
}

#[test]
fn golden_calibrate() {
    let dir = temp_dir("cal");
    let path = dir.join("cal.json").to_string_lossy().to_string();
    let (code, out, _) = run(&["calibrate", &input("cal_c0.wav"), "-o", &path]);
    assert_eq!(code, 0);
    assert_eq!(out, read_text(&golden("calibrate.txt")));
    assert_eq!(read_text(&path), read_text(&golden("calibrate.json")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn golden_locate_with_calibration_offset() {
    let (code, out, _) = run(&["locate", &input("r30_off.wav"), "--cal", &golden("calibrate.json"), "--cues", "--format", "json"]);
    assert_eq!(code, 1);
    assert_eq!(out, read_text(&golden("offset.json")));
    // Without the offset the angle is wrong (over 36 deg).
    let (_, plain, _) = run(&["locate", &input("r30_off.wav"), "--format", "json"]);
    let doc = sounddir::json::parse(&plain).unwrap();
    let files = match doc.get("files") {
        Some(sounddir::json::Json::Arr(f)) => f.clone(),
        _ => panic!("no files"),
    };
    let ev = match files[0].get("events") {
        Some(sounddir::json::Json::Arr(e)) => e[0].clone(),
        _ => panic!("no events"),
    };
    assert!(ev.get("angle_deg").and_then(|v| v.as_float()).unwrap() > 36.0);
}

#[test]
fn golden_spacing_from_calibration_file() {
    // A cal file with spacing 0.05 and offset 0 equals --spacing-m 0.05.
    let dir = temp_dir("calspacing");
    let path = dir.join("cal.json").to_string_lossy().to_string();
    std::fs::write(&path, "{\"offset_samples\": 0.0, \"conf\": 1.0, \"spacing_m\": 0.05}\n").unwrap();
    let (code, out, _) = run(&["locate", &input("burst_r30.wav"), "--cal", &path, "--format", "json"]);
    assert_eq!(code, 1);
    assert_eq!(out, read_text(&golden("dir003.json")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn golden_expected_json() {
    let text = sounddir::synth::expected_json().pretty() + "\n";
    assert_eq!(text, read_text(&golden("expected.json")));
    assert_eq!(sounddir::synth::expected().len(), 14);
}

#[test]
fn golden_synthetic_scenes_match_original_wavs() {
    // The scenes of seed 7 must equal the WAV files of the original within 1 LSB.
    let built = sounddir::synth::build(7);
    let names = ["two_sources.wav", "burst_r30.wav", "diffuse.wav", "tone3k_r30.wav", "quiet.wav", "cal_c0.wav", "r30_off.wav"];
    for name in names {
        let (gl, gr) = sounddir::wav::read_wav(&input(name)).unwrap();
        let found = built.iter().find(|f| f.0 == name).expect("scene exists");
        assert_eq!(found.1.len(), gl.len(), "{}", name);
        let mut worst = 0i32;
        for i in 0..gl.len() {
            let want_l = (gl[i] * 32768.0).round() as i32;
            let want_r = (gr[i] * 32768.0).round() as i32;
            let got_l = sounddir::wav::quantize(found.1[i]) as i32;
            let got_r = sounddir::wav::quantize(found.2[i]) as i32;
            worst = worst.max((want_l - got_l).abs()).max((want_r - got_r).abs());
        }
        assert!(worst <= 1, "{}: largest sample difference {}", name, worst);
    }
    let mut names_all: Vec<String> = built.iter().map(|f| f.0.clone()).collect();
    names_all.sort();
    assert_eq!(names_all.len(), 15);
}

#[test]
fn golden_demo_binary() {
    // The demo writes demo-out/ in its folder, so run it in a temp folder.
    let dir = temp_dir("demo");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sound-direction-haptics-rs"))
        .arg("demo")
        .current_dir(&dir)
        .output()
        .expect("run demo");
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    assert_eq!(text, read_text(&golden("demo.txt")));
    assert!(text.ends_with("14 file(s): 14 OK, 0 mismatch\n"));
    let _ = std::fs::remove_dir_all(&dir);
}
