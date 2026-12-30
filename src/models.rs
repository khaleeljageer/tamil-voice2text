//! Where the model files are, and loading them (plain or .gz). With the `embed-models` feature (the default) they are
//! also in the executable: a models folder is then optional, and any file it lacks comes from the executable.

use std::borrow::Cow;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULT_MODEL: &str = "ta-te-kn-ml";

/// The built-in files: (name, bytes).
#[cfg(feature = "embed-models")]
static BUILT_IN: &[(&str, &[u8])] = &[
    ("ta-te-kn-ml.tzf", include_bytes!("../models/ta-te-kn-ml.tzf")),
    ("silero_vad.onnx", include_bytes!("../models/silero_vad.onnx")),
    ("tinylid.bin", include_bytes!("../models/tinylid.bin")),
    ("tinypar.tpar", include_bytes!("../models/tinypar.tpar")),
];
#[cfg(not(feature = "embed-models"))]
static BUILT_IN: &[(&str, &[u8])] = &[];

// A clone without Git LFS has ~130-byte pointer files in place of the models: stop the build instead of shipping them.
const _: () = {
    let mut i = 0;
    while i < BUILT_IN.len() {
        assert!(BUILT_IN[i].1.len() > 1024, "a file in models/ is only a Git LFS pointer: run `git lfs pull`");
        i += 1;
    }
};

fn built_in(name: &str) -> Option<&'static [u8]> {
    BUILT_IN.iter().find(|f| f.0 == name).map(|f| f.1)
}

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

/// Where to load from: the first folder with a recognizer and a voice detector (its own or built in), else
/// `Some(None)`, the built-in files alone. None: there are no models.
pub fn find(custom: Option<&Path>) -> Option<Option<PathBuf>> {
    let usable = |d: &PathBuf| has(d, "silero_vad.onnx") && !list_dir(d).is_empty();
    match search_dirs(custom).into_iter().find(usable) {
        Some(d) => Some(Some(d)),
        None => (!BUILT_IN.is_empty()).then_some(None),
    }
}

fn has(dir: &Path, name: &str) -> bool {
    find_file(dir, name).is_some() || built_in(name).is_some()
}

/// `name` or `name.gz` in `dir`.
fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let p = dir.join(name);
    if p.is_file() {
        return Some(p);
    }
    let gz = dir.join(format!("{name}.gz"));
    gz.is_file().then_some(gz)
}

/// Recognizers in `dir` and built in: their names without `.tzf` / `.tzf.gz`, sorted, the default first.
pub fn list_asr(dir: Option<&Path>) -> Vec<String> {
    let mut v = dir.map(list_dir).unwrap_or_default();
    v.extend(BUILT_IN.iter().filter_map(|f| f.0.strip_suffix(".tzf")).map(str::to_string));
    v.sort();
    v.dedup();
    if let Some(i) = v.iter().position(|n| n == DEFAULT_MODEL) {
        let d = v.remove(i);
        v.insert(0, d);
    }
    v
}

fn list_dir(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_suffix(".tzf.gz").or_else(|| n.strip_suffix(".tzf")).map(str::to_string)
        })
        .collect()
}

/// The bytes of a file, gunzipped if it ends in .gz.
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if path.extension().is_some_and(|e| e == "gz") {
        let mut out = Vec::with_capacity(raw.len() * 2);
        flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(out)
    } else {
        Ok(raw)
    }
}

/// The bytes of model file `name`: from `dir` if it is there, else the built-in one. None: neither has it.
fn get(dir: Option<&Path>, name: &str) -> Option<Result<Cow<'static, [u8]>, String>> {
    match dir.and_then(|d| find_file(d, name)) {
        Some(p) => Some(read(&p).map(Cow::Owned)),
        None => built_in(name).map(|b| Ok(Cow::Borrowed(b))),
    }
}

fn need(dir: Option<&Path>, name: &str) -> Result<Cow<'static, [u8]>, String> {
    get(dir, name).unwrap_or_else(|| match dir {
        Some(d) => Err(format!("{name} not found in {}", d.display())),
        None => Err(format!("{name} is not built into the app")),
    })
}

pub fn load_asr(dir: Option<&Path>, name: &str, para: bool) -> Result<tinyasr::Models, String> {
    let file = format!("{name}.tzf");
    let on_disk = |n: &str| dir.map(|d| d.join(n)).filter(|p| p.is_file());
    let mut m = if let (Some(asr), Some(vad)) = (on_disk(&file), on_disk("silero_vad.onnx")) {
        // streamed one tensor at a time: less peak memory
        tinyasr::Models::load_file(&asr, &vad).map_err(|e| format!("{}: {e}", asr.display()))?
    } else {
        let (a, v) = (need(dir, &file)?, need(dir, "silero_vad.onnx")?);
        tinyasr::Models::load(tinyasr::Files { asr: &a, vad: &v }).map_err(|e| format!("{file}: {e}"))?
    };
    if para {
        if let Some(b) = get(dir, "tinypar.tpar") {
            m.set_para(Some(&b?)).map_err(|e| format!("tinypar.tpar: {e}"))?;
        }
    }
    Ok(m)
}

pub fn load_lid(dir: Option<&Path>) -> Option<Result<tinyasr::lid::Model, String>> {
    let b = get(dir, "tinylid.bin")?;
    Some(b.and_then(|b| tinyasr::lid::Model::from_bytes(&b).map_err(|e| format!("tinylid.bin: {e}"))))
}

pub fn load_vad(dir: Option<&Path>) -> Result<tinyasr::Vad, String> {
    tinyasr::Vad::from_onnx(&need(dir, "silero_vad.onnx")?).map_err(|e| e.to_string())
}

#[cfg(all(test, feature = "embed-models"))]
mod tests {
    use super::*;

    #[test]
    fn built_in_models_load() {
        assert_eq!(list_asr(None), [DEFAULT_MODEL]);
        assert_eq!(load_asr(None, DEFAULT_MODEL, true).unwrap().langs(), ["ta", "te", "kn", "ml"]);
        assert!(load_lid(None).unwrap().is_ok());
        assert!(load_vad(None).is_ok());
    }

    #[test]
    fn folder_falls_back_to_built_in() {
        let none = Path::new("/nonexistent");
        assert_eq!(list_asr(Some(none)), [DEFAULT_MODEL]);
        assert!(load_vad(Some(none)).is_ok());
        assert!(load_asr(Some(none), "other", false).is_err());
    }
}
