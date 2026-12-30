//! Microphone capture (cpal): mono f32 at the device's own rate, handed to a callback.
//!
//! On Linux the PulseAudio host is used when a sound server runs (PipeWire or PulseAudio): it lists the real inputs by
//! name and can share them with other apps. Raw ALSA devices are the fallback (no sound server); other systems use
//! their own host (WASAPI, CoreAudio).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat};

pub struct Mic {
    _stream: Option<cpal::Stream>,
    _stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub rate: u32,
    pub name: String,
    /// Set when the chosen microphone was not found and the default one is used instead.
    pub fallback: Option<String>,
}

/// An input device: `id` is stable across runs (saved in the settings), `name` is what people read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicInfo {
    pub id: String,
    pub name: String,
}

fn host() -> cpal::Host {
    #[cfg(any(target_os = "linux", target_os = "dragonfly", target_os = "freebsd", target_os = "netbsd"))]
    {
        if cpal::available_hosts().contains(&cpal::HostId::PulseAudio) {
            if let Ok(h) = cpal::host_from_id(cpal::HostId::PulseAudio) {
                // a sound server that answers: use it
                if h.default_input_device().is_some() || h.input_devices().is_ok_and(|mut d| d.next().is_some()) {
                    return h;
                }
            }
        }
    }
    cpal::default_host()
}

fn device_name(d: &cpal::Device) -> String {
    d.description()
        .map(|x| x.name().to_string())
        .or_else(|_| d.id().map(|i| i.to_string()))
        .unwrap_or_else(|_| "unknown".into())
}

fn device_id(d: &cpal::Device) -> Option<String> {
    d.id().ok().map(|i| i.to_string())
}

/// Inputs that are not microphones: what the speakers play ("Monitor of …"), ALSA's null device.
fn is_mic(id: &str, name: &str) -> bool {
    !(id.ends_with(".monitor") || name.starts_with("Monitor of ") || id == "alsa:null" || name.starts_with("Discard all samples"))
}

/// The input devices (microphones), and the id of the system default one.
pub fn input_devices() -> (Option<String>, Vec<MicInfo>) {
    let host = host();
    let default = host.default_input_device().and_then(|d| device_id(&d));
    let mut out: Vec<MicInfo> = Vec::new();
    if let Ok(devs) = host.input_devices() {
        for d in devs {
            let (Some(id), name) = (device_id(&d), device_name(&d)) else { continue };
            // raw ALSA lists one card under many names (hw:, plughw:, dsnoop:, ...): the first of each name is enough
            if is_mic(&id, &name) && !out.iter().any(|m| m.id == id || m.name == name) {
                out.push(MicInfo { id, name });
            }
        }
    }
    (default, out)
}

fn mono<T>(data: &[T], ch: usize) -> Vec<f32>
where
    T: Sample,
    f32: FromSample<T>,
{
    if ch <= 1 {
        return data.iter().map(|s| f32::from_sample(*s)).collect();
    }
    data.chunks_exact(ch)
        .map(|f| f.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / ch as f32)
        .collect()
}

