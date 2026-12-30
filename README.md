# Voice2Text

An offline desktop dictation app for **Tamil, Telugu, Kannada and Malayalam**. You speak, the text appears in an
editor where you can fix it as you go, and then you copy it or save it as `.txt`. It uses the
[tinyasr](https://github.com/dkaraush/tinyasr) `ta-te-kn-ml` model (Apache-2.0).

- **Fully offline.** The speech models are built into the executable, and the app makes no network calls (it depends on no
  networking crates).
- **Live dictation.** Text appears while you speak (grey = not final yet). Each sentence is re-decoded with full
  context at pauses, then committed. Punctuation and numbers are written by the model.
- **Language.** Choose *Auto-detect* or pick one of the model's languages. Auto-detect uses `tinylid` on the
  speech it hears (after 1, 2, 5, 10 and 20 s). If it becomes sure of a different language, it re-recognizes the
  recording so far in that language. It remembers the last language it detected and starts the next recording there.
- **Microphone choice.** The picker on the toolbar lists every connected microphone by name. "Default: …"
  follows whatever the system has set. The list is read again each time you open it, so a mic plugged in later shows
  up, and you can switch mics while recording without losing text. The choice is saved by device id. If that mic is
  unplugged next time, the app uses the default and says so. On Linux it goes through PipeWire/PulseAudio, so
  devices show their real names and can be shared with other apps; it falls back to raw ALSA when no sound server is
  running. Sources that capture the speakers ("Monitor of …") are hidden.
- **Audio files.** *Open audio file…* (or pass a file on the command line) transcribes wav, mp3, flac, ogg/vorbis,
  m4a/aac and mkv/webm.
- **For less correction afterwards:**
  - *Custom words*: names, places and terms the recognizer should prefer (context biasing).
  - *Beam width*: higher is more careful, lower is faster.
  - *Paragraphs*: long text is split into paragraphs (tinypar).
- **Guide.** A built-in Guide screen (toolbar button or F1) explains every button and setting, with shortcuts,
  tips for accurate text and troubleshooting. It opens by itself on the first start.
- **Shortcuts.** F1 opens the guide, F2 starts/stops dictation, Ctrl+S saves, Ctrl+O opens an audio file, Esc cancels a file.

## CPU and GPU

tinyasr runs **on the CPU only**. It has hand-written SIMD kernels (AVX-512 VNNI / AVX-VNNI / AVX2 on x86-64,
i8mm / dotprod / NEON on ARM) and uses several threads. It has no GPU backend, so the app does not use the GPU for
recognition. You don't need one: on a Ryzen 9 9900X a file transcribes at about 80–100× real time and live dictation
keeps up easily. *Settings → Compute* shows the SIMD level detected and sets the number of threads. (The window
itself is drawn with wgpu, so the GPU is used only for drawing the interface.)

## Build & run

Requirements: a recent stable Rust (built and tested with 1.95) and, on Linux, the ALSA headers (`libasound2-dev`). PipeWire and PulseAudio work through
their ALSA plug-ins.

```bash
cargo run --release            # the app
./scripts/package.sh           # dist/tamil-voice2text/: one executable with the models inside (~80 MB)
./scripts/install-linux.sh     # ~/.local install + app-menu entry
```

### Install Rust (Linux and macOS)

Check whether you have it: `rustc --version`. You need 1.92 or newer.

- **Not installed** ("command not found"): install it with [rustup](https://rustup.rs), the official installer, and
  accept the default options. On a Mac, run `xcode-select --install` first.

  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  . "$HOME/.cargo/env"      # or open a new terminal
  rustc --version           # should now print the version
  ```

- **Older than 1.92**: run `rustup update stable`. If there is no `rustup` command, Rust came from a package manager:
  update it there.

### macOS (from source)

Not yet tested on a Mac. The libraries used support macOS on Apple silicon and Intel.

1. Install Apple's command line tools, [Rust](#install-rust-linux-and-macos) if you don't have it, and Git LFS (here with
   [Homebrew](https://brew.sh)):

   ```bash
   xcode-select --install    # says so if they are already installed
   brew install git-lfs
   git lfs install
   ```

2. Get the code and the speech models, then build and start the app. The first build takes a few minutes:

   ```bash
   git clone https://github.com/khaleeljageer/tamil-voice2text.git
   cd tamil-voice2text
   git lfs pull
   cargo run --release
   ```

3. The first time you record, macOS should ask to let your terminal app use the microphone: choose *Allow*. If it does
   not ask, or no speech is heard, turn the terminal on in *System Settings → Privacy & Security → Microphone* and
   restart it.

The built app is the single file `target/release/tamil-voice2text`; there is no `.app` bundle or installer for macOS yet.
Use Cmd where the Guide says Ctrl, and fn+F1 / fn+F2 if the function keys control brightness. Cmd+Space usually opens
Spotlight, so use the Play buttons instead. Settings are kept in `~/Library/Application Support/tamil-voice2text/`, and
an optional models folder can go there too.

The files in `models/` (Git LFS: run `git lfs pull` first) are built into the executable. For quicker development
builds, `cargo run --no-default-features` leaves them out and reads the folder.

A models folder is optional and takes priority over the built-in models. Any file it lacks comes from the executable,
so a folder with just another `.tzf` works. The app looks for one in: `$TAMIL_V2T_MODELS`, then `models/` next to the executable, `models/` in the working
directory, then `~/.local/share/tamil-voice2text/models`. The files:

| file | what |
|---|---|
| `ta-te-kn-ml.tzf` (or `.tzf.gz`) | the recognizer (any other tinyasr `.tzf` can sit next to it and be picked in Settings) |
| `silero_vad.onnx` | voice activity detection (required) |
| `tinylid.bin` | spoken-language identification (for Auto-detect) |
| `tinypar.tpar` | paragraph formatting (optional) |

The source of tinyasr is vendored in `vendor/tinyasr` (repository HEAD, model format v10; the crates.io 0.1.0 release
is older), with these changes, marked `tamil-voice2text patch` in the code:

- `model.rs`, `search`: TDT beam search could prefer a path that blanks through a whole piece (fewer steps, less
  score lost), so 20 s of fast speech came out empty. When the beam's text is much shorter than greedy decoding's,
  the greedy text is used.
- `file.rs`, `next_here`: on some 20 s windows the model stops writing part-way (blank above every token), while the
  same speech decodes fine in another window, and that text was dropped. A piece with >= 3 s of speech and no token
  is decoded again ending where that stretch starts; the rest becomes the next piece.

On a 20-minute Tamil speech this took the file transcript from 520–915 words (depending on the encoding) to about
1,900, at about 65–70× real time instead of about 95×.

- Word confidence (`Word.conf`, for Words to check): the lowest probability of the word's letter pieces, each taken
  among the non-blank outputs (`model.rs`, `text.rs`). It is used only for reporting, never for decoding. Words
  under 0.25 are highlighted, about 3–4 % on the test speech. Those marks are hints: some correct words score low.

## Command line

```bash
tamil-voice2text recording.m4a                      # open the app and transcribe the file
tamil-voice2text --transcribe recording.wav [ta|te|kn|ml|auto]   # text to stdout, no window
tamil-voice2text --transcribe recording.wav ta --words           # one line per word: start, confidence, text
tamil-voice2text --dictate 30 [ta|auto]             # 30 s from the microphone, text to stdout
tamil-voice2text --list-mics                        # microphones and their ids (* = default)
tamil-voice2text --test-mic [ID]                    # open a mic for 1 s, print its rate and level only
tamil-voice2text --test-speaker                     # a quiet 0.6 s tone, played the way Play does
```

`TAMIL_V2T_FAKE_MIC=file.wav` plays a file as a 48 kHz microphone in real time, for testing the live path without
speaking. `TAMIL_V2T_SPEAKER=name` plays on the output whose name contains `name` instead of the default, for example
a silent sink made with `pw-cli create-node adapter '{ factory.name=support.null-audio-sink node.name=v2t-test
media.class=Audio/Sink audio.position=[FL FR] }'`, recorded with `pw-record -P '{ stream.capture.sink=true }'
--target v2t-test out.wav`.

Settings are kept in `~/.config/tamil-voice2text/settings.json`.

## Layout

- `src/main.rs`: start-up, fonts, settings and small formatting helpers.
- `src/app.rs`: the app's state and what each message does (keys, menus, notices, close dialog).
- `src/view.rs`: the main screen: toolbar, find bar, notice, text, Words to check panel, dock, menus.
- `src/pages.rs`: the Settings, Guide and About pages.
- `src/style.rs`: the design's colours (light, dark), fonts, button and field styles, icons.
- `src/i18n.rs`: every string of the interface, in English and Tamil, and the Guide text.
- `src/doc.rs`: the document: paragraphs of words with time and confidence, editing, undo/redo, find/replace.
- `src/cli.rs`: the command line modes.
- `src/fonts.rs`: finds the installed fonts that can write the text, for the Text font setting.
- `assets/fonts/`: Anek (OFL), static Regular, Medium and SemiBold for Latin, Tamil, Telugu, Kannada and Malayalam.
- `docs/REQUIREMENTS.md`: requirements, status and open questions; `docs/UI-PLAN.md`: the design and its phases.
- `src/engine.rs`: the worker thread. It runs the models, live sessions, auto-detect and file transcription.
- `src/audio.rs`: microphone listing and capture, and playback for Play (cpal: PulseAudio/PipeWire host on Linux, ALSA fallback).
- `src/resample.rs`: a streaming resampler from the device rate to 16 kHz.
- `src/decode.rs`: audio file decoding (symphonia).
- `src/models.rs`: finds and loads the model files, built in or from a folder.

iced was chosen because its text engine (cosmic-text / HarfBuzz shaping) renders Tamil, Telugu, Kannada and Malayalam
conjuncts correctly, and it needs no system GUI toolkit.
