//! Orthographe et grammaire françaises, avec Grammaria (les règles de LanguageTool en Rust).
//! Tout se passe sur l'ordinateur : aucun texte n'est envoyé où que ce soit.

use crate::checker::{Engine, Fault};
use grammaria::api::{Match, plain_message};
use std::io::{self, BufRead, BufReader, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::{env, fs};

static DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/francais.bin"));

/// Charge le correcteur. `None` : Quill s'en passera.
pub fn load() -> Option<Engine> {
    let dir = env::temp_dir().join(format!("quill-correcteur-{}", std::process::id()));
    // Grammaria ne sait lire que des fichiers : on les pose le temps du chargement.
    let engine = unpack(&dir).and_then(|()| grammaria::api::Engine::load(&dir));
    let _ = fs::remove_dir_all(&dir);
    let engine = engine.ok()?;
    Some(Box::new(move |paragraph| {
        // Une erreur interne sur un paragraphe ne doit pas arrêter tout le correcteur.
        let found = catch_unwind(AssertUnwindSafe(|| engine.check(paragraph, false)));
        found.unwrap_or_default().into_iter().filter_map(|m| fault(paragraph, m)).collect()
    }))
}

fn unpack(dir: &Path) -> io::Result<()> {
    let mut data = BufReader::new(flate2::read::DeflateDecoder::new(DATA));
    let mut header = String::new();
    while data.read_line(&mut header)? > 0 {
        let (name, size) = header.trim_end().split_once('\t').ok_or(io::ErrorKind::InvalidData)?;
        let size = size.parse().map_err(|_| io::ErrorKind::InvalidData)?;
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap_or(dir))?;
        io::copy(&mut data.by_ref().take(size), &mut fs::File::create(path)?)?;
        header.clear();
    }
    Ok(())
}

/// Garde les fautes de langue ; les remarques de typographie (espaces, tirets, majuscule en
/// début de titre…) et les virgules discutables gêneraient l'écriture.
fn fault(paragraph: &str, m: Match) -> Option<Fault> {
    if m.issue_type == "typographical"
        || m.category_id == "CAT_TYPOGRAPHIE"
        || m.category_id.starts_with("PONCTUATION")
    {
        return None;
    }
    let before = paragraph.get(..m.offset)?.chars().count();
    let wrong = paragraph.get(m.offset..m.offset + m.length)?;
    if wrong.trim().is_empty() {
        return None;
    }
    let misspelt = m.issue_type == "misspelling";
    Some(Fault {
        range: before..before + wrong.chars().count(),
        message: if misspelt {
            "Ce mot n'est pas dans le dictionnaire.".to_owned()
        } else {
            // Literata n'a pas ces lettres en exposant : « 3ᵉ », « 1ʳᵉ ».
            plain_message(&m.message).replace('ᵉ', "e").replace('ʳ', "r")
        },
        suggestions: m.suggestions,
        unknown_word: misspelt && !wrong.contains(char::is_whitespace),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_spelling_and_grammar_faults_only() {
        let engine = load().expect("correcteur");
        let found = |text: &str| -> Vec<(String, Option<String>)> {
            let word = |f: &Fault| text.chars().skip(f.range.start).take(f.range.len()).collect();
            engine(text).iter().map(|f| (word(f), f.suggestions.first().cloned())).collect()
        };
        let pair = |wrong: &str, right: &str| (wrong.to_owned(), Some(right.to_owned()));
        assert_eq!(found("Été : un gatau."), [pair("gatau", "gâteau")]);
        assert_eq!(found("Les enfants mange."), [pair("mange", "mangent")]);
        assert_eq!(found("j'ai manger hier"), [pair("manger", "mangé")]);
        for text in [
            "chapitre premier",
            "— Où vas-tu ? demanda Élise. \"Nulle part\"  dit-il...",
            "Quand le jour se leva, la vallée était noyée dans la brume, et personne n'osait parler.",
            "🙂",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }
}
