//! Ce que Quill retient d'une fois sur l'autre, dans un petit fichier « clé=valeur ».

use crate::document::write_atomic;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub const DEFAULT_SIZE: f32 = 20.0;
pub const SIZES: std::ops::RangeInclusive<f32> = 12.0..=40.0;

#[derive(Debug, PartialEq)]
pub struct Settings {
    /// `None` : suivre le thème du système.
    pub dark: Option<bool>,
    pub size: f32,
    /// Dernier fichier ouvert ; `None` pour le brouillon.
    pub last: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { dark: None, size: DEFAULT_SIZE, last: None }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        for line in fs::read_to_string(path).unwrap_or_default().lines() {
            match line.split_once('=') {
                Some(("sombre", v)) => s.dark = v.parse().ok(),
                Some(("taille", v)) => {
                    if let Some(n) = v.parse().ok().filter(|n| SIZES.contains(n)) {
                        s.size = n;
                    }
                }
                Some(("fichier", v)) => s.last = Some(v.into()),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut out = format!("taille={}\n", self.size);
        if let Some(dark) = self.dark {
            out += &format!("sombre={dark}\n");
        }
        if let Some(last) = self.last.as_ref().and_then(|p| p.to_str()) {
            out += &format!("fichier={last}\n");
        }
        write_atomic(path, &out)
    }
}

/// Dossier des réglages et du brouillon.
pub fn data_dir() -> PathBuf {
    let base = base_dir();
    let dir = base.join("Quill");
    // L'application s'appelait Plume : on reprend ses brouillons et ses réglages.
    let old = base.join("Plume");
    if !dir.exists() && old.is_dir() && fs::rename(&old, &dir).is_err() {
        return old;
    }
    dir
}

/// Dossier où les nouveaux textes deviennent des fichiers.
pub fn texts_dir() -> Option<PathBuf> {
    let documents = dirs::document_dir().or_else(|| Some(dirs::home_dir()?.join("Documents")))?;
    Some(documents.join("Quill"))
}

fn base_dir() -> PathBuf {
    let var = |name| env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    }
    .unwrap_or_else(env::temp_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bad_values() {
        let p = env::temp_dir().join(format!("quill-settings-{}", std::process::id()));
        let s = Settings { dark: Some(true), size: 24.0, last: Some("/a=b/été.txt".into()) };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        fs::write(&p, "taille=900\nsombre=peut-être\n???").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
        fs::remove_file(&p).unwrap();
    }
}
