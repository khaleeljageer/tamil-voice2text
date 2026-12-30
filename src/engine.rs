//! The recognition engine: one worker thread that owns the models, the microphone and the session. The UI sends it
//! [`Cmd`]s and gets [`Ev`]s back; recognition never blocks the window.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::models;
use crate::resample::Resampler;

const SR: usize = tinyasr::SAMPLE_RATE as usize;

/// tinylid runs once this much speech was heard (s); its answer counts when at least this sure. Later checks hear more
/// and may still correct an earlier verdict (same schedule as the tinyasr web demo).
const LID_AT: [(f32, f32); 5] = [(1.0, 0.85), (2.0, 0.75), (5.0, 0.6), (10.0, 0.6), (20.0, 0.6)];
/// At Stop, with no sure answer yet, the likeliest language replaces the current one from this probability.
const LID_MOVE: f32 = 0.4;
/// Audio kept for re-recognition after a language switch (s); auto-detect gives up beyond it.
const KEEP_MAX: usize = 120 * SR;
/// Audio kept for playing words back (samples, all recordings and files together); the newest is always kept.
const CLIPS_MAX: usize = 60 * 60 * SR;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Recognizer file name without .tzf(.gz).
    pub model: String,
    /// CPU threads for recognition.
    pub threads: usize,
    /// Beam width of the full-context pass (1 = greedy, fastest).
    pub beam: usize,
    /// Paragraph / line-break formatting with tinypar.
    pub paragraphs: bool,
    /// Microphone name (None: system default).
    pub mic: Option<String>,
    /// Words and names to favour (one per line or comma separated).
    pub hotwords: String,
    /// Save CPU on slow machines.
    pub low_cpu: bool,
    /// A models folder the user chose (searched first).
    pub models_dir: Option<PathBuf>,
}

pub fn default_threads() -> usize {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get());
    (n / 2).clamp(1, 8)
}

impl Default for Config {
    fn default() -> Config {
        Config {
            model: models::DEFAULT_MODEL.into(),
            threads: default_threads(),
            beam: tinyasr::DEFAULT_BEAM,
            paragraphs: true,
            mic: None,
            hotwords: String::new(),
            low_cpu: false,
            models_dir: None,
        }
    }
}

impl Config {
    fn phrases(&self) -> Vec<&str> {
        self.hotwords.split(['\n', ',', ';']).map(str::trim).filter(|s| !s.is_empty()).collect()
    }
}

/// The language to recognize in: detected (starting from `last`, the last one detected), or fixed.
#[derive(Clone, Debug)]
pub enum LangSel {
    Auto { last: Option<String> },
    Fixed(String),
}

#[derive(Debug)]
pub enum Cmd {
    Configure(Config),
    /// A recording; its audio is kept under this source number.
    Start(LangSel, u32),
    Stop,
    File(PathBuf, LangSel, u32),
    Cancel,
    /// From the microphone callback: which opening of a microphone it came from, the samples.
    Audio(u64, Vec<f32>),
    /// The microphone stopped working (unplugged, taken by the system).
    MicLost(u64, String),
    /// Play this stretch (s) of a recording or file.
    Play { src: u32, from: f32, to: f32 },
    StopPlay,
    /// From the player with this number: all played.
    PlayDone(u64),
}

