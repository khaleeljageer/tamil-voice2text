//! Tamil Voice to Text: offline speech-to-text for Tamil, Telugu, Kannada and Malayalam (tinyasr).
#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod audio;
mod cli;
mod decode;
mod doc;
mod engine;
mod fonts;
mod i18n;
mod models;
mod pages;
mod resample;
mod style;
mod view;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use engine::Config;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = cli::run(&args) {
        return code;
    }
    let mut a = iced::application(app::App::boot, app::App::update, app::App::view)
        .title(app::App::title)
        .subscription(app::App::subscription)
        .theme(app::App::theme)
        .default_font(style::UI_FONT)
        .window(iced::window::Settings {
            size: iced::Size::new(1200.0, 800.0),
            min_size: Some(iced::Size::new(900.0, 620.0)),
            // closing asks first when there is unsaved text
            exit_on_close_request: false,
            ..Default::default()
        });
    for f in style::FONT_FILES {
        a = a.font(f);
    }
    match a.run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Saved between runs.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub cfg: Config,
    /// "auto" or a language code.
    pub lang: String,
    /// The last language auto-detect was sure of: where the next recording starts.
    pub last_auto: Option<String>,
    pub font_size: f32,
    pub dark: bool,
    /// "en" or "ta".
    pub ui: String,
    /// The guide was shown once (it opens by itself on the first start).
    pub guide_seen: bool,
    /// The chosen microphone's name, for saying which one is missing.
    pub mic_name: Option<String>,
    /// The font family of the text (None: the bundled Anek).
    pub text_font: Option<String>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            cfg: Config::default(),
            lang: "auto".into(),
            last_auto: Some("ta".into()),
            font_size: 22.0,
            dark: false,
            ui: "en".into(),
            guide_seen: false,
            mic_name: None,
            text_font: None,
        }
    }
}

fn prefs_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("tamil-voice2text").join("settings.json"))
}

impl Prefs {
    pub fn load() -> Prefs {
        prefs_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = prefs_path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(p, serde_json::to_vec_pretty(self).unwrap_or_default());
        }
    }
}

/// A duration as people read it: "0.9s", "45s", "20m 31s", "1h 2m 5s".
pub fn dur(secs: f32) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0s".into();
    }
    if secs < 10.0 {
        return format!("{secs:.1}s");
    }
    if secs < 59.5 {
        return format!("{:.0}s", secs.round());
    }
    let t = secs.round() as u64;
    let (h, m, s) = (t / 3600, t / 60 % 60, t % 60);
    match (h, m, s) {
        (0, m, 0) => format!("{m}m"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, 0, 0) => format!("{h}h"),
        (h, m, 0) => format!("{h}h {m}m"),
        (h, m, s) => format!("{h}h {m}m {s}s"),
    }
}

/// Whole seconds, for a running clock: "14s", "1m 5s".
pub fn clock(secs: f32) -> String {
    let t = secs.max(0.0) as u64;
    match (t / 3600, t / 60 % 60, t % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, m, s) => format!("{h}h {m}m {s}s"),
    }
}

/// Where a paragraph starts: "0:00", "2:14", "1:02:05".
pub fn stamp(secs: f32) -> String {
    let t = secs.max(0.0) as u64;
    let (h, m, s) = (t / 3600, t / 60 % 60, t % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub fn cpu_features() -> String {
    #[allow(unused_mut)]
    let mut f: Vec<&str> = Vec::new();
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx512vnni") {
            f.push("AVX-512 VNNI");
        } else if std::is_x86_feature_detected!("avx512f") {
            f.push("AVX-512");
        }
        if std::is_x86_feature_detected!("avxvnni") {
            f.push("AVX-VNNI");
        }
        if std::is_x86_feature_detected!("avx2") {
            f.push("AVX2");
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if std::arch::is_aarch64_feature_detected!("i8mm") {
            f.push("i8mm");
        }
        if std::arch::is_aarch64_feature_detected!("dotprod") {
            f.push("dotprod");
        }
        f.push("NEON");
    }
    if f.is_empty() { "baseline SIMD".into() } else { f.join(" · ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(dur(0.94), "0.9s");
        assert_eq!(dur(12.7), "13s");
        assert_eq!(dur(45.0), "45s");
        assert_eq!(dur(60.0), "1m");
        assert_eq!(dur(1230.7), "20m 31s");
        assert_eq!(dur(3600.0), "1h");
        assert_eq!(dur(3725.0), "1h 2m 5s");
        assert_eq!(dur(7260.0), "2h 1m");
        assert_eq!(dur(59.6), "1m"); // rounds up into minutes
    }

    #[test]
    fn clocks_and_stamps() {
        assert_eq!(clock(14.9), "14s");
        assert_eq!(clock(65.0), "1m 5s");
        assert_eq!(stamp(0.4), "0:00");
        assert_eq!(stamp(134.2), "2:14");
        assert_eq!(stamp(3725.0), "1:02:05");
    }
}
