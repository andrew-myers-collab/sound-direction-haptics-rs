//! Command line: locate, calibrate, generate and demo.
//! Exit codes are those of the original: locate 0 no event, 1 any event,
//! 2 usage, WAV or calibration file error; calibrate 1 = CAL001.

use std::io::Write;
use std::path::Path;

use crate::config::{SPACING_DEFAULT, SPACING_MAX, SPACING_MIN};
use crate::direction::{calibrate, locate_events, LocatedEvent, Sector};
use crate::haptics::{cue_time, make_cue, schedule, Cue, Limiter, Motor};
use crate::json::{self, Json};
use crate::synth::{self, ExpectedEvent};
use crate::util::round_to;
use crate::wav::read_wav;

const MAIN_USAGE: &str = "usage: sounddir [-h] {locate,calibrate,generate,demo} ...";
const LOCATE_USAGE: &str = "usage: sounddir locate [-h] [--spacing-m SPACING_M] [--temp-c TEMP_C] [--cal CAL] [--cues] [--format {text,json}] [-o OUT] wav [wav ...]";
const CAL_USAGE: &str = "usage: sounddir calibrate [-h] -o OUT [--spacing-m SPACING_M] [--temp-c TEMP_C] wav";
const GEN_USAGE: &str = "usage: sounddir generate [-h] [--seed SEED] dir";
const DEMO_USAGE: &str = "usage: sounddir demo [-h]";
const HELP: &str = "commands:
  locate     find the direction of sounds in WAV files
  calibrate  measure the channel offset
  generate   write the synthetic sample files
  demo       generate, calibrate, locate and compare";

/// One option of a command.
struct OptSpec {
    long: &'static str,
    short: Option<char>,
    takes_value: bool,
}

fn opt(long: &'static str, short: Option<char>, takes_value: bool) -> OptSpec {
    OptSpec { long, short, takes_value }
}

/// Parsed command line of one command.
#[derive(Default)]
struct Parsed {
    values: Vec<(String, String)>,
    flags: Vec<String>,
    positionals: Vec<String>,
}

impl Parsed {
    /// Last value given for an option.
    fn value(&self, long: &str) -> Option<String> {
        self.values.iter().rev().find(|kv| kv.0 == long).map(|kv| kv.1.clone())
    }

    fn flag(&self, long: &str) -> bool {
        self.flags.iter().any(|f| f == long)
    }
}

fn say(w: &mut dyn Write, text: &str) {
    let _ = writeln!(w, "{}", text);
}

fn usage_error(err: &mut dyn Write, usage: &str, prog: &str, msg: &str) -> i32 {
    say(err, usage);
    say(err, &format!("{}: error: {}", prog, msg));
    2
}

fn is_negative_number(s: &str) -> bool {
    match s.strip_prefix('-') {
        Some(rest) => {
            !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
                && rest.chars().any(|c| c.is_ascii_digit())
                && rest.chars().filter(|&c| c == '.').count() <= 1
        }
        None => false,
    }
}

/// Find an option by its name or by a unique prefix of its long name.
/// Returns (index in specs, attached value).
fn find_option(arg: &str, specs: &[OptSpec]) -> Result<(usize, Option<String>), String> {
    if let Some(body) = arg.strip_prefix("--") {
        let (name, attached) = match body.find('=') {
            Some(pos) => (&body[..pos], Some(body[pos + 1..].to_string())),
            None => (body, None),
        };
        let full = format!("--{}", name);
        if let Some(i) = specs.iter().position(|s| s.long == full) {
            return Ok((i, attached));
        }
        let hits: Vec<usize> = (0..specs.len()).filter(|&i| specs[i].long.starts_with(&full)).collect();
        match hits.len() {
            1 => Ok((hits[0], attached)),
            0 => Err(format!("unrecognized arguments: {}", arg)),
            _ => {
                let names: Vec<&str> = hits.iter().map(|&i| specs[i].long).collect();
                Err(format!("ambiguous option: {} could match {}", full, names.join(", ")))
            }
        }
    } else {
        let mut chars = arg.chars();
        chars.next(); // the '-'
        let c = match chars.next() {
            Some(c) => c,
            None => return Err(format!("unrecognized arguments: {}", arg)),
        };
        let rest: String = chars.collect();
        match specs.iter().position(|s| s.short == Some(c)) {
            Some(i) => Ok((i, if rest.is_empty() { None } else { Some(rest) })),
            None => Err(format!("unrecognized arguments: {}", arg)),
        }
    }
}