#[derive(Debug, Clone)]
pub enum Ev {
    Ready(Sender<Cmd>),
    Status(String),
    Error(String),
    Loaded { model: String, langs: Vec<String>, lid: bool, ms: u128, dir: Option<PathBuf> },
    NoModels { searched: Vec<PathBuf> },
    Started { lang: String, auto: bool, mic: String },
    /// Recording goes on with another microphone.
    MicChanged(String),
    /// The chosen microphone is not connected: recording from this one (the default) instead.
    MicFallback(String),
    /// The microphone (name) reported a problem while recording.
    MicProblem(String),
    /// Another microphone could not be opened; still recording from this one.
    MicSwitchFailed(String),
    /// Playing from a recording or file, or done (None).
    Playing(Option<PlayPos>),
    /// The recordings and files whose audio is kept (their words can be played).
    Playable(Vec<u32>),
    /// Something to know that did not stop the work.
    Warning(String),
    /// tinylid's answer: language, probability, whether it counted.
    Detected { lang: String, p: f32, sure: bool, speech_s: f32 },
    /// The session now recognizes in this language (auto-detect switched).
    Switched(String),
    /// Final words to add to the session's text (tinypar's paragraph breaks are words "\n" / "\n\n"). Times are
    /// seconds from the start of the recording or file; `conf` says how sure the recognizer was.
    Words(Vec<tinyasr::Word>),
    /// The session's whole text, replacing what was added (language switch, paragraph formatting).
    ReplaceWords(Vec<tinyasr::Word>),
    /// Not final yet: shown after the text, greyed.
    Partial(String),
    Level(f32),
    Stopped { audio_s: f32, wall_s: f32 },
    FileStarted { name: String, audio_s: f32, lang: String },
    /// Seconds of the file transcribed so far.
    FileProgress(f32),
    FileDone { audio_s: f32, wall_s: f32, cancelled: bool },
}

/// Where playback is: it started at `from` (s) in source `src`, heard from `start` on, for `secs`.
#[derive(Debug, Clone)]
pub struct PlayPos {
    pub src: u32,
    pub from: f32,
    pub start: Arc<Mutex<Option<Instant>>>,
    pub secs: f32,
}

impl PlayPos {
    /// The time (s) in the source being heard now.
    pub fn now(&self) -> f32 {
        let begun = *self.start.lock().unwrap_or_else(|e| e.into_inner());
        self.from + begun.map_or(0.0, |t| Instant::now().saturating_duration_since(t).as_secs_f32().min(self.secs))
    }
}

/// Words to text, with spaces where they go (none before a `join` word or around tinypar's line breaks).
#[derive(Default)]
pub struct Text {
    pub all: String,
}

impl Text {
    pub fn add(&mut self, ws: &[tinyasr::Word]) -> String {
        let mut out = String::new();
        for w in ws {
            let brk = w.text.starts_with('\n');
            let at_start = self.all.is_empty() && out.is_empty();
            let after_brk = out.ends_with('\n') || (out.is_empty() && self.all.ends_with('\n'));
            if !brk && !w.join && !at_start && !after_brk {
                out.push(' ');
            }
            out.push_str(&w.text);
        }
        self.all.push_str(&out);
        out
    }

    pub fn reset(&mut self) {
        self.all.clear();
    }

    fn partial(&self, open: &[tinyasr::Word], tail: &[tinyasr::Word]) -> String {
        let mut t = Text { all: if self.all.is_empty() { String::new() } else { "x".into() } };
        let mut s = t.add(open);
        s.push_str(&t.add(tail));
        s
    }
}

/// Speech of 16 kHz audio, chunk by chunk (Silero VAD), with 0.2 s kept around it.
struct SpeechTrack {
    st: tinyasr::VadState,
    pend: Vec<f32>,
    hang: usize,
    speech: Vec<f32>,
}

impl SpeechTrack {
    fn new() -> SpeechTrack {
        SpeechTrack { st: tinyasr::VadState::new(), pend: Vec::new(), hang: 0, speech: Vec::new() }
    }

    fn push(&mut self, vad: &tinyasr::Vad, x: &[f32]) {
        const C: usize = 512;
        const HANG: usize = 6; // ~0.2 s
        self.pend.extend_from_slice(x);
        let n = self.pend.len() / C * C;
        let chunks: Vec<f32> = self.pend.drain(..n).collect();
        for c in chunks.chunks_exact(C) {
            if vad.chunk(&mut self.st, c) > 0.5 {
                self.hang = HANG;
            }
            if self.hang > 0 {
                self.hang -= 1;
                self.speech.extend_from_slice(c);
            }
        }
    }
}