/// Open the input with this id (None: the system default; an id that is not there: the default, with `fallback`
/// saying so) and start it: `on_audio` gets mono samples at `Mic::rate`, `on_error` hears of a lost device.
pub fn open(
    id: Option<&str>,
    on_audio: impl FnMut(Vec<f32>) + Send + 'static,
    on_error: impl FnMut(String) + Send + 'static,
) -> Result<Mic, String> {
    if let Ok(path) = std::env::var("TAMIL_V2T_FAKE_MIC") {
        return fake(&path, on_audio);
    }
    let host = host();
    let mut fallback = None;
    let mut device = None;
    if let Some(id) = id {
        device = id.parse::<cpal::DeviceId>().ok().and_then(|i| host.device_by_id(&i));
        if device.is_none() {
            // settings from before ids were saved held the name
            device = host.input_devices().ok().and_then(|mut ds| ds.find(|d| device_name(d) == id));
        }
        if device.is_none() {
            fallback = Some("The selected microphone is not connected; using the system default.".to_string());
        }
    }
    let device = match device.or_else(|| host.default_input_device()) {
        Some(d) => d,
        None => return Err("No microphone found. Connect one and open the microphone list again.".into()),
    };
    let dname = device_name(&device);
    let fail = |e: &dyn std::fmt::Display| format!("Microphone \"{dname}\" cannot be opened: {e}");
    let mut config = device.default_input_config().map_err(|e| fail(&e))?;
    // f32 straight from the device when it offers it at the same rate and channels
    if config.sample_format() != SampleFormat::F32 {
        if let Ok(cs) = device.supported_input_configs() {
            let (ch, rate) = (config.channels(), config.sample_rate());
            let found = cs
                .filter(|c| c.sample_format() == SampleFormat::F32 && c.channels() == ch)
                .find(|c| c.min_sample_rate() <= rate && rate <= c.max_sample_rate());
            if let Some(c) = found {
                config = c.with_sample_rate(rate);
            }
        }
    }
    let ch = config.channels() as usize;
    let rate = config.sample_rate();
    let format = config.sample_format();
    let on_error = std::sync::Mutex::new(on_error);
    let err = move |e: cpal::Error| {
        if let Ok(mut f) = on_error.lock() {
            f(e.to_string());
        }
    };
    let mut cb = on_audio;
    let cfg: cpal::StreamConfig = config.into();
    macro_rules! build {
        ($t:ty) => {
            device.build_input_stream(cfg, move |d: &[$t], _: &_| cb(mono(d, ch)), err, None)
        };
    }
    let stream = match format {
        SampleFormat::F32 => build!(f32),
        SampleFormat::F64 => build!(f64),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I24 => build!(cpal::I24),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I64 => build!(i64),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U24 => build!(cpal::U24),
        SampleFormat::U32 => build!(u32),
        SampleFormat::U64 => build!(u64),
        SampleFormat::U8 => build!(u8),
        SampleFormat::I8 => build!(i8),
        f => return Err(fail(&format!("unsupported sample format {f}"))),
    }
    .map_err(|e| fail(&e))?;
    stream.play().map_err(|e| fail(&e))?;
    Ok(Mic { _stream: Some(stream), _stop: None, rate, name: dname, fallback })
}

/// Testing without speaking: an audio file played as a 48 kHz microphone, in real time (TAMIL_V2T_FAKE_MIC=file).
fn fake(path: &str, mut on_audio: impl FnMut(Vec<f32>) + Send + 'static) -> Result<Mic, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let x16 = crate::decode::decode_16k_mono(std::path::Path::new(path))?;
    let x = crate::resample::resample_all(&x16, 16_000, 48_000);
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let st = stop.clone();
    std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        let step = 480; // 10 ms
        let mut i = 0;
        // the file, then silence until stopped
        while !st.load(Ordering::Relaxed) {
            let c: Vec<f32> = if i < x.len() { x[i..(i + step).min(x.len())].to_vec() } else { vec![0.0; step] };
            i += step;
            on_audio(c);
            let due = std::time::Duration::from_secs_f64(i as f64 / 48_000.0);
            if let Some(d) = due.checked_sub(t0.elapsed()) {
                std::thread::sleep(d);
            }
        }
    });
    Ok(Mic { _stream: None, _stop: Some(stop), rate: 48_000, name: format!("test file {path}"), fallback: None })
}