fn spec_name(spec: &OptSpec) -> String {
    match spec.short {
        Some(c) => format!("-{}/{}", c, spec.long),
        None => spec.long.to_string(),
    }
}

/// Split arguments into options, flags and positionals, as argparse does.
fn parse_opts(args: &[String], specs: &[OptSpec]) -> Result<Parsed, String> {
    let mut p = Parsed::default();
    let mut only_positional = false;
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].clone();
        i += 1;
        if only_positional || arg == "-" || !arg.starts_with('-') || is_negative_number(&arg) {
            p.positionals.push(arg);
            continue;
        }
        if arg == "--" {
            only_positional = true;
            continue;
        }
        let (idx, attached) = find_option(&arg, specs)?;
        let spec = &specs[idx];
        if !spec.takes_value {
            if let Some(v) = attached {
                return Err(format!("argument {}: ignored explicit argument '{}'", spec_name(spec), v));
            }
            p.flags.push(spec.long.to_string());
            continue;
        }
        let value = match attached {
            Some(v) => v,
            None => {
                let next_ok = i < args.len()
                    && (!args[i].starts_with('-') || args[i] == "-" || is_negative_number(&args[i]));
                if !next_ok {
                    return Err(format!("argument {}: expected one argument", spec_name(spec)));
                }
                i += 1;
                args[i - 1].clone()
            }
        };
        p.values.push((spec.long.to_string(), value));
    }
    Ok(p)
}

/// Float like Python `float(text)` (leading and trailing spaces allowed).
fn parse_float(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok()
}

fn parse_spacing(text: &str) -> Result<f64, String> {
    let v = match parse_float(text) {
        Some(v) => v,
        None => return Err(format!("argument --spacing-m: not a number: {}", text)),
    };
    if !(SPACING_MIN <= v && v <= SPACING_MAX) {
        return Err(format!("argument --spacing-m: spacing must be {:.2} to {:.2} m", SPACING_MIN, SPACING_MAX));
    }
    Ok(v)
}

fn parse_temp(p: &Parsed) -> Result<f64, String> {
    match p.value("--temp-c") {
        Some(t) => match parse_float(&t) {
            Some(v) => Ok(v),
            None => Err(format!("argument --temp-c: invalid float value: '{}'", t)),
        },
        None => Ok(20.0),
    }
}

/// File name without the folder, as shown in reports.
fn basename(path: &str) -> String {
    match Path::new(path).file_name() {
        Some(name) => name.to_string_lossy().to_string(),
        None => String::new(),
    }
}

fn code_text(ev: &LocatedEvent) -> &'static str {
    match ev.code {
        Some(c) => c.as_str(),
        None => "None",
    }
}

fn kv(key: &str, value: Json) -> (String, Json) {
    (key.to_string(), value)
}

fn event_json(ev: &LocatedEvent) -> Json {
    Json::Obj(vec![
        kv("t_s", Json::Float(round_to(ev.t_s, 3))),
        kv("sector", Json::Str(ev.sector.as_str().to_string())),
        kv("angle_deg", match ev.angle_deg {
            Some(a) => Json::Float(round_to(a, 2)),
            None => Json::Null,
        }),
        kv("conf", Json::Float(round_to(ev.conf, 3))),
        kv("code", match ev.code {
            Some(c) => Json::Str(c.as_str().to_string()),
            None => Json::Null,
        }),
        kv("frames", Json::Int(ev.frames as i64)),
    ])
}

