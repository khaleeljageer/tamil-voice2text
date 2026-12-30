//! The app's state and what each message does. The screens are in `view.rs` and `pages.rs`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use iced::futures::SinkExt;
use iced::widget::text_editor;
use iced::{Subscription, Task, Theme, keyboard, window};

use crate::doc::{self, At, Doc};
use crate::engine::{self, Cmd, Ev, LangSel};
use crate::i18n::{self, Ui};
use crate::{Prefs, audio, fonts, models, style};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Busy {
    Loading,
    Idle,
    Recording,
    File,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Text,
    Settings,
    Guide,
    About,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Menu {
    Mic,
    Lang,
}

/// The bar above the text: something to know, maybe with one action.
#[derive(Clone, Debug)]
pub enum Note {
    Cleared,
    Copied,
    Saved(String),
    SaveFailed(String),
    Cancelled,
    FileDone { name: String, audio_s: f32, wall_s: f32 },
    Switched { lang: String, p: f32 },
    Silent,
    MicMissing { wanted: Option<String>, using: String },
    MicChanged(String),
    MicProblem(String),
    MicFailed(String),
    Replaced(usize),
    Learned(String),
    AllChecked,
    Warning(String),
    Error(String),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Warn,
    Err,
}

impl Note {
    pub fn level(&self) -> Level {
        match self {
            Note::Silent | Note::MicMissing { .. } | Note::MicProblem(_) | Note::MicFailed(_) | Note::Warning(_) | Note::SaveFailed(_) => {
                Level::Warn
            }
            Note::Error(_) => Level::Err,
            _ => Level::Info,
        }
    }
}

/// The status line.
#[derive(Clone, Debug, PartialEq)]
pub enum St {
    Starting,
    Loading,
    Ready,
    OpeningMic,
    Listening,
    Finishing,
    Reading(String),
    Detecting,
    Transcribing(String),
    Done,
    DoneRec(f32),
    Cancelled,
    NoModels,
    CouldNotStart,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MicItem {
    /// None: the system default.
    pub id: Option<String>,
    pub name: String,
}

pub struct FileRun {
    pub name: String,
    pub audio_s: f32,
    pub pos: f32,
    pub t0: Instant,
}

/// The "Words to check" panel: the word chosen and the correction being typed.
pub struct Review {
    pub at: At,
    pub draft: String,
    pub learn: bool,
}

/// What was asked to play: a word (Words to check) or a paragraph.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PlayWhat {
    Word(At),
    Para(usize),
}

pub const BARS: usize = 44;

pub struct App {
    pub prefs: Prefs,
    pub ui: Ui,
    cmd: Option<Sender<Cmd>>,
    pub busy: Busy,
    pub page: Page,
    pub guide_topic: usize,
    pub doc: Doc,
    /// The paragraph being edited and its text.
    pub editing: Option<(usize, text_editor::Content)>,
    pub partial: String,
    pub st: St,
    pub note: Option<Note>,
    /// Recent input levels (peak, 0..1), newest last.
    pub levels: VecDeque<f32>,
    pub rec_t0: Option<Instant>,
    pub now: Instant,
    /// The language this recording is in, and whether auto-detect is sure of it yet.
    pub rec_lang: Option<String>,
    pub rec_sure: bool,
    pub file: Option<FileRun>,
    /// Numbers the recordings and files (a word's `src`).
    src_seq: u32,
    /// The recordings and files whose audio the engine holds (their words can be played).
    pub playable: Vec<u32>,
    pub doc_name: Option<String>,
    save_path: Option<PathBuf>,
    pub langs: Vec<String>,
    pub lid: bool,
    pub model_names: Vec<String>,
    pub models_dir: Option<PathBuf>,
    pub missing: Option<Vec<PathBuf>>,
    pub mics: Vec<MicItem>,
    pub default_mic: Option<String>,
    pub menu: Option<Menu>,
    pub find: Option<(String, String)>,
    pub review: Option<Review>,
    /// Auto-detect's last sure answer: language, probability.
    pub detected: Option<(String, f32)>,
    pub dirty: bool,
    pub cpu: String,
    pending_file: Option<PathBuf>,
    pub hotwords: text_editor::Content,
    silent_since: Option<Instant>,
    silent_noted: bool,
    pub dialog: bool,
    close_after_save: bool,
    pub playing: Option<engine::PlayPos>,
    pub play_what: Option<PlayWhat>,
    /// The font of the text (None: the bundled Anek), and the installed fonts to choose from.
    pub text_font: Option<&'static str>,
    pub fonts: Vec<fonts::Installed>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Engine(Ev),
    Tick(Instant),
    Toggle,
    Lang(String),
    PickLang(String),
    Mic(MicItem),
    MenuToggle(Menu),
    CloseMenu,
    Model(String),
    Threads(f32),
    Beam(f32),
    Paragraphs(bool),
    LowCpu(bool),
    FontSize(f32),
    Bigger,
    Smaller,
    Dark(bool),
    UiLang(Ui),
    Hotwords(text_editor::Action),
    Copy,
    Save,
    Saved(Result<PathBuf, String>),
    Open,
    Opened(Option<PathBuf>),
    Cancel,
    Clear,
    Undo,
    Redo,
    Page(Page),
    GuideTopic(usize),
    Key(keyboard::Key, keyboard::Modifiers),
    EscCaptured,
    EditPara(usize),
    EditEnd,
    EditAction(text_editor::Action),
    EditDone,
    FindToggle,
    FindText(String),
    ReplText(String),
    ReplaceAll,
    ReviewToggle,
    PickWord(At),
    Draft(String),
    Learn(bool),
    FixAll,
    FixOne,
    KeepWord,
    Play,
    PlayPara(usize),
    PlayKey,
    TextFont(Option<&'static str>),
    FontsFound(Vec<fonts::Installed>),
    NoteAction,
    NoteClose,
    ChooseModels,
    ModelsChosen(Option<PathBuf>),
    CheckModels,
    CloseRequested,
    DialogSave,
    DialogDrop,
    DialogKeep,
}

/// The microphone list: the system default (named), then every microphone.
fn read_mics() -> (Option<String>, Vec<MicItem>) {
    let (default, mics) = audio::input_devices();
    let dname = default.as_ref().and_then(|d| mics.iter().find(|m| &m.id == d)).map(|m| m.name.clone());
    let mut v = vec![MicItem { id: None, name: dname.clone().unwrap_or_default() }];
    v.extend(mics.into_iter().map(|m| MicItem { id: Some(m.id), name: m.name }));
    (dname, v)
}

pub const EDITOR_ID: &str = "para-editor";

impl App {
    pub fn boot() -> (App, Task<Msg>) {
        let mut prefs = Prefs::load();
        prefs.font_size = prefs.font_size.clamp(14.0, 36.0);
        let (default_mic, mics) = read_mics();
        let pending_file = std::env::args().nth(1).map(PathBuf::from).filter(|p| p.is_file());
        let mut app = App {
            ui: Ui::from_code(&prefs.ui),
            hotwords: text_editor::Content::with_text(&prefs.cfg.hotwords),
            prefs,
            cmd: None,
            busy: Busy::Loading,
            page: Page::Text,
            guide_topic: 0,
            doc: Doc::default(),
            editing: None,
            partial: String::new(),
            st: St::Starting,
            note: None,
            levels: VecDeque::new(),
            rec_t0: None,
            now: Instant::now(),
            rec_lang: None,
            rec_sure: false,
            file: None,
            src_seq: 0,
            playable: Vec::new(),
            doc_name: None,
            save_path: None,
            langs: Vec::new(),
            lid: false,
            model_names: Vec::new(),
            models_dir: None,
            missing: None,
            mics,
            default_mic,
            menu: None,
            find: None,
            review: None,
            detected: None,
            dirty: false,
            cpu: crate::cpu_features(),
            pending_file,
            silent_since: None,
            silent_noted: false,
            dialog: false,
            close_after_save: false,
            playing: None,
            play_what: None,
            text_font: None,
            fonts: Vec::new(),
        };
        app.text_font = app.prefs.text_font.clone().map(fonts::leak);
        if !app.prefs.guide_seen && app.pending_file.is_none() {
            app.page = Page::Guide;
            app.prefs.guide_seen = true;
            app.prefs.save();
        }
        let scan = Task::perform(async { tokio::task::spawn_blocking(fonts::installed).await.unwrap_or_default() }, Msg::FontsFound);
        (app, scan)
    }

    /// The text's font for this text (by its script when it is the bundled Anek).
    pub fn text_font_for(&self, s: &str, weight: iced::font::Weight) -> iced::Font {
        match self.text_font {
            None => style::font_for(s, weight),
            Some(n) => iced::Font { weight, ..iced::Font::with_name(n) },
        }
    }

    /// A word of this recording or file can be played now.
    pub fn can_play(&self, src: u32) -> bool {
        src != 0 && self.busy == Busy::Idle && self.playable.contains(&src)
    }

    /// What of a paragraph can be played: its source, from its first word to its last (s).
    pub fn para_clip(&self, i: usize) -> Option<(u32, f32, f32)> {
        let p = self.doc.paras.get(i)?;
        let src = p.words.iter().find(|w| !w.is_break() && w.src != 0)?.src;
        if !self.can_play(src) {
            return None;
        }
        let (a, b) = p.words.iter().filter(|w| w.src == src && !w.is_break()).fold((f32::MAX, 0f32), |(a, b), w| (a.min(w.t), b.max(w.end)));
        (b > a).then_some((src, a, b))
    }

    /// The paragraph playing now.
    pub fn playing_para(&self) -> Option<usize> {
        match self.play_what {
            Some(PlayWhat::Para(i)) if self.playing.is_some() => Some(i),
            _ => None,
        }
    }

    /// The word being heard now, while a paragraph plays.
    pub fn playing_word(&self) -> Option<At> {
        let i = self.playing_para()?;
        let pos = self.playing.as_ref()?;
        let now = pos.now();
        let p = self.doc.paras.get(i)?;
        p.words.iter().enumerate().filter(|(_, w)| w.src == pos.src && !w.is_break() && w.t <= now + 0.05).last().map(|(wi, _)| (i, wi))
    }

    fn stop_play(&mut self) {
        if self.playing.is_some() {
            self.send(Cmd::StopPlay);
        }
    }

    pub fn s(&self) -> &'static i18n::S {
        i18n::get(self.ui)
    }

    pub fn title(&self) -> String {
        let s = self.s();
        let rec = if self.busy == Busy::Recording { format!("● {} – ", s.listening_t) } else { String::new() };
        let star = if self.dirty && !self.doc.is_empty() { "*" } else { "" };
        let name = self
            .save_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .or_else(|| self.doc_name.clone())
            .unwrap_or_else(|| s.untitled.to_string());
        format!("{rec}{star}{name} – {}", s.app)
    }

    pub fn theme(&self) -> Theme {
        style::theme(self.prefs.dark)
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let engine = Subscription::run(|| {
            iced::stream::channel(256, async |mut out| {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                let cmd = engine::Engine::spawn(tx);
                let _ = out.send(Msg::Engine(Ev::Ready(cmd))).await;
                while let Some(e) = rx.recv().await {
                    if out.send(Msg::Engine(e)).await.is_err() {
                        break;
                    }
                }
            })
        });
        let keys = keyboard::listen().filter_map(|e| match e {
            keyboard::Event::KeyPressed { key, modifiers, .. } => Some(Msg::Key(key, modifiers)),
            _ => None,
        });
        // Esc that a text field kept (Find, the correction box): still closes the bar
        let esc = iced::event::listen_with(|e, status, _| match (e, status) {
            (
                iced::Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Escape), .. }),
                iced::event::Status::Captured,
            ) => Some(Msg::EscCaptured),
            _ => None,
        });
        let close = window::close_requests().map(|_| Msg::CloseRequested);
        let mut subs = vec![engine, keys, esc, close];
        if matches!(self.busy, Busy::Recording | Busy::File) {
            subs.push(iced::time::every(Duration::from_millis(250)).map(Msg::Tick));
        } else if self.playing.is_some() {
            // the word being heard is lit up
            subs.push(iced::time::every(Duration::from_millis(50)).map(Msg::Tick));
        }
        Subscription::batch(subs)
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.cmd {
            let _ = tx.send(c);
        }
    }

    fn configure(&mut self) {
        self.prefs.save();
        self.send(Cmd::Configure(self.prefs.cfg.clone()));
    }

    fn sel(&self) -> LangSel {
        if self.prefs.lang == "auto" {
            LangSel::Auto { last: self.prefs.last_auto.clone() }
        } else {
            LangSel::Fixed(self.prefs.lang.clone())
        }
    }

    pub fn can_start(&self) -> bool {
        self.missing.is_none() && matches!(self.busy, Busy::Idle | Busy::Recording)
    }

    /// Finish editing a paragraph: its text goes into the document.
    fn commit_edit(&mut self) {
        if let Some((i, c)) = self.editing.take() {
            let before = self.doc.text();
            let t = c.text();
            self.doc.set_para(i, t.trim_end_matches('\n'));
            self.doc.tidy();
            if self.doc.text() != before {
                self.dirty = true;
            }
            self.fix_review();
        }
    }

    /// The panel's word is still one to check, or the next one is chosen (or the panel closes).
    fn fix_review(&mut self) {
        let Some(r) = &self.review else { return };
        let un = self.doc.unsure();
        if un.contains(&r.at) {
            return;
        }
        let learn = r.learn;
        self.review = un.first().map(|&at| Review { at, draft: self.bare_at(at), learn });
    }

    fn bare_at(&self, at: At) -> String {
        self.doc.word(at).map(|w| doc::bare(&w.text).to_string()).unwrap_or_default()
    }

    /// After a correction: the next word to check, after this one.
    fn next_review(&mut self, from: At) {
        let learn = self.review.as_ref().is_none_or(|r| r.learn);
        let un = self.doc.unsure();
        let next = un.iter().find(|&&a| a > from).or(un.first()).copied();
        self.review = next.map(|at| Review { at, draft: self.bare_at(at), learn });
        if self.review.is_none() {
            self.note = Some(Note::AllChecked);
        }
        self.stop_play();
    }

    /// Add a word to the custom words (if not there).
    fn learn(&mut self, word: &str) {
        let w = doc::bare(word.trim()).to_string();
        if w.is_empty() || self.prefs.cfg.hotwords.lines().any(|l| l.trim() == w) {
            return;
        }
        let mut h = self.prefs.cfg.hotwords.trim_end().to_string();
        if !h.is_empty() {
            h.push('\n');
        }
        h.push_str(&w);
        self.prefs.cfg.hotwords = h;
        self.hotwords = text_editor::Content::with_text(&self.prefs.cfg.hotwords);
        self.configure();
        self.note = Some(Note::Learned(w));
    }

    fn save_task(&self, path: Option<PathBuf>) -> Task<Msg> {
        let body = self.doc.text().trim_end().to_string() + "\n";
        let name = self.doc_name.clone().unwrap_or_else(|| "transcript.txt".into());
        Task::perform(
            async move {
                let p = match path {
                    Some(p) => p,
                    None => {
                        let f = rfd::AsyncFileDialog::new().set_file_name(&name).add_filter("Text", &["txt"]).save_file().await;
                        match f {
                            Some(f) => f.path().to_path_buf(),
                            None => return Err(String::new()),
                        }
                    }
                };
                std::fs::write(&p, body).map_err(|e| e.to_string())?;
                Ok(p)
            },
            Msg::Saved,
        )
    }

    fn quit(&self) -> Task<Msg> {
        self.send(Cmd::Stop);
        self.send(Cmd::Cancel);
        iced::exit()
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Engine(ev) => return self.on_engine(ev),
            Msg::Tick(now) => {
                self.now = now;
                if self.busy == Busy::Recording {
                    let quiet = self.silent_since.is_some_and(|t| now.duration_since(t) >= Duration::from_secs(5));
                    if quiet && !self.silent_noted {
                        self.silent_noted = true;
                        self.note = Some(Note::Silent);
                    }
                }
            }
            Msg::Toggle => match self.busy {
                Busy::Idle if self.missing.is_none() => {
                    self.commit_edit();
                    self.menu = None;
                    self.find = None;
                    self.review = None;
                    if !matches!(self.note, Some(Note::MicMissing { .. })) {
                        self.note = None;
                    }
                    self.busy = Busy::Recording;
                    self.st = St::OpeningMic;
                    self.levels.clear();
                    self.silent_since = None;
                    self.silent_noted = false;
                    self.rec_lang = None;
                    self.rec_sure = false;
                    self.src_seq += 1;
                    self.send(Cmd::Start(self.sel(), self.src_seq));
                }
                Busy::Recording => {
                    self.st = St::Finishing;
                    self.send(Cmd::Stop);
                }
                _ => {}
            },
            Msg::Lang(code) => {
                self.prefs.lang = code;
                self.prefs.save();
                self.menu = None;
            }
            Msg::PickLang(code) => {
                self.prefs.lang = if self.prefs.lang == code { "auto".into() } else { code };
                self.prefs.save();
            }
            Msg::Mic(m) => {
                self.menu = None;
                if m.id != self.prefs.cfg.mic {
                    self.prefs.mic_name = m.id.as_ref().map(|_| m.name.clone());
                    self.prefs.cfg.mic = m.id;
                    if matches!(self.note, Some(Note::MicMissing { .. } | Note::Silent | Note::MicFailed(_) | Note::MicProblem(_))) {
                        self.note = None;
                    }
                    self.silent_since = None;
                    self.silent_noted = false;
                    self.configure();
                }
            }
            Msg::MenuToggle(m) => {
                if self.menu == Some(m) {
                    self.menu = None;
                } else {
                    if m == Menu::Mic {
                        // read again each time: microphones plugged in since show up
                        (self.default_mic, self.mics) = read_mics();
                    }
                    self.menu = Some(m);
                }
            }
            Msg::CloseMenu => self.menu = None,
            Msg::Model(m) => {
                if m != self.prefs.cfg.model && self.busy == Busy::Idle {
                    self.prefs.cfg.model = m;
                    self.busy = Busy::Loading;
                    self.st = St::Loading;
                    self.configure();
                }
            }
            Msg::Threads(t) => {
                self.prefs.cfg.threads = t.round() as usize;
                self.configure();
            }
            Msg::Beam(b) => {
                self.prefs.cfg.beam = b.round() as usize;
                self.configure();
            }
            Msg::Paragraphs(p) => {
                if self.busy == Busy::Idle {
                    self.prefs.cfg.paragraphs = p;
                    self.busy = Busy::Loading;
                    self.st = St::Loading;
                    self.configure();
                }
            }
            Msg::LowCpu(v) => {
                self.prefs.cfg.low_cpu = v;
                self.configure();
            }
            Msg::FontSize(s) => {
                self.prefs.font_size = (s / 2.0).round() * 2.0;
                self.prefs.save();
            }
            Msg::Bigger => return self.update(Msg::FontSize((self.prefs.font_size + 2.0).min(36.0))),
            Msg::Smaller => return self.update(Msg::FontSize((self.prefs.font_size - 2.0).max(14.0))),
            Msg::Dark(d) => {
                self.prefs.dark = d;
                self.prefs.save();
            }
            Msg::UiLang(u) => {
                self.ui = u;
                self.prefs.ui = u.code().into();
                self.prefs.save();
            }
            Msg::Hotwords(a) => {
                let edit = a.is_edit();
                self.hotwords.perform(a);
                if edit {
                    self.prefs.cfg.hotwords = self.hotwords.text().trim().to_string();
                    self.configure();
                }
            }
            Msg::Copy => {
                self.commit_edit();
                if !self.doc.is_empty() {
                    self.note = Some(Note::Copied);
                    return iced::clipboard::write(self.doc.text());
                }
            }
            Msg::Save => {
                self.commit_edit();
                if !self.doc.is_empty() {
                    return self.save_task(self.save_path.clone());
                }
            }
            Msg::Saved(r) => match r {
                Ok(p) => {
                    self.dirty = false;
                    self.note = Some(Note::Saved(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                    self.save_path = Some(p);
                    if self.close_after_save {
                        return self.quit();
                    }
                }
                Err(e) => {
                    self.close_after_save = false;
                    if !e.is_empty() {
                        self.note = Some(Note::SaveFailed(e));
                    }
                }
            },
            Msg::Open => {
                if self.busy == Busy::Idle && self.missing.is_none() {
                    return Task::perform(
                        async {
                            rfd::AsyncFileDialog::new()
                                .add_filter(
                                    "Audio",
                                    &["wav", "mp3", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "mkv", "webm", "aiff", "aif", "caf"],
                                )
                                .pick_file()
                                .await
                                .map(|f| f.path().to_path_buf())
                        },
                        Msg::Opened,
                    );
                }
            }
            Msg::Opened(p) => {
                if let (Some(p), Busy::Idle) = (p, self.busy) {
                    self.commit_edit();
                    self.note = None;
                    self.review = None;
                    self.find = None;
                    self.menu = None;
                    if self.doc.is_empty() {
                        self.doc_name = p.file_stem().map(|s| format!("{}.txt", s.to_string_lossy()));
                        self.save_path = None;
                    }
                    self.src_seq += 1;
                    self.busy = Busy::File;
                    self.st = St::Reading(file_name(&p));
                    self.send(Cmd::File(p, self.sel(), self.src_seq));
                }
            }
            Msg::Cancel => {
                if self.busy == Busy::File {
                    self.send(Cmd::Cancel);
                }
            }
            Msg::Clear => {
                if matches!(self.busy, Busy::Idle | Busy::Loading) && !self.doc.is_empty() {
                    self.stop_play();
                    self.editing = None;
                    self.doc.clear();
                    self.review = None;
                    self.find = None;
                    self.dirty = false;
                    self.doc_name = None;
                    self.save_path = None;
                    self.note = Some(Note::Cleared);
                }
            }
            Msg::Undo => {
                if matches!(self.busy, Busy::Idle | Busy::Loading) {
                    self.commit_edit();
                    if self.doc.undo() {
                        self.dirty = true;
                        if matches!(self.note, Some(Note::Cleared)) {
                            self.note = None;
                        }
                        self.fix_review();
                    }
                }
            }
            Msg::Redo => {
                if matches!(self.busy, Busy::Idle | Busy::Loading) {
                    self.commit_edit();
                    if self.doc.redo() {
                        self.dirty = true;
                        self.fix_review();
                    }
                }
            }
            Msg::Page(p) => {
                self.commit_edit();
                self.menu = None;
                self.page = p;
            }
            Msg::GuideTopic(i) => self.guide_topic = i,
            Msg::Key(key, m) => return self.on_key(key, m),
            Msg::EscCaptured => {
                if self.editing.is_none() && self.menu.is_none() && !self.dialog {
                    self.find = None;
                }
            }
            Msg::EditPara(i) => {
                if self.doc.live_para() == Some(i) || self.editing.as_ref().is_some_and(|e| e.0 == i) {
                    return Task::none();
                }
                self.commit_edit();
                self.menu = None;
                if let Some(p) = self.doc.paras.get(i) {
                    let mut c = text_editor::Content::with_text(&p.text());
                    c.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                    self.editing = Some((i, c));
                    return iced::widget::operation::focus(EDITOR_ID);
                }
            }
            Msg::EditEnd => {
                if self.busy == Busy::Recording || self.missing.is_some() {
                    return Task::none();
                }
                self.commit_edit();
                self.menu = None;
                let i = self.doc.new_para();
                self.editing = Some((i, text_editor::Content::new()));
                return iced::widget::operation::focus(EDITOR_ID);
            }
            Msg::EditAction(a) => {
                if let Some((_, c)) = self.editing.as_mut() {
                    c.perform(a);
                }
            }
            Msg::EditDone => self.commit_edit(),
            Msg::FindToggle => {
                self.find = if self.find.is_some() { None } else { Some((String::new(), String::new())) };
                if self.find.is_some() {
                    self.commit_edit();
                    return iced::widget::operation::focus("find");
                }
            }
            Msg::FindText(q) => {
                if let Some(f) = self.find.as_mut() {
                    f.0 = q;
                }
            }
            Msg::ReplText(r) => {
                if let Some(f) = self.find.as_mut() {
                    f.1 = r;
                }
            }
            Msg::ReplaceAll => {
                if let Some((q, r)) = self.find.clone() {
                    if matches!(self.busy, Busy::Idle | Busy::Loading) {
                        let n = self.doc.replace_all(&q, &r);
                        if n > 0 {
                            self.dirty = true;
                            self.note = Some(Note::Replaced(n));
                            self.fix_review();
                        }
                    }
                }
            }
            Msg::ReviewToggle => {
                if self.review.is_some() {
                    self.review = None;
                } else if let Some(&at) = self.doc.unsure().first() {
                    self.commit_edit();
                    self.review = Some(Review { at, draft: self.bare_at(at), learn: true });
                }
            }
            Msg::PickWord(at) => {
                if matches!(self.busy, Busy::Recording) && self.doc.live_para() == Some(at.0) {
                    return Task::none();
                }
                self.commit_edit();
                let learn = self.review.as_ref().is_none_or(|r| r.learn);
                self.review = Some(Review { at, draft: self.bare_at(at), learn });
                self.stop_play();
                return iced::widget::operation::focus("draft");
            }
            Msg::Draft(s) => {
                if let Some(r) = self.review.as_mut() {
                    r.draft = s;
                }
            }
            Msg::Learn(b) => {
                if let Some(r) = self.review.as_mut() {
                    r.learn = b;
                }
            }
            Msg::FixAll | Msg::FixOne => {
                if let Some(r) = &self.review {
                    let (at, draft, learn) = (r.at, r.draft.clone(), r.learn);
                    let ats = if matches!(msg, Msg::FixAll) { self.doc.same_unsure(at) } else { vec![at] };
                    let changed = self.doc.word(at).is_some_and(|w| doc::bare(&w.text) != draft.trim());
                    self.doc.correct(&ats, &draft);
                    self.dirty = true;
                    if learn && changed {
                        self.learn(&draft);
                    }
                    self.next_review(at);
                }
            }
            Msg::KeepWord => {
                if let Some(r) = &self.review {
                    let at = r.at;
                    let ats = self.doc.same_unsure(at);
                    self.doc.accept(&ats);
                    self.next_review(at);
                }
            }
            Msg::Play => {
                if self.playing.is_some() {
                    self.send(Cmd::StopPlay);
                } else if let Some(r) = &self.review {
                    let at = r.at;
                    if let Some(w) = self.doc.word(at).filter(|w| self.can_play(w.src)) {
                        // a little before and after, so the word is not cut
                        self.send(Cmd::Play { src: w.src, from: w.t - 0.25, to: (w.end + 0.35).max(w.t + 0.3) });
                        self.play_what = Some(PlayWhat::Word(at));
                    }
                }
            }
            Msg::PlayPara(i) => {
                if self.playing_para() == Some(i) {
                    self.send(Cmd::StopPlay);
                } else if let Some((src, a, b)) = self.para_clip(i) {
                    self.send(Cmd::Play { src, from: a - 0.15, to: b + 0.4 });
                    self.play_what = Some(PlayWhat::Para(i));
                }
            }
            Msg::PlayKey => {
                if self.playing.is_some() {
                    self.send(Cmd::StopPlay);
                } else if let Some((i, _)) = &self.editing {
                    return self.update(Msg::PlayPara(*i));
                } else if self.review.is_some() {
                    return self.update(Msg::Play);
                }
            }
            Msg::TextFont(f) => {
                self.text_font = f;
                self.prefs.text_font = f.map(String::from);
                self.prefs.save();
            }
            Msg::FontsFound(v) => self.fonts = v,
            Msg::NoteAction => match self.note.clone() {
                Some(Note::Cleared) => return self.update(Msg::Undo),
                Some(Note::Switched { lang, .. }) => {
                    self.prefs.lang = lang;
                    self.prefs.save();
                    self.note = None;
                }
                Some(Note::Silent | Note::MicMissing { .. } | Note::MicProblem(_) | Note::MicFailed(_)) => {
                    return self.update(Msg::MenuToggle(Menu::Mic));
                }
                _ => {}
            },
            Msg::NoteClose => self.note = None,
            Msg::ChooseModels => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().pick_folder().await.map(|f| f.path().to_path_buf()) },
                    Msg::ModelsChosen,
                );
            }
            Msg::ModelsChosen(p) => {
                if let Some(p) = p {
                    self.prefs.cfg.models_dir = Some(p);
                    self.busy = Busy::Loading;
                    self.st = St::Loading;
                    self.configure();
                }
            }
            Msg::CheckModels => {
                self.busy = Busy::Loading;
                self.st = St::Loading;
                self.configure();
            }
            Msg::CloseRequested => {
                self.commit_edit();
                if self.dirty && !self.doc.is_empty() {
                    self.dialog = true;
                    self.menu = None;
                } else {
                    return self.quit();
                }
            }
            Msg::DialogSave => {
                self.dialog = false;
                self.close_after_save = true;
                return self.save_task(self.save_path.clone());
            }
            Msg::DialogDrop => return self.quit(),
            Msg::DialogKeep => self.dialog = false,
        }
        Task::none()
    }

    fn on_key(&mut self, key: keyboard::Key, m: keyboard::Modifiers) -> Task<Msg> {
        use keyboard::key::Named;
        if self.dialog {
            if key == keyboard::Key::Named(Named::Escape) {
                self.dialog = false;
            }
            return Task::none();
        }
        let ch = |c: &str| matches!(key.as_ref(), keyboard::Key::Character(k) if k.eq_ignore_ascii_case(c));
        match key.as_ref() {
            keyboard::Key::Named(Named::F2) => return self.update(Msg::Toggle),
            keyboard::Key::Named(Named::F1) => return self.update(Msg::Page(if self.page == Page::Guide { Page::Text } else { Page::Guide })),
            _ if m.command() && ch("s") => return self.update(Msg::Save),
            _ if m.command() && ch("o") => return self.update(Msg::Open),
            _ if m.command() && ch("f") && self.page == Page::Text => return self.update(Msg::FindToggle),
            _ if m.command() && (ch("y") || (ch("z") && m.shift())) => return self.update(Msg::Redo),
            _ if m.command() && ch("z") => return self.update(Msg::Undo),
            keyboard::Key::Named(Named::Space) if m.command() => return self.update(Msg::PlayKey),
            _ if m.command() && ch(" ") => return self.update(Msg::PlayKey),
            keyboard::Key::Named(Named::Escape) => {
                if self.menu.is_some() {
                    self.menu = None;
                } else if self.editing.is_some() {
                    self.commit_edit();
                } else if self.page != Page::Text {
                    self.page = Page::Text;
                } else if self.busy == Busy::File {
                    return self.update(Msg::Cancel);
                } else if self.find.is_some() {
                    self.find = None;
                } else if self.review.is_some() {
                    self.review = None;
                } else if self.note.is_some() {
                    self.note = None;
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn on_engine(&mut self, ev: Ev) -> Task<Msg> {
        match ev {
            Ev::Ready(tx) => {
                self.cmd = Some(tx);
                self.configure();
            }
            Ev::Status(k) => {
                self.st = match k.as_str() {
                    "loading" => St::Loading,
                    "detecting" => St::Detecting,
                    "reading" => match &self.st {
                        St::Reading(n) => St::Reading(n.clone()),
                        _ => St::Reading(String::new()),
                    },
                    _ => self.st.clone(),
                }
            }
            Ev::Error(e) => {
                if self.st == St::OpeningMic {
                    self.st = St::CouldNotStart;
                }
                self.note = Some(Note::Error(e));
            }
            Ev::NoModels { searched } => {
                self.missing = Some(searched);
                if self.busy == Busy::Loading {
                    self.busy = Busy::Idle;
                }
                self.st = St::NoModels;
            }
            Ev::Loaded { langs, lid, dir, .. } => {
                self.missing = None;
                self.model_names = models::list_asr(dir.as_deref());
                self.models_dir = dir;
                if self.prefs.lang != "auto" && !langs.contains(&self.prefs.lang) {
                    self.prefs.lang = "auto".into();
                }
                self.langs = langs;
                self.lid = lid;
                if self.busy == Busy::Loading {
                    self.busy = Busy::Idle;
                }
                if matches!(self.st, St::Starting | St::Loading | St::NoModels) {
                    self.st = St::Ready;
                }
                if let Some(p) = self.pending_file.take() {
                    return self.update(Msg::Opened(Some(p)));
                }
            }
            Ev::Started { lang, auto, .. } => {
                self.st = St::Listening;
                self.rec_t0 = Some(Instant::now());
                self.now = Instant::now();
                self.rec_lang = Some(lang);
                self.rec_sure = !auto;
                self.doc.begin(false, self.src_seq);
                self.dirty = true;
            }
            Ev::Detected { lang, p, sure, .. } => {
                if sure {
                    self.detected = Some((lang.clone(), p));
                    self.rec_sure = true;
                    if self.busy == Busy::Recording {
                        self.rec_lang = Some(lang.clone());
                    }
                    self.prefs.last_auto = Some(lang);
                    self.prefs.save();
                }
            }
            Ev::Switched(lang) => {
                let p = self.detected.as_ref().filter(|d| d.0 == lang).map_or(0.0, |d| d.1);
                self.rec_lang = Some(lang.clone());
                self.note = Some(Note::Switched { lang, p });
            }
            Ev::MicChanged(m) => self.note = Some(Note::MicChanged(m.split(" (").next().unwrap_or(&m).to_string())),
            Ev::MicFallback(using) => self.note = Some(Note::MicMissing { wanted: self.prefs.mic_name.clone(), using }),
            Ev::MicProblem(n) => self.note = Some(Note::MicProblem(n)),
            Ev::MicSwitchFailed(n) => self.note = Some(Note::MicFailed(n)),
            Ev::Warning(w) => self.note = Some(Note::Warning(w)),
            Ev::Words(ws) => {
                self.doc.add(&ws);
                self.dirty = true;
            }
            Ev::ReplaceWords(ws) => {
                if self.editing.is_some() && self.doc.live_para().is_some() {
                    self.commit_edit();
                }
                self.doc.replace(&ws);
                self.dirty = true;
                self.fix_review();
            }
            Ev::Partial(s) => self.partial = s,
            Ev::Level(l) => {
                self.levels.push_back(l);
                while self.levels.len() > BARS {
                    self.levels.pop_front();
                }
                if l > 0.003 {
                    self.silent_since = None;
                    if self.silent_noted {
                        self.silent_noted = false;
                        if matches!(self.note, Some(Note::Silent)) {
                            self.note = None;
                        }
                    }
                } else if self.silent_since.is_none() {
                    self.silent_since = Some(Instant::now());
                }
            }
            Ev::Stopped { audio_s, .. } => {
                self.busy = Busy::Idle;
                self.doc.end();
                self.partial.clear();
                self.rec_t0 = None;
                self.levels.clear();
                if matches!(self.note, Some(Note::Silent)) {
                    self.note = None;
                }
                self.st = if audio_s > 0.0 { St::DoneRec(audio_s) } else { St::CouldNotStart };
            }
            Ev::FileStarted { name, audio_s, .. } => {
                self.file = Some(FileRun { name: name.clone(), audio_s, pos: 0.0, t0: Instant::now() });
                self.st = St::Transcribing(name);
                self.doc.begin(true, self.src_seq);
                self.dirty = true;
            }
            Ev::FileProgress(pos) => {
                if let Some(f) = self.file.as_mut() {
                    f.pos = pos;
                }
            }
            Ev::FileDone { audio_s, wall_s, cancelled } => {
                self.busy = Busy::Idle;
                self.doc.end();
                let name = self.file.take().map(|f| f.name).unwrap_or_default();
                if cancelled {
                    if !matches!(self.note, Some(Note::Error(_))) {
                        self.note = Some(Note::Cancelled);
                    }
                    self.st = St::Cancelled;
                } else {
                    self.note = Some(Note::FileDone { name, audio_s, wall_s });
                    self.st = St::Done;
                    if let Some(&at) = self.doc.unsure().first() {
                        self.review = Some(Review { at, draft: self.bare_at(at), learn: true });
                    }
                }
            }
            Ev::Playing(p) => {
                if p.is_none() {
                    self.play_what = None;
                }
                self.playing = p;
            }
            Ev::Playable(v) => self.playable = v,
        }
        Task::none()
    }

    /// Elapsed recording time (s).
    pub fn rec_secs(&self) -> f32 {
        self.rec_t0.map_or(0.0, |t| self.now.saturating_duration_since(t).as_secs_f32())
    }

    pub fn mic_label(&self) -> String {
        let s = self.s();
        match &self.prefs.cfg.mic {
            None => match &self.default_mic {
                Some(n) => i18n::fill(s.default_mic, &[n]),
                None => s.system_mic.to_string(),
            },
            Some(id) => self
                .mics
                .iter()
                .find(|m| m.id.as_deref() == Some(id))
                .map(|m| m.name.clone())
                .or_else(|| self.prefs.mic_name.clone())
                .unwrap_or_else(|| s.saved_mic.to_string()),
        }
    }

    pub fn lang_label(&self) -> String {
        let s = self.s();
        if self.prefs.lang != "auto" {
            return i18n::lang_both(&self.prefs.lang, self.ui);
        }
        let cur = if self.busy == Busy::Recording { self.rec_lang.as_ref().filter(|_| self.rec_sure) } else { None };
        match (cur, &self.detected) {
            (Some(l), Some((dl, p))) if l == dl => i18n::fill(s.auto_lang, &[&format!("{}, {:.0} %", i18n::lang(l, self.ui), p * 100.0)]),
            (Some(l), _) => i18n::fill(s.auto_lang, &[&i18n::lang(l, self.ui)]),
            (None, Some((l, p))) if self.busy != Busy::Recording => {
                i18n::fill(s.auto_lang, &[&format!("{}, {:.0} %", i18n::lang(l, self.ui), p * 100.0)])
            }
            _ => s.auto_detect.to_string(),
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