struct Loaded {
    /// The models folder (None: the built-in models).
    dir: Option<PathBuf>,
    cfg: Config,
    models: tinyasr::Models,
    lid: Option<tinyasr::lid::Model>,
    vad: tinyasr::Vad,
}

pub struct Engine {
    rx: Receiver<Cmd>,
    me: Sender<Cmd>,
    tx: UnboundedSender<Ev>,
    loaded: Option<Loaded>,
    /// Audio of recent recordings and files (16 kHz, 16-bit) by source, oldest first; held in memory only.
    clips: VecDeque<(u32, Vec<i16>)>,
    player: Option<crate::audio::Player>,
    /// Numbers the players, so a late "all played" of one replaced does not stop the next.
    play_id: u64,
}

impl Engine {
    pub fn spawn(tx: UnboundedSender<Ev>) -> Sender<Cmd> {
        let (me, rx) = std::sync::mpsc::channel();
        let e = Engine { rx, me: me.clone(), tx, loaded: None, clips: VecDeque::new(), player: None, play_id: 0 };
        std::thread::Builder::new().name("asr-engine".into()).spawn(move || e.run()).expect("engine thread");
        me
    }

    fn send(&self, e: Ev) {
        let _ = self.tx.send(e);
    }

    fn run(mut self) {
        while let Ok(cmd) = self.rx.recv() {
            let later = match cmd {
                Cmd::Configure(c) => Some(c),
                Cmd::Start(sel, src) => {
                    self.stop_play();
                    self.record(sel, src)
                }
                Cmd::File(p, sel, src) => {
                    self.stop_play();
                    self.file(&p, sel, src)
                }
                Cmd::Play { src, from, to } => {
                    self.play(src, from, to);
                    None
                }
                Cmd::StopPlay => {
                    self.stop_play();
                    None
                }
                Cmd::PlayDone(id) => {
                    if id == self.play_id {
                        self.stop_play();
                    }
                    None
                }
                Cmd::Stop | Cmd::Cancel | Cmd::Audio(..) | Cmd::MicLost(..) => None,
            };
            if let Some(c) = later {
                self.configure(c);
            }
        }
    }

    fn stop_play(&mut self) {
        if self.player.take().is_some() {
            self.send(Ev::Playing(None));
        }
    }

    /// Keep a recording's or file's audio for playing back; the oldest go when there is too much.
    fn keep_clip(&mut self, src: u32, x: &[f32]) {
        if x.is_empty() {
            return;
        }
        self.clips.retain(|c| c.0 != src);
        self.clips.push_back((src, x.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()));
        while self.clips.len() > 1 && self.clips.iter().map(|c| c.1.len()).sum::<usize>() > CLIPS_MAX {
            self.clips.pop_front();
        }
        self.send(Ev::Playable(self.clips.iter().map(|c| c.0).collect()));
    }

    /// Play `from`..`to` (s) of a kept recording or file.
    fn play(&mut self, src: u32, from: f32, to: f32) {
        self.player = None; // replaced: the UI hears of the new one
        let Some((_, x)) = self.clips.iter().find(|c| c.0 == src) else {
            self.send(Ev::Playing(None));
            return;
        };
        let from = from.max(0.0);
        let i0 = ((from * SR as f32) as usize).min(x.len());
        let i1 = ((to.max(from) * SR as f32) as usize).min(x.len());
        if i0 >= i1 {
            self.send(Ev::Playing(None));
            return;
        }
        let y: Vec<f32> = x[i0..i1].iter().map(|&v| v as f32 / 32768.0).collect();
        let me = self.me.clone();
        self.play_id += 1;
        let id = self.play_id;
        match crate::audio::play(&y, move || {
            let _ = me.send(Cmd::PlayDone(id));
        }) {
            Ok(p) => {
                let pos = PlayPos { src, from: i0 as f32 / SR as f32, start: p.start.clone(), secs: p.secs };
                self.player = Some(p);
                self.send(Ev::Playing(Some(pos)));
            }
            Err(e) => {
                self.send(Ev::Warning(e));
                self.send(Ev::Playing(None));
            }
        }
    }