fn cue_json(cue: &Cue) -> Json {
    Json::Obj(vec![
        kv("t_s", Json::Float(round_to(cue.t_s, 3))),
        kv("sector", Json::Str(cue.sector.as_str().to_string())),
        kv("motor", Json::Str(cue.motor.as_str().to_string())),
        kv("count", Json::Int(cue.count as i64)),
        kv("on_ms", Json::Int(cue.on_ms as i64)),
        kv("off_ms", Json::Int(cue.off_ms as i64)),
        kv("duty", Json::Float(round_to(cue.duty, 3))),
    ])
}

fn event_line(name: &str, ev: &LocatedEvent) -> String {
    match (ev.sector, ev.angle_deg) {
        (Sector::Unknown, _) | (_, None) => format!("{}: UNKNOWN at {:.2} s ({})", name, ev.t_s, code_text(ev)),
        (sec, Some(angle)) => {
            format!("{}: {} {:+.1} deg at {:.2} s (conf {:.2})", name, sec.as_str(), angle, ev.t_s, ev.conf)
        }
    }
}

fn cue_line(cue: &Cue) -> String {
    let who = if cue.motor == Motor::Both {
        "both motors".to_string()
    } else {
        format!("{} motor", cue.motor.as_str())
    };
    format!("  cue {:.2} s {} {} x {} ms duty {:.2}", cue.t_s, who, cue.count, cue.on_ms, cue.duty)
}

fn cal_error(path: &str, why: &str) -> String {
    format!("calibration file {}: {}", path, why)
}

/// Read cal.json. Returns (offset_samples, spacing_m).
fn load_cal(path: &str) -> Result<(f64, f64), String> {
    let text = std::fs::read_to_string(path).map_err(|e| cal_error(path, &e.to_string()))?;
    let doc = json::parse(&text).map_err(|e| cal_error(path, &e))?;
    let offset = match doc.get("offset_samples").and_then(|v| v.as_float()) {
        Some(v) => v,
        None => return Err(cal_error(path, "offset_samples missing or not a number")),
    };
    let spacing = match doc.get("spacing_m").and_then(|v| v.as_float()) {
        Some(v) => v,
        None => return Err(cal_error(path, "spacing_m missing or not a number")),
    };
    Ok((offset, spacing))
}

/// Run the command line. Returns the exit code.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let cmd = match args.first() {
        Some(c) => c.as_str(),
        None => return usage_error(err, MAIN_USAGE, "sounddir", "the following arguments are required: cmd"),
    };
    let rest = &args[1..];
    match cmd {
        "-h" | "--help" => {
            say(out, MAIN_USAGE);
            say(out, "");
            say(out, HELP);
            0
        }
        "locate" => cmd_locate(rest, out, err),
        "calibrate" => cmd_calibrate(rest, out, err),
        "generate" => cmd_generate(rest, out, err),
        "demo" => cmd_demo(rest, out, err),
        other => usage_error(
            err,
            MAIN_USAGE,
            "sounddir",
            &format!("argument cmd: invalid choice: '{}' (choose from locate, calibrate, generate, demo)", other),
        ),
    }
}

