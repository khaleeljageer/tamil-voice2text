//! The command line: `--transcribe`, `--dictate`, `--list-mics`, `--test-mic`, `--test-speaker` (no window).

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::engine::{self, Cmd, Ev, LangSel, Text};
use crate::{Prefs, audio, dur};

const USAGE: &str = "usage: tamil-voice2text [audio file]             the app (and transcribe that file)
       tamil-voice2text --transcribe <file> [ta|te|kn|ml|auto] [--words]
       tamil-voice2text --dictate <seconds> [ta|te|kn|ml|auto] [--words]
       tamil-voice2text --list-mics
       tamil-voice2text --test-mic [microphone id]
       tamil-voice2text --test-speaker               a short tone on the speakers (what Play uses)
  --words: one word per line with its time (s) and how sure the recognizer was (0..1)";

/// Some(exit code) when the arguments ask for a command-line mode.
pub fn run(args: &[String]) -> Option<ExitCode> {
    match args.get(1).map(String::as_str)? {
        "--list-mics" => Some(list_mics()),
        "--test-mic" => Some(test_mic(args.get(2).map(String::as_str))),
        "--test-speaker" => Some(test_speaker()),
        "--transcribe" | "--dictate" => Some(recognize(args)),
        "--help" | "-h" => {
            println!("{USAGE}");
            Some(ExitCode::SUCCESS)
        }
        _ => None,
    }
}

fn list_mics() -> ExitCode {
    let (default, mics) = audio::input_devices();
    for m in &mics {
        let d = if default.as_ref() == Some(&m.id) { "* " } else { "  " };
        println!("{d}{}    [{}]", m.name, m.id);
    }
    if mics.is_empty() {
        println!("no microphones found");
    }
    ExitCode::SUCCESS
}

/// Play a quiet 0.6 s tone the way Play does, and say whether it was all played.
fn test_speaker() -> ExitCode {
    let tone: Vec<f32> = (0..9600).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16000.0).sin() * 0.2).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    let t = std::time::Instant::now();
    match audio::play(&tone, move || {
        let _ = tx.send(());
    }) {
        Ok(p) => {
            println!("playing {:.1}s as {}", p.secs, p.format);
            let done = rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok();
            println!("{} after {:.2}s", if done { "played" } else { "did not finish" }, t.elapsed().as_secs_f32());
            if done { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(e) => {
            eprintln!("cannot play: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Open a microphone for 1 s and report its level only (nothing is recognized or kept).
fn test_mic(id: Option<&str>) -> ExitCode {
    let peak = std::sync::Arc::new(std::sync::Mutex::new((0f32, 0usize)));
    let p2 = peak.clone();
    match audio::open(
        id,
        move |x| {
            let mut p = p2.lock().unwrap();
            p.0 = x.iter().fold(p.0, |a, v| a.max(v.abs()));
            p.1 += x.len();
        },
        |e| eprintln!("stream error: {e}"),
    ) {
        Ok(mic) => {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let (pk, n) = *peak.lock().unwrap();
            if mic.fallback.is_some() {
                println!("The selected microphone is not connected; using the system default.");
            }
            println!("{} — {} Hz, {n} samples in 1 s, peak {:.1} dBFS", mic.name, mic.rate, 20.0 * pk.max(1e-6).log10());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn recognize(args: &[String]) -> ExitCode {
    let words = args.iter().any(|a| a == "--words");
    let rest: Vec<&String> = args.iter().skip(2).filter(|a| *a != "--words").collect();
    let Some(path) = rest.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let lang = rest.get(1).map(|s| s.to_string()).unwrap_or_else(|| "auto".into());
    let sel = if lang == "auto" { LangSel::Auto { last: None } } else { LangSel::Fixed(lang) };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let cmd = engine::Engine::spawn(tx);
    let _ = cmd.send(Cmd::Configure(Prefs::load().cfg));
    if args[1] == "--dictate" {
        let secs: f64 = path.parse().unwrap_or(10.0);
        let _ = cmd.send(Cmd::Start(sel, 1));
        let c2 = cmd.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(secs));
            let _ = c2.send(Cmd::Stop);
        });
    } else {
        let _ = cmd.send(Cmd::File(PathBuf::from(path.as_str()), sel, 1));
    }
    let mut text = Text::default();
    let mut ok = true;
    let out = |ws: &[tinyasr::Word], text: &mut Text| {
        if words {
            for w in ws.iter().filter(|w| !w.text.starts_with('\n')) {
                println!("{:8.2}\t{:.3}\t{}", w.start, w.conf, w.text);
            }
        } else {
            print!("{}", text.add(ws));
            let _ = std::io::stdout().flush();
        }
    };
    while let Some(e) = rx.blocking_recv() {
        match e {
            Ev::Words(ws) => out(&ws, &mut text),
            Ev::ReplaceWords(ws) => {
                println!();
                println!("[replace]");
                text.reset();
                out(&ws, &mut text);
            }
            Ev::Error(e) => {
                eprintln!("error: {e}");
                ok = false;
            }
            Ev::NoModels { searched } => {
                eprintln!("no models found in: {searched:?}");
                return ExitCode::FAILURE;
            }
            Ev::Loaded { model, langs, ms, .. } => eprintln!("[model {model} {langs:?} loaded in {ms} ms]"),
            Ev::Detected { lang, p, speech_s, .. } => eprintln!("[detected {lang} p={p:.2} on {speech_s:.1} s of speech]"),
            Ev::FileStarted { audio_s, lang, .. } => eprintln!("[{} of audio, language {lang}]", dur(audio_s)),
            Ev::Started { lang, auto, mic } => eprintln!("[listening on {mic}, {lang}, auto={auto}]"),
            Ev::Switched(l) => eprintln!("[switched to {l}]"),
            Ev::MicChanged(m) => eprintln!("[mic changed: {m}]"),
            Ev::MicFallback(m) => eprintln!("[the selected microphone is not connected; using {m}]"),
            Ev::MicProblem(m) => eprintln!("[microphone {m} reported a problem]"),
            Ev::Warning(w) => eprintln!("[warning: {w}]"),
            Ev::Partial(p) if !p.is_empty() && !words => eprintln!("  …{p}"),
            Ev::Stopped { audio_s, wall_s } => {
                println!();
                eprintln!("[stopped: {} of audio, {:.0}x real time]", dur(audio_s), audio_s / wall_s.max(1e-3));
                break;
            }
            Ev::FileDone { audio_s, wall_s, .. } => {
                println!();
                eprintln!("[done in {}: {:.0}x real time]", dur(wall_s), audio_s / wall_s.max(1e-3));
                break;
            }
            _ => {}
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