impl Drop for Mic {
    fn drop(&mut self) {
        if let Some(s) = &self._stop {
            s.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Audio being played (from a recording or file); it stops when dropped.
pub struct Player {
    _stream: cpal::Stream,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// When the first sample is heard (set once the output starts); with `secs`, where playback is.
    pub start: std::sync::Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    pub secs: f32,
    /// What the output plays, as "i24, 48000 Hz, 2 channels".
    pub format: String,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Play 16 kHz mono samples on the default output; `on_done` runs once they have all been heard.
///
/// The sound server may take the whole clip into its buffer at once, long before it is heard, so the end is timed by
/// the clock from the moment the output starts (plus the latency it reports), not by the samples taken.
pub fn play(x16: &[f32], on_done: impl FnOnce() + Send + 'static) -> Result<Player, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let host = host();
    // testing: TAMIL_V2T_SPEAKER=name plays on that output (for example a null sink) instead of the default
    let chosen = std::env::var("TAMIL_V2T_SPEAKER").ok().and_then(|want| {
        host.output_devices().ok()?.find(|d| device_name(d).contains(&want) || device_id(d).is_some_and(|i| i.contains(&want)))
    });
    let device = chosen.or_else(|| host.default_output_device()).ok_or("No speakers or headphones found.")?;
    let mut config = device.default_output_config().map_err(|e| e.to_string())?;
    // f32 when the output offers it at the same rate and channels (as for microphones)
    if config.sample_format() != SampleFormat::F32 {
        if let Ok(cs) = device.supported_output_configs() {
            let (ch, rate) = (config.channels(), config.sample_rate());
            let found = cs
                .filter(|c| c.sample_format() == SampleFormat::F32 && c.channels() == ch)
                .find(|c| c.min_sample_rate() <= rate && rate <= c.max_sample_rate());
            if let Some(c) = found {
                config = c.with_sample_rate(rate);
            }
        }
    }
    let ch = config.channels() as usize;
    let rate = config.sample_rate();
    let secs = x16.len() as f32 / 16_000.0;
    let x = crate::resample::resample_all(x16, 16_000, rate);
    let format = config.sample_format();
    let desc = format!("{format}, {rate} Hz, {ch} channels");
    let cfg: cpal::StreamConfig = config.into();
    let start: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let mut i = 0usize;
    let mut next = move || -> f32 {
        let v = x.get(i).copied().unwrap_or(0.0);
        i += 1;
        v
    };
    let started = start.clone();
    // the first callback: the clip starts to be heard after the latency the output reports
    let mark = move |info: &cpal::OutputCallbackInfo| {
        let mut s = started.lock().unwrap_or_else(|e| e.into_inner());
        if s.is_none() {
            let ts = info.timestamp();
            let lat = ts.playback.duration_since(ts.callback).min(Duration::from_millis(500));
            *s = Some(Instant::now() + lat);
        }
    };
    macro_rules! build {
        ($t:ty) => {
            device.build_output_stream(
                cfg,
                move |d: &mut [$t], info: &cpal::OutputCallbackInfo| {
                    mark(info);
                    for f in d.chunks_mut(ch) {
                        let v = <$t>::from_sample(next());
                        f.fill(v);
                    }
                },
                |_| {},
                None,
            )
        };
    }
    let stream = match format {
        SampleFormat::F32 => build!(f32),
        SampleFormat::F64 => build!(f64),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I24 => build!(cpal::I24),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I64 => build!(i64),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U24 => build!(cpal::U24),
        SampleFormat::U32 => build!(u32),
        SampleFormat::U64 => build!(u64),
        SampleFormat::U8 => build!(u8),
        SampleFormat::I8 => build!(i8),
        f => return Err(format!("The speakers use a sample format the app cannot play ({f}).")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    // the end: the clip's length after it started to be heard (or, if the output never starts, give up after 3 s)
    let (st, sp) = (start.clone(), stop.clone());
    let opened = Instant::now();
    std::thread::Builder::new()
        .name("play-timer".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(20));
                if sp.load(Ordering::Relaxed) {
                    return;
                }
                let begun = *st.lock().unwrap_or_else(|e| e.into_inner());
                let over = match begun {
                    Some(t) => Instant::now() >= t + Duration::from_secs_f32(secs) + Duration::from_millis(120),
                    None => opened.elapsed() > Duration::from_secs(3),
                };
                if over {
                    on_done();
                    return;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Player { _stream: stream, stop, start, secs, format: desc })
}