    fn configure(&mut self, cfg: Config) {
        let need_load = match &self.loaded {
            None => true,
            Some(l) => l.cfg.model != cfg.model || l.cfg.paragraphs != cfg.paragraphs || l.cfg.models_dir != cfg.models_dir,
        };
        if need_load {
            let same_dir = self.loaded.as_ref().filter(|l| l.cfg.models_dir == cfg.models_dir).map(|l| l.dir.clone());
            let Some(dir) = same_dir.or_else(|| models::find(cfg.models_dir.as_deref())) else {
                self.loaded = None;
                self.send(Ev::NoModels { searched: models::search_dirs(cfg.models_dir.as_deref()) });
                return;
            };
            self.send(Ev::Status("loading".into()));
            let t = Instant::now();
            self.loaded = None; // free the old one first
            let models = match models::load_asr(dir.as_deref(), &cfg.model, cfg.paragraphs) {
                Ok(m) => m,
                Err(e) => {
                    self.send(Ev::Error(e));
                    return;
                }
            };
            let vad = match models::load_vad(dir.as_deref()) {
                Ok(v) => v,
                Err(e) => {
                    self.send(Ev::Error(e));
                    return;
                }
            };
            let lid = match models::load_lid(dir.as_deref()) {
                Some(Ok(l)) => Some(l),
                Some(Err(e)) => {
                    self.send(Ev::Error(format!("language detection unavailable: {e}")));
                    None
                }
                None => None,
            };
            let mut l = Loaded { dir: dir.clone(), cfg: cfg.clone(), models, lid, vad };
            l.models.set_threads(cfg.threads);
            if let Some(lid) = l.lid.as_mut() {
                lid.set_threads(cfg.threads);
            }
            let ms = t.elapsed().as_millis();
            self.send(Ev::Loaded {
                model: cfg.model.clone(),
                langs: l.models.langs().iter().map(|s| s.to_string()).collect(),
                lid: l.lid.is_some(),
                ms,
                dir,
            });
            self.loaded = Some(l);
        } else if let Some(l) = self.loaded.as_mut() {
            if l.cfg.threads != cfg.threads {
                l.models.set_threads(cfg.threads);
                if let Some(lid) = l.lid.as_mut() {
                    lid.set_threads(cfg.threads);
                }
            }
            l.cfg = cfg;
        }
    }

    fn start_lang(models: &tinyasr::Models, sel: &LangSel) -> String {
        let langs = models.langs();
        match sel {
            LangSel::Fixed(c) => c.clone(),
            LangSel::Auto { last } => last
                .as_ref()
                .filter(|l| langs.iter().any(|c| c.eq_ignore_ascii_case(l)))
                .cloned()
                .unwrap_or_else(|| langs.first().map(|s| s.to_string()).unwrap_or_default()),
        }
    }