fn cmd_locate(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let prog = "sounddir locate";
    let specs = [
        opt("--spacing-m", None, true),
        opt("--temp-c", None, true),
        opt("--cal", None, true),
        opt("--cues", None, false),
        opt("--format", None, true),
        opt("--out", Some('o'), true),
        opt("--help", Some('h'), false),
    ];
    let p = match parse_opts(args, &specs) {
        Ok(p) => p,
        Err(e) => return usage_error(err, LOCATE_USAGE, prog, &e),
    };
    if p.flag("--help") {
        say(out, LOCATE_USAGE);
        return 0;
    }
    if p.positionals.is_empty() {
        return usage_error(err, LOCATE_USAGE, prog, "the following arguments are required: wav");
    }
    let spacing_arg = match p.value("--spacing-m") {
        Some(t) => match parse_spacing(&t) {
            Ok(v) => Some(v),
            Err(e) => return usage_error(err, LOCATE_USAGE, prog, &e),
        },
        None => None,
    };
    let temp_c = match parse_temp(&p) {
        Ok(v) => v,
        Err(e) => return usage_error(err, LOCATE_USAGE, prog, &e),
    };
    let format = p.value("--format").unwrap_or_else(|| "text".to_string());
    if format != "text" && format != "json" {
        let msg = format!("argument --format: invalid choice: '{}' (choose from 'text', 'json')", format);
        return usage_error(err, LOCATE_USAGE, prog, &msg);
    }
    let cues_on = p.flag("--cues");

    // Calibration and files: any error here gives exit 2.
    let mut offset = 0.0;
    let mut cal_spacing: Option<f64> = None;
    if let Some(path) = p.value("--cal") {
        match load_cal(&path) {
            Ok((o, s)) => {
                offset = o;
                cal_spacing = Some(s);
            }
            Err(e) => {
                say(err, &format!("error: {}", e));
                return 2;
            }
        }
    }
    // Spacing: the option, else a nonzero spacing from the calibration file, else the default.
    let spacing = match (spacing_arg, cal_spacing) {
        (Some(s), _) => s,
        (None, Some(s)) if s != 0.0 => s,
        _ => SPACING_DEFAULT,
    };
    let mut files: Vec<(String, Vec<LocatedEvent>)> = Vec::new();
    for path in &p.positionals {
        let (left, right) = match read_wav(path) {
            Ok(lr) => lr,
            Err(e) => {
                say(err, &format!("error: {}", e));
                return 2;
            }
        };
        files.push((basename(path), locate_events(&left, &right, spacing, temp_c, offset)));
    }

    let mut lines: Vec<String> = Vec::new();
    let mut jfiles: Vec<Json> = Vec::new();
    let mut found = false;
    for (name, events) in &files {
        let cues: Vec<Cue> = if cues_on {
            let wanted: Vec<Cue> = events
                .iter()
                .filter_map(|e| make_cue(e.t_s, e.sector, e.peak_db, e.floor_db))
                .collect();
            schedule(wanted, &mut Limiter::default()).0
        } else {
            Vec::new()
        };
        let mut entry = vec![
            kv("file", Json::Str(name.clone())),
            kv("events", Json::Arr(events.iter().map(event_json).collect())),
        ];
        if cues_on {
            entry.push(kv("cues", Json::Arr(cues.iter().map(cue_json).collect())));
        }
        jfiles.push(Json::Obj(entry));
        if events.is_empty() {
            lines.push(format!("{}: no event", name));
        }
        for ev in events {
            found = true;
            lines.push(event_line(name, ev));
            for cue in &cues {
                if (cue.t_s - cue_time(ev.t_s)).abs() < 1e-9 {
                    lines.push(cue_line(cue));
                }
            }
        }
    }
    let text = if format == "json" {
        Json::Obj(vec![kv("files", Json::Arr(jfiles))]).pretty()
    } else {
        lines.join("\n")
    };
    match p.value("--out") {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, format!("{}\n", text)) {
                say(err, &format!("error: {}: {}", path, e));
                return 2;
            }
        }
        None => say(out, &text),
    }
    if found {
        1
    } else {
        0
    }
}

