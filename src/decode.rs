//! Audio files (wav, mp3, flac, ogg/vorbis, m4a/aac, mkv/webm) to mono 16 kHz f32, fully offline (symphonia).

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub fn decode_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("unsupported audio file: {e}"))?;
    let track = format.default_track(TrackType::Audio).ok_or("no audio track in the file")?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("no audio codec parameters")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| format!("unsupported codec: {e}"))?;

    // resampled to 16 kHz as it is decoded: a long recording never sits in memory at its own rate
    let mut out: Vec<f32> = Vec::new();
    let mut rs: Option<(u32, crate::resample::Resampler)> = None;
    let mut inter: Vec<f32> = Vec::new();
    let mut mono: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::IoError(_)) => break,
            Err(e) => return Err(format!("reading the file: {e}")),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                let ch = buf.spec().channels().count().max(1);
                let rate = buf.spec().rate();
                inter.resize(buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut inter);
                mono.clear();
                mono.extend(inter.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
                if rs.as_ref().is_none_or(|(r, _)| *r != rate) {
                    rs = Some((rate, crate::resample::Resampler::new(rate, tinyasr::SAMPLE_RATE)));
                }
                out.extend(rs.as_mut().unwrap().1.process(&mono));
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("decoding the file: {e}")),
        }
    }
    // the last samples: push the filter's tail out with silence
    if let Some((rate, mut r)) = rs {
        out.extend(r.process(&vec![0.0; rate as usize / 100]));
    }
    if out.is_empty() {
        return Err("the file has no audio".into());
    }
    Ok(out)
}