    fn session<'m>(m: &'m tinyasr::Models, lang: &str, cfg: &Config) -> Result<tinyasr::Session<'m>, String> {
        let opt = tinyasr::Options { beam: cfg.beam.max(1), low_cpu: cfg.low_cpu, ..Default::default() };
        let mut s = tinyasr::Session::new(m, lang, opt)?;
        let ph = cfg.phrases();
        if !ph.is_empty() {
            s.set_context_phrases(&ph, tinyasr::DEFAULT_CONTEXT_SCORE);
        }
        Ok(s)
    }

    /// A live recording from the microphone until Stop. Returns settings that arrived meanwhile.
    fn record(&mut self, sel: LangSel, src: u32) -> Option<Config> {
        let Some(l) = self.loaded.as_ref() else {
            self.send(Ev::Error("no model loaded".into()));
            self.send(Ev::Stopped { audio_s: 0.0, wall_s: 0.0 });
            return None;
        };
        let tx = &self.tx;
        let send = |e: Ev| {
            let _ = tx.send(e);
        };
        let mut cfg = l.cfg.clone();
        let m = &l.models;
        let mut lang = Self::start_lang(m, &sel);
        let mut sess = match Self::session(m, &lang, &cfg) {
            Ok(s) => s,
            Err(e) => {
                send(Ev::Error(e));
                send(Ev::Stopped { audio_s: 0.0, wall_s: 0.0 });
                return None;
            }
        };
        let mut epoch = 0u64;
        let me = self.me.clone();
        let open_mic = |id: Option<&str>, epoch: u64| {
            let (a, b) = (me.clone(), me.clone());
            crate::audio::open(
                id,
                move |x| {
                    let _ = a.send(Cmd::Audio(epoch, x));
                },
                move |e| {
                    let _ = b.send(Cmd::MicLost(epoch, e));
                },
            )
        };
        let mut mic = match open_mic(cfg.mic.as_deref(), epoch) {
            Ok(m) => m,
            Err(e) => {
                send(Ev::Error(e));
                send(Ev::Stopped { audio_s: 0.0, wall_s: 0.0 });
                return None;
            }
        };
        let auto = matches!(sel, LangSel::Auto { .. }) && l.lid.is_some() && m.langs().len() > 1;
        if mic.fallback.is_some() {
            send(Ev::MicFallback(mic.name.clone()));
        }
        send(Ev::Started { lang: lang.clone(), auto, mic: format!("{} ({} Hz)", mic.name, mic.rate) });

        let cands: Vec<String> = m.langs().iter().map(|s| s.to_string()).collect();
        let cands: Vec<&str> = cands.iter().map(String::as_str).collect();
        let mut rs = Resampler::new(mic.rate, tinyasr::SAMPLE_RATE);
        let mut text = Text::default();
        let mut kept: Vec<f32> = Vec::new(); // the recording, while auto-detect may still switch
        let mut clip: Vec<f32> = Vec::new(); // the whole recording, for playing back
        let mut track = SpeechTrack::new();
        let mut checks = if auto { LID_AT.to_vec() } else { Vec::new() };
        let mut sure_once = false;
        let mut detecting = auto;
        let (mut total, mut level_n, mut peak) = (0usize, 0usize, 0f32);
        let mut busy = 0f64;
        let mut later_cfg = None;

        let handle = |evs: Vec<tinyasr::Event>, text: &mut Text| {
            for e in evs {
                match e {
                    tinyasr::Event::Commit(ws) => {
                        text.add(&ws);
                        if !ws.is_empty() {
                            send(Ev::Words(ws));
                        }
                    }
                    tinyasr::Event::Replace(ws) => {
                        text.reset();
                        text.add(&ws);
                        send(Ev::ReplaceWords(ws));
                    }
                    tinyasr::Event::Partial { open, tail } => send(Ev::Partial(text.partial(&open, &tail))),
                    tinyasr::Event::Eou { .. } => {}
                }
            }
        };
        // auto-detect: tinylid on this speech; Some(language) when it is sure of another than the current one
        let lid_check = |speech: &[f32], min_p: f32, lang: &str, sure_once: &mut bool| -> Option<String> {
            let lid = l.lid.as_ref()?;
            let (code, p) = lid.detect(speech, &cands)?;
            let sure = p >= min_p;
            *sure_once |= sure;
            send(Ev::Detected { lang: code.clone(), p, sure, speech_s: speech.len() as f32 / SR as f32 });
            (sure && !code.eq_ignore_ascii_case(lang)).then_some(code)
        };
        // a new session in that language hears the recording so far again
        macro_rules! switch_to {
            ($code:expr) => {
                let code = $code;
                if let Ok(s) = Self::session(m, &code, &cfg) {
                    sess = s;
                    #[allow(unused_assignments)]
                    { lang = code.clone(); }
                    text.reset();
                    send(Ev::ReplaceWords(Vec::new()));
                    send(Ev::Switched(code));
                    let evs = sess.push(&kept);
                    handle(evs, &mut text);
                }
            };
        }

        loop {
            let Ok(cmd) = self.rx.recv() else { break };
            match cmd {
                Cmd::Audio(g, x) => {
                    if g != epoch {
                        continue; // still queued from the microphone before
                    }
                    let t = Instant::now();
                    let y = rs.process(&x);
                    if y.is_empty() {
                        continue;
                    }
                    total += y.len();
                    clip.extend_from_slice(&y);
                    peak = y.iter().fold(peak, |a, v| a.max(v.abs()));
                    level_n += y.len();
                    if level_n >= SR / 20 {
                        send(Ev::Level(peak));
                        level_n = 0;
                        peak = 0.0;
                    }
                    let evs = sess.push(&y);
                    handle(evs, &mut text);
                    if detecting {
                        kept.extend_from_slice(&y);
                        track.push(&l.vad, &y);
                        while let Some(&(sec, min_p)) = checks.first() {
                            let need = (sec * SR as f32) as usize;
                            if track.speech.len() < need {
                                break;
                            }
                            checks.remove(0);
                            if let Some(code) = lid_check(&track.speech[..need], min_p, &lang, &mut sure_once) {
                                switch_to!(code);
                            }
                        }
                        if checks.is_empty() || kept.len() > KEEP_MAX {
                            detecting = false;
                            kept = Vec::new();
                        }
                    }
                    busy += t.elapsed().as_secs_f64();
                }
                Cmd::Stop => {
                    let t = Instant::now();
                    if detecting && !sure_once && track.speech.len() >= SR / 2 {
                        let mut ignore = false;
                        if let Some(code) = lid_check(&track.speech, LID_MOVE, &lang, &mut ignore) {
                            switch_to!(code);
                        }
                    }
                    let evs = sess.finish();
                    handle(evs, &mut text);
                    send(Ev::Partial(String::new()));
                    busy += t.elapsed().as_secs_f64();
                    break;
                }
                Cmd::Configure(c) => {
                    // another microphone picked while recording: switch to it, the session goes on
                    if c.mic != cfg.mic {
                        match open_mic(c.mic.as_deref(), epoch + 1) {
                            Ok(new) => {
                                epoch += 1;
                                if new.fallback.is_some() {
                                    send(Ev::MicFallback(new.name.clone()));
                                }
                                rs = Resampler::new(new.rate, tinyasr::SAMPLE_RATE);
                                send(Ev::MicChanged(format!("{} ({} Hz)", new.name, new.rate)));
                                mic = new; // the old one stops here
                                cfg.mic = c.mic.clone();
                            }
                            Err(_) => send(Ev::MicSwitchFailed(mic.name.clone())),
                        }
                    }
                    later_cfg = Some(c);
                }
                Cmd::MicLost(g, e) => {
                    if g == epoch {
                        let _ = e;
                        send(Ev::MicProblem(mic.name.clone()));
                    }
                }
                Cmd::Start(..) | Cmd::File(..) | Cmd::Cancel | Cmd::Play { .. } | Cmd::StopPlay | Cmd::PlayDone(_) => {}
            }
        }
        drop(mic);
        send(Ev::Stopped { audio_s: total as f32 / SR as f32, wall_s: busy as f32 });
        self.keep_clip(src, &clip);
        later_cfg
    }

    /// Transcribe an audio file (full-context pass only). Returns settings that arrived meanwhile.
    fn file(&mut self, path: &Path, sel: LangSel, src: u32) -> Option<Config> {
        let Some(l) = self.loaded.as_ref() else {
            self.send(Ev::Error("no model loaded".into()));
            self.send(Ev::FileDone { audio_s: 0.0, wall_s: 0.0, cancelled: true });
            return None;
        };
        let send = |e: Ev| {
            let _ = self.tx.send(e);
        };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        send(Ev::Status("reading".into()));
        let t = Instant::now();
        let audio = match crate::decode::decode_16k_mono(path) {
            Ok(a) => a,
            Err(e) => {
                send(Ev::Error(e));
                send(Ev::FileDone { audio_s: 0.0, wall_s: 0.0, cancelled: true });
                return None;
            }
        };
        let cfg = l.cfg.clone();
        let m = &l.models;
        let audio_s = audio.len() as f32 / SR as f32;
        let mut lang = Self::start_lang(m, &sel);
        if let (LangSel::Auto { .. }, Some(lid)) = (&sel, l.lid.as_ref()) {
            if m.langs().len() > 1 {
                send(Ev::Status("detecting".into()));
                let mut track = SpeechTrack::new();
                track.push(&l.vad, &audio[..audio.len().min(90 * SR)]);
                let sp = &track.speech[..track.speech.len().min(30 * SR)];
                let langs = m.langs();
                if let Some((code, p)) = lid.detect(if sp.is_empty() { &audio[..audio.len().min(30 * SR)] } else { sp }, &langs) {
                    send(Ev::Detected { lang: code.clone(), p, sure: p >= LID_MOVE, speech_s: sp.len() as f32 / SR as f32 });
                    if p >= LID_MOVE {
                        lang = code;
                    }
                }
            }
        }
        let mut tr = match tinyasr::Transcription::new(m, &lang, cfg.beam.max(1)) {
            Ok(t) => t,
            Err(e) => {
                send(Ev::Error(e));
                send(Ev::FileDone { audio_s, wall_s: 0.0, cancelled: true });
                return None;
            }
        };
        let ph = cfg.phrases();
        if !ph.is_empty() {
            tr.set_context_phrases(&ph, tinyasr::DEFAULT_CONTEXT_SCORE);
        }
        send(Ev::FileStarted { name, audio_s, lang: tr.lang().to_string() });
        let mut later_cfg = None;
        let mut cancelled = false;
        'outer: for (i, c) in audio.chunks(5 * SR).enumerate() {
            tr.push(c);
            if (i + 1) * 5 * SR >= audio.len() {
                tr.finish();
            }
            while let Some(ws) = tr.next() {
                if !ws.is_empty() {
                    send(Ev::Words(ws));
                }
                send(Ev::FileProgress(tr.position().min(audio_s)));
                while let Ok(cmd) = self.rx.try_recv() {
                    match cmd {
                        Cmd::Cancel | Cmd::Stop => {
                            cancelled = true;
                            break 'outer;
                        }
                        Cmd::Configure(c) => later_cfg = Some(c),
                        _ => {}
                    }
                }
            }
        }
        send(Ev::FileDone { audio_s, wall_s: t.elapsed().as_secs_f32(), cancelled });
        self.keep_clip(src, &audio);
        later_cfg
    }
}

#[cfg(test)]
mod tests {
    use super::Text;
    use tinyasr::Word;

    fn w(t: &str, join: bool) -> Word {
        Word { text: t.into(), start: 0.0, end: 0.0, join, conf: 1.0 }
    }

    #[test]
    fn spacing() {
        let mut t = Text::default();
        assert_eq!(t.add(&[w("வணக்கம்.", false), w("நான்", false)]), "வணக்கம். நான்");
        assert_eq!(t.add(&[w("வந்தேன்.", false)]), " வந்தேன்.");
        assert_eq!(t.add(&[w("\n\n", false), w("அடுத்து", false)]), "\n\nஅடுத்து");
        assert_eq!(t.add(&[w("x", true)]), "x");
        assert_eq!(t.all, "வணக்கம். நான் வந்தேன்.\n\nஅடுத்துx");
    }
}