fn cmd_calibrate(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let prog = "sounddir calibrate";
    let specs = [
        opt("--out", Some('o'), true),
        opt("--spacing-m", None, true),
        opt("--temp-c", None, true),
        opt("--help", Some('h'), false),
    ];
    let p = match parse_opts(args, &specs) {
        Ok(p) => p,
        Err(e) => return usage_error(err, CAL_USAGE, prog, &e),
    };
    if p.flag("--help") {
        say(out, CAL_USAGE);
        return 0;
    }
    let out_path = p.value("--out");
    if p.positionals.is_empty() || out_path.is_none() {
        let mut missing: Vec<&str> = Vec::new();
        if p.positionals.is_empty() {
            missing.push("wav");
        }
        if out_path.is_none() {
            missing.push("-o/--out");
        }
        let msg = format!("the following arguments are required: {}", missing.join(", "));
        return usage_error(err, CAL_USAGE, prog, &msg);
    }
    if p.positionals.len() > 1 {
        let msg = format!("unrecognized arguments: {}", p.positionals[1..].join(" "));
        return usage_error(err, CAL_USAGE, prog, &msg);
    }
    let spacing = match p.value("--spacing-m") {
        Some(t) => match parse_spacing(&t) {
            Ok(v) => v,
            Err(e) => return usage_error(err, CAL_USAGE, prog, &e),
        },
        None => SPACING_DEFAULT,
    };
    let temp_c = match parse_temp(&p) {
        Ok(v) => v,
        Err(e) => return usage_error(err, CAL_USAGE, prog, &e),
    };
    let out_path = out_path.unwrap_or_default();
    let (left, right) = match read_wav(&p.positionals[0]) {
        Ok(lr) => lr,
        Err(e) => {
            say(err, &format!("error: {}", e));
            return 2;
        }
    };
    let cal = match calibrate(&left, &right, spacing, temp_c) {
        Some(c) => c,
        None => {
            say(err, "CAL001: no clear 0 degree sound found; no file written");
            return 1;
        }
    };
    let offset = round_to(cal.offset_samples, 2);
    let conf = round_to(cal.conf, 2);
    let doc = Json::Obj(vec![
        kv("offset_samples", Json::Float(offset)),
        kv("conf", Json::Float(conf)),
        kv("spacing_m", Json::Float(spacing)),
    ]);
    if let Err(e) = std::fs::write(&out_path, format!("{}\n", doc.compact())) {
        say(err, &format!("error: {}: {}", out_path, e));
        return 2;
    }
    say(out, &format!("offset {:.2} samples (conf {:.2})", offset, conf));
    0
}

fn cmd_generate(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let prog = "sounddir generate";
    let specs = [opt("--seed", None, true), opt("--help", Some('h'), false)];
    let p = match parse_opts(args, &specs) {
        Ok(p) => p,
        Err(e) => return usage_error(err, GEN_USAGE, prog, &e),
    };
    if p.flag("--help") {
        say(out, GEN_USAGE);
        return 0;
    }
    if p.positionals.is_empty() {
        return usage_error(err, GEN_USAGE, prog, "the following arguments are required: dir");
    }
    if p.positionals.len() > 1 {
        let msg = format!("unrecognized arguments: {}", p.positionals[1..].join(" "));
        return usage_error(err, GEN_USAGE, prog, &msg);
    }
    let seed = match p.value("--seed") {
        Some(t) => match t.trim().parse::<i64>() {
            Ok(v) => v,
            Err(_) => return usage_error(err, GEN_USAGE, prog, &format!("argument --seed: invalid int value: '{}'", t)),
        },
        None => 7,
    };
    let dir = &p.positionals[0];
    match synth::generate(dir, seed) {
        Ok(names) => {
            say(out, &format!("wrote {} WAV files and expected.json to {}", names.len(), dir));
            0
        }
        Err(e) => {
            say(err, &format!("error: {}: {}", dir, e));
            2
        }
    }
}

fn fmt_got(ev: &LocatedEvent) -> String {
    if ev.sector == Sector::Unknown {
        return format!("UNKNOWN {}", code_text(ev));
    }
    match ev.angle_deg {
        Some(a) => format!("{} {:+.1}", ev.sector.as_str(), a),
        None => ev.sector.as_str().to_string(),
    }
}

fn fmt_exp(e: &ExpectedEvent) -> String {
    if e.sector == Sector::Unknown {
        let code = match e.code {
            Some(c) => c.as_str(),
            None => "None",
        };
        return format!("UNKNOWN {}", code);
    }
    format!("{} {:+} +/-{}", e.sector.as_str(), e.angle.unwrap_or(0), e.tol.unwrap_or(0))
}

