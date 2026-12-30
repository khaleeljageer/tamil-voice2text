//! Where the model files are, and loading them (plain or .gz).

use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULT_MODEL: &str = "ta-te-kn-ml";

/// Model folders, in the order they are searched: the folder the user chose (`custom`), $TAMIL_V2T_MODELS, `models/`
/// next to the executable (and two levels up, for `target/release`), `models/` in the working directory, then the user
/// data folder.
pub fn search_dirs(custom: Option<&Path>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(c) = custom {
        v.push(c.to_path_buf());
    }
    if let Ok(p) = std::env::var("TAMIL_V2T_MODELS") {
        v.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.join("models"));
            if let Some(up) = d.parent().and_then(|p| p.parent()) {
                v.push(up.join("models"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        v.push(cwd.join("models"));
    }
    if let Some(d) = dirs::data_dir() {
        v.push(d.join("tamil-voice2text").join("models"));
    }
    let mut seen = Vec::new();
    v.retain(|p| {
        let k = p.canonicalize().unwrap_or(p.clone());
        if seen.contains(&k) { false } else { seen.push(k); true }
    });
    v
}

/// The first folder that has silero_vad.onnx and at least one recognizer.
pub fn find_dir(custom: Option<&Path>) -> Option<PathBuf> {
    search_dirs(custom).into_iter().find(|d| find_file(d, "silero_vad.onnx").is_some() && !list_asr(d).is_empty())
}

/// `name` or `name.gz` in `dir`.
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let p = dir.join(name);
    if p.is_file() {
        return Some(p);
    }
    let gz = dir.join(format!("{name}.gz"));
    gz.is_file().then_some(gz)
}

/// Recognizers in `dir`: their names without `.tzf` / `.tzf.gz`, sorted, the default first.
pub fn list_asr(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_suffix(".tzf.gz").or_else(|| n.strip_suffix(".tzf")).map(str::to_string)
        })
        .collect();
    v.sort();
    v.dedup();
    if let Some(i) = v.iter().position(|n| n == DEFAULT_MODEL) {
        let d = v.remove(i);
        v.insert(0, d);
    }
    v
}

/// The bytes of a file, gunzipped if it ends in .gz.
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if path.extension().is_some_and(|e| e == "gz") {
        let mut out = Vec::with_capacity(raw.len() * 2);
        flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(out)
    } else {
        Ok(raw)
    }
}

pub fn load_asr(dir: &Path, name: &str, para: bool) -> Result<tinyasr::Models, String> {
    let asr = find_file(dir, &format!("{name}.tzf")).ok_or_else(|| format!("model {name}.tzf not found in {}", dir.display()))?;
    let vad = find_file(dir, "silero_vad.onnx").ok_or_else(|| format!("silero_vad.onnx not found in {}", dir.display()))?;
    let mut m = if asr.extension().is_some_and(|e| e == "tzf") && vad.extension().is_some_and(|e| e == "onnx") {
        // streamed one tensor at a time: less peak memory
        tinyasr::Models::load_file(&asr, &vad).map_err(|e| format!("{}: {e}", asr.display()))?
    } else {
        let (a, v) = (read(&asr)?, read(&vad)?);
        tinyasr::Models::load(tinyasr::Files { asr: &a, vad: &v }).map_err(|e| format!("{}: {e}", asr.display()))?
    };
    if para {
        if let Some(p) = find_file(dir, "tinypar.tpar") {
            m.set_para(Some(&read(&p)?)).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(m)
}

pub fn load_lid(dir: &Path) -> Option<Result<tinyasr::lid::Model, String>> {
    let p = find_file(dir, "tinylid.bin")?;
    Some(read(&p).and_then(|b| tinyasr::lid::Model::from_bytes(&b).map_err(|e| format!("{}: {e}", p.display()))))
}

pub fn load_vad(dir: &Path) -> Result<tinyasr::Vad, String> {
    let p = find_file(dir, "silero_vad.onnx").ok_or("silero_vad.onnx not found")?;
    tinyasr::Vad::from_onnx(&read(&p)?).map_err(|e| e.to_string())
}

