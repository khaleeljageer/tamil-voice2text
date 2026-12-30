//! Fonts installed on this computer that can show the text: those with Tamil, Telugu, Kannada or Malayalam letters.
//! The chosen one is used for the text only; the interface keeps the bundled Anek.

use std::collections::BTreeMap;

/// A letter of each script: Tamil, Telugu, Kannada, Malayalam (the order of [`SCRIPTS`]).
const PROBE: [char; 4] = ['த', 'త', 'ತ', 'ത'];
pub const SCRIPTS: [&str; 4] = ["ta", "te", "kn", "ml"];

/// An installed font family and the scripts it has.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub family: &'static str,
    pub scripts: [bool; 4],
}

/// The installed families with letters of at least one script, by name. Reads every font file: run it off the UI
/// thread.
pub fn installed() -> Vec<Installed> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut found: BTreeMap<String, [bool; 4]> = BTreeMap::new();
    for face in db.faces() {
        let Some((family, _)) = face.families.first() else { continue };
        if family.starts_with("Anek") {
            continue; // bundled already: "Anek (built in)"
        }
        let has = db
            .with_face_data(face.id, |data, index| {
                ttf_parser::Face::parse(data, index).ok().map(|f| PROBE.map(|c| f.glyph_index(c).is_some()))
            })
            .flatten()
            .unwrap_or_default();
        if has.iter().any(|&b| b) {
            let e = found.entry(family.clone()).or_default();
            for (a, b) in e.iter_mut().zip(has) {
                *a |= b;
            }
        }
    }
    found
        .into_iter()
        .map(|(family, scripts)| Installed { family: leak(family), scripts })
        .collect()
}

/// A family name for the text widgets, which keep font names as `&'static str`. Few names are made: at start-up and
/// when the user picks a font.
pub fn leak(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}
