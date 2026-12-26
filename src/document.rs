//! Le texte en cours et sa sauvegarde sur le disque, sans rien d'affichage.

use crate::rich_text::RichText;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug)]
pub enum SaveError {
    /// Le fichier a changé sur le disque depuis notre dernière lecture ou écriture.
    Conflict,
    Io(io::Error),
}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Date et taille d'un fichier : de quoi repérer une modification extérieure.
type Stamp = Option<(SystemTime, u64)>;

pub struct Document {
    pub text: RichText,
    pub dirty: bool,
    path: PathBuf,
    is_draft: bool,
    crlf: bool,
    stamp: Stamp,
}

impl Document {
    /// Ouvre un fichier texte UTF-8. Tout autre contenu est refusé, pour ne pas l'abîmer.
    pub fn open(path: &Path) -> io::Result<Self> {
        // Chemin réel : l'écriture par renommage ne doit pas remplacer un lien.
        let path = fs::canonicalize(path)?;
        let stamp = stamp(&path);
        let raw = fs::read_to_string(&path)?;
        let crlf = raw.contains("\r\n");
        Ok(Self {
            text: RichText::parse(&if crlf { raw.replace("\r\n", "\n") } else { raw }),
            dirty: false,
            path,
            is_draft: false,
            crlf,
            stamp,
        })
    }

    /// Le brouillon : le texte qui n'a pas encore de nom. Repris là où il en était.
    pub fn draft(path: &Path) -> io::Result<Self> {
        match Self::open(path) {
            Ok(doc) => Ok(Self { is_draft: true, ..doc }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self {
                text: RichText::default(),
                dirty: false,
                path: path.to_owned(),
                is_draft: true,
                crlf: false,
                stamp: None,
            }),
            Err(e) => Err(e),
        }
    }

