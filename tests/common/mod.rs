//! Helpers shared by the integration tests.
#![allow(dead_code)]

use std::path::PathBuf;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Path of a file in golden/.
pub fn golden(name: &str) -> String {
    root().join("golden").join(name).to_string_lossy().to_string()
}

/// Path of a WAV input in golden/inputs/.
pub fn input(name: &str) -> String {
    root().join("golden").join("inputs").join(name).to_string_lossy().to_string()
}

/// Read a text file with LF line ends.
pub fn read_text(path: &str) -> String {
    std::fs::read_to_string(path).expect("read text file").replace("\r\n", "\n")
}

/// Run the command line in this process. Returns (exit code, stdout, stderr).
pub fn run(args: &[&str]) -> (i32, String, String) {
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = sounddir::cli::run(&argv, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).replace("\r\n", "\n"),
        String::from_utf8_lossy(&err).replace("\r\n", "\n"),
    )
}

/// A new empty folder in the system temp folder.
pub fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sounddir-rs-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("create temp dir");
    d
}