/// True when the located events match the expected events of a sample file.
pub fn matches(exp: &[ExpectedEvent], got: &[LocatedEvent]) -> bool {
    if exp.len() != got.len() {
        return false;
    }
    for (e, g) in exp.iter().zip(got.iter()) {
        if e.sector != g.sector {
            return false;
        }
        if e.sector == Sector::Unknown {
            if e.code != g.code {
                return false;
            }
            continue;
        }
        match (g.angle_deg, e.angle, e.tol) {
            (Some(ga), Some(ea), Some(tol)) => {
                if (ga - ea as f64).abs() > tol as f64 {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn cmd_demo(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let specs = [opt("--help", Some('h'), false)];
    let p = match parse_opts(args, &specs) {
        Ok(p) => p,
        Err(e) => return usage_error(err, DEMO_USAGE, "sounddir demo", &e),
    };
    if p.flag("--help") {
        say(out, DEMO_USAGE);
        return 0;
    }
    if !p.positionals.is_empty() {
        let msg = format!("unrecognized arguments: {}", p.positionals.join(" "));
        return usage_error(err, DEMO_USAGE, "sounddir demo", &msg);
    }
    let dir = "demo-out";
    if let Err(e) = synth::generate(dir, 7) {
        say(err, &format!("error: {}: {}", dir, e));
        return 2;
    }
    let path_of = |name: &str| Path::new(dir).join(name).to_string_lossy().to_string();
    let (left, right) = match read_wav(&path_of("cal_c0.wav")) {
        Ok(lr) => lr,
        Err(e) => {
            say(err, &format!("error: {}", e));
            return 2;
        }
    };
    let cal = match calibrate(&left, &right, synth::SPACING, synth::TEMP_C) {
        Some(c) => c,
        None => {
            say(out, "calibration: CAL001 refused");
            return 1;
        }
    };
    say(out, &format!("calibration: offset {:.1} samples (conf {:.2})", cal.offset_samples, cal.conf));
    let mut ok = 0usize;
    let mut bad = 0usize;
    for exp in synth::expected() {
        let (left, right) = match read_wav(&path_of(exp.name.as_str())) {
            Ok(lr) => lr,
            Err(e) => {
                say(err, &format!("error: {}", e));
                return 2;
            }
        };
        let off = if exp.cal { cal.offset_samples } else { 0.0 };
        let got = locate_events(&left, &right, synth::SPACING, synth::TEMP_C, off);
        let good = matches(&exp.events, &got);
        if good {
            ok += 1;
        } else {
            bad += 1;
        }
        let gtxt = if got.is_empty() {
            "no event".to_string()
        } else {
            got.iter().map(fmt_got).collect::<Vec<String>>().join(", ")
        };
        let etxt = if exp.events.is_empty() {
            "no event".to_string()
        } else {
            exp.events.iter().map(fmt_exp).collect::<Vec<String>>().join(", ")
        };
        let status = if good { "OK" } else { "MISMATCH" };
        say(out, &format!("{:<16} {}  expected {}  {}", exp.name, gtxt, etxt, status));
    }
    say(out, &format!("{} file(s): {} OK, {} mismatch", ok + bad, ok, bad));
    if bad == 0 {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn options_values_flags_prefix_and_errors() {
        let specs = [opt("--spacing-m", None, true), opt("--cues", None, false), opt("--out", Some('o'), true)];
        let p = parse_opts(&strings(&["a.wav", "--spac", "0.1", "--cues", "-ox.json", "b.wav"]), &specs).unwrap();
        assert_eq!(p.positionals, strings(&["a.wav", "b.wav"]));
        assert_eq!(p.value("--spacing-m"), Some("0.1".to_string()));
        assert_eq!(p.value("--out"), Some("x.json".to_string()));
        assert!(p.flag("--cues"));
        let p = parse_opts(&strings(&["--spacing-m=-5"]), &specs).unwrap();
        assert_eq!(p.value("--spacing-m"), Some("-5".to_string()));
        assert!(parse_opts(&strings(&["--bogus"]), &specs).is_err());
        assert!(parse_opts(&strings(&["--spacing-m"]), &specs).is_err());
        assert!(parse_opts(&strings(&["--cues=1"]), &specs).is_err());
    }

    #[test]
    fn spacing_rule() {
        assert_eq!(parse_spacing("0.15"), Ok(0.15));
        assert_eq!(parse_spacing("0.05"), Ok(0.05));
        assert!(parse_spacing("0.5").is_err());
        assert!(parse_spacing("abc").is_err());
        assert!(parse_spacing("nan").is_err());
    }
}