    pub fn is_draft(&self) -> bool {
        self.is_draft
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn title(&self) -> String {
        match self.path.file_name() {
            Some(name) if !self.is_draft => name.to_string_lossy().into_owned(),
            _ => "Brouillon".to_owned(),
        }
    }

    /// Vrai si personne d'autre n'a touché au fichier depuis notre dernier passage.
    pub fn is_ours_on_disk(&self) -> bool {
        self.stamp.is_some() && stamp(&self.path) == self.stamp
    }

    /// Enregistre, sauf si le fichier a été modifié ailleurs entre-temps.
    pub fn save(&mut self) -> Result<(), SaveError> {
        let on_disk = stamp(&self.path);
        if on_disk.is_some() && on_disk != self.stamp {
            return Err(SaveError::Conflict);
        }
        Ok(self.overwrite()?)
    }

    /// Enregistre quoi qu'il y ait sur le disque.
    pub fn overwrite(&mut self) -> io::Result<()> {
        write_atomic(&self.path, &self.encoded())?;
        self.stamp = stamp(&self.path);
        self.dirty = false;
        Ok(())
    }

    /// Enregistre sous un autre nom et continue dans ce nouveau fichier.
    pub fn save_as(&mut self, path: &Path) -> io::Result<()> {
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        write_atomic(&path, &self.encoded())?;
        self.stamp = stamp(&path);
        self.path = path;
        self.is_draft = false;
        self.dirty = false;
        Ok(())
    }

    fn encoded(&self) -> String {
        let text = self.text.serialize();
        if self.crlf { text.replace('\n', "\r\n") } else { text }
    }
}

/// Réserve dans `dir` le premier « Texte N.txt » libre, sans jamais en écraser un.
pub fn new_auto_file(dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    for n in 1.. {
        let path = dir.join(format!("Texte {n}.txt"));
        match fs::File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Ce fichier porte-t-il encore le nom donné par `new_auto_file` ?
pub fn is_auto_file(path: &Path, dir: &Path) -> bool {
    let in_dir = fs::canonicalize(dir).is_ok_and(|dir| path.parent() == Some(&dir));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let number = name.strip_prefix("Texte ").and_then(|n| n.strip_suffix(".txt"));
    in_dir && number.is_some_and(|n| n.parse::<u32>().is_ok())
}

/// Nom de fichier tiré de la première ligne du texte.
pub fn suggested_name(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Sans titre");
    let clean: String = line
        .chars()
        .map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c })
        .take(50)
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let name = words.join(" ");
    let name = name.trim_matches(['.', ' ']);
    format!("{}.txt", if name.is_empty() { "Sans titre" } else { name })
}

fn stamp(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Écrit à côté puis renomme : une coupure ne laisse jamais un fichier à moitié écrit.
pub fn write_atomic(path: &Path, content: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Compte les mots ; la ponctuation isolée (« ! ? : ») n'en est pas un.
pub fn count_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("quill-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn words_in_french() {
        assert_eq!(count_words(""), 0);
        assert_eq!(count_words("« Bonjour ! » dit-elle,\n\nl'été : 3 fois ?"), 5);
    }

    #[test]
    fn keeps_windows_line_endings() {
        let p = dir("crlf").join("a.txt");
        fs::write(&p, "un\r\ndeux\r\n").unwrap();
        let mut d = Document::open(&p).unwrap();
        assert_eq!(d.text.text(), "un\ndeux\n");
        d.text = RichText::parse("un\ndeux\nété\n");
        d.save().unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "un\r\ndeux\r\nété\r\n");
        assert_eq!(fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn never_overwrites_an_outside_change() {
        let p = dir("conflict").join("a.txt");
        fs::write(&p, "a").unwrap();
        let mut d = Document::open(&p).unwrap();
        d.text = RichText::parse("à moi");
        fs::write(&p, "changé ailleurs").unwrap();
        assert!(matches!(d.save(), Err(SaveError::Conflict)));
        assert_eq!(fs::read_to_string(&p).unwrap(), "changé ailleurs");
        d.overwrite().unwrap();
        d.save().unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "à moi");
    }

    #[test]
    fn refuses_non_utf8() {
        let p = dir("latin1").join("a.txt");
        fs::write(&p, [b'e', 0xE9, b'e']).unwrap();
        assert!(Document::open(&p).is_err());
    }

    #[test]
    fn draft_survives_then_takes_a_name() {
        let base = dir("draft");
        let draft = base.join("sous/brouillon.txt");
        let mut d = Document::draft(&draft).unwrap();
        d.text = RichText::parse("**idée**");
        d.save().unwrap();
        let mut d = Document::draft(&draft).unwrap();
        assert_eq!((d.text.serialize().as_str(), d.is_draft()), ("**idée**", true));
        d.save_as(&base.join("roman.txt")).unwrap();
        assert_eq!((d.title().as_str(), d.is_draft()), ("roman.txt", false));
    }

    #[test]
    fn auto_files_never_replace_anything() {
        let d = dir("auto").join("Quill");
        let first = new_auto_file(&d).unwrap();
        fs::write(&first, "à garder").unwrap();
        let second = new_auto_file(&d).unwrap();
        assert!(second.ends_with("Texte 2.txt"));
        assert_eq!(fs::read_to_string(&first).unwrap(), "à garder");
        let real = |p: &Path| fs::canonicalize(p).unwrap();
        assert!(is_auto_file(&real(&second), &d));
        fs::write(d.join("roman.txt"), "").unwrap();
        assert!(!is_auto_file(&real(&d.join("roman.txt")), &d));
        assert!(!is_auto_file(&real(&second), d.parent().unwrap()));
    }

    #[test]
    fn names_come_from_the_first_line() {
        assert_eq!(suggested_name("\n  Chapitre 1 : l'été ?\nsuite"), "Chapitre 1 l'été.txt");
        assert_eq!(suggested_name("..."), "Sans titre.txt");
        assert_eq!(suggested_name(""), "Sans titre.txt");
    }
}
