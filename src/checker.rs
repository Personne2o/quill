//! Le correcteur : relit les paragraphes en arrière-plan et suit les fautes pendant la frappe.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// On relit après cette pause dans la frappe, pour ne pas souligner un mot inachevé.
const PAUSE: Duration = Duration::from_millis(600);

#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// En caractères, dans le paragraphe relu ou dans le texte entier.
    pub range: Range<usize>,
    pub message: String,
    pub suggestions: Vec<String>,
    /// Mot inconnu : on peut proposer de l'ajouter au dictionnaire.
    pub unknown_word: bool,
}

/// Relit un paragraphe.
pub type Engine = Box<dyn Fn(&str) -> Vec<Fault>>;

pub struct Checker {
    jobs: Sender<Vec<String>>,
    results: Receiver<(String, Vec<Fault>)>,
    known: HashMap<String, Vec<Fault>>,
    words: HashSet<String>,
    text: String,
    faults: Vec<Fault>,
    changed: Option<Instant>,
}

impl Checker {
    /// `load` peut être lent : il s'exécute dans le fil du correcteur, qui appelle `wake`
    /// à chaque paragraphe relu.
    pub fn new(
        words: HashSet<String>,
        load: impl FnOnce() -> Option<Engine> + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (jobs, inbox) = channel::<Vec<String>>();
        let (outbox, results) = channel();
        std::thread::spawn(move || {
            let Some(engine) = load() else { return };
            let mut queue: Vec<String> = Vec::new();
            loop {
                // Seule la dernière demande compte : elle reprend tout ce qui reste à lire.
                if let Some(newest) = inbox.try_iter().last() {
                    queue = newest;
                }
                let Some(paragraph) = queue.pop() else {
                    match inbox.recv() {
                        Ok(job) => queue = job,
                        Err(_) => return,
                    }
                    continue;
                };
                let faults = engine(&paragraph);
                if outbox.send((paragraph, faults)).is_err() {
                    return;
                }
                wake();
            }
        });
        Self {
            jobs,
            results,
            known: HashMap::new(),
            words,
            text: String::new(),
            faults: Vec::new(),
            changed: None,
        }
    }

    pub fn faults(&self) -> &[Fault] {
        &self.faults
    }

    pub fn fault_at(&self, index: usize) -> Option<&Fault> {
        self.faults.iter().find(|f| f.range.start <= index && index <= f.range.end)
    }

    /// À appeler à chaque image. Rend le délai avant la prochaine relecture à prévoir.
    pub fn update(&mut self, text: &str) -> Option<Duration> {
        if self.text != text {
            shift(&mut self.faults, &self.text, text);
            self.text = text.to_owned();
            self.changed = Some(Instant::now());
        }
        let mut news = false;
        for (paragraph, faults) in self.results.try_iter() {
            self.known.insert(paragraph, faults);
            news = true;
        }
        let wait = self.changed.map(|at| PAUSE.saturating_sub(at.elapsed()));
        if wait == Some(Duration::ZERO) {
            self.changed = None;
            self.ask();
            news = true;
        }
        if news && self.changed.is_none() {
            self.refresh();
        }
        wait.filter(|w| !w.is_zero())
    }

    fn ask(&mut self) {
        let current: HashSet<&str> = self.text.split('\n').collect();
        self.known.retain(|paragraph, _| current.contains(paragraph.as_str()));
        let mut seen = HashSet::new();
        let mut todo: Vec<String> = self
            .text
            .split('\n')
            .filter(|p| !p.trim().is_empty() && !self.known.contains_key(*p) && seen.insert(*p))
            .map(str::to_owned)
            .collect();
        todo.reverse(); // le fil prend par la fin : on relit donc de haut en bas
        let _ = self.jobs.send(todo);
    }

    /// Remplace les fautes des paragraphes relus ; les autres gardent les leurs.
    fn refresh(&mut self) {
        let mut new = Vec::new();
        let mut start = 0;
        for paragraph in self.text.split('\n') {
            let end = start + paragraph.chars().count();
            match self.known.get(paragraph) {
                Some(faults) => new.extend(
                    faults
                        .iter()
                        .filter(|f| !(f.unknown_word && self.is_word(paragraph, &f.range)))
                        .map(|f| Fault {
                            range: f.range.start + start..f.range.end + start,
                            ..f.clone()
                        }),
                ),
                None => {
                    let inside = |f: &&Fault| start <= f.range.start && f.range.end <= end;
                    new.extend(self.faults.iter().filter(inside).cloned());
                }
            }
            start = end + 1;
        }
        self.faults = new;
    }

    fn is_word(&self, paragraph: &str, range: &Range<usize>) -> bool {
        let word: String = paragraph.chars().skip(range.start).take(range.len()).collect();
        self.words.contains(&word.to_lowercase())
    }

    /// Accepte désormais ce mot. Rend le dictionnaire complet, un mot par ligne.
    pub fn learn(&mut self, word: &str) -> String {
        self.words.insert(word.to_lowercase());
        self.refresh();
        let mut words: Vec<&str> = self.words.iter().map(String::as_str).collect();
        words.sort_unstable();
        words.join("\n") + "\n"
    }
}

/// Déplace les fautes avec le texte, et oublie celles que la modification touche.
fn shift(faults: &mut Vec<Fault>, old: &str, new: &str) {
    if faults.is_empty() {
        return;
    }
    let (old_len, new_len) = (old.chars().count(), new.chars().count());
    let shortest = old_len.min(new_len);
    let same = |(a, b): &(char, char)| a == b;
    let before = old.chars().zip(new.chars()).take_while(same).count();
    let after = old.chars().rev().zip(new.chars().rev()).take(shortest - before);
    let changed_end = old_len - after.take_while(same).count();
    faults.retain_mut(|f| {
        if f.range.start > changed_end || (f.range.start == changed_end && changed_end > before) {
            f.range = f.range.start + new_len - old_len..f.range.end + new_len - old_len;
            true
        } else {
            f.range.end < before
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(range: Range<usize>) -> Fault {
        Fault { range, message: String::new(), suggestions: vec![], unknown_word: true }
    }

    /// Signale chaque « xx ».
    fn checker(words: &[&str]) -> Checker {
        let engine: fn() -> Option<Engine> = || {
            Some(Box::new(|p: &str| {
                let at = |byte: usize| p[..byte].chars().count();
                p.match_indices("xx").map(|(i, _)| fault(at(i)..at(i) + 2)).collect()
            }))
        };
        Checker::new(words.iter().map(|w| w.to_string()).collect(), engine, || {})
    }

    fn settle(c: &mut Checker, text: &str) -> Vec<Range<usize>> {
        c.update(text);
        std::thread::sleep(PAUSE);
        for _ in 0..20 {
            c.update(text);
            std::thread::sleep(Duration::from_millis(5));
        }
        c.faults().iter().map(|f| f.range.clone()).collect()
    }

    #[test]
    fn faults_follow_the_text() {
        let mut c = checker(&[]);
        assert_eq!(settle(&mut c, "été xx\n\nxx"), [4..6, 8..10]);
        c.update("un été xx\n\nxx");
        assert_eq!(c.faults(), [fault(7..9), fault(11..13)]);
        // Le mot touché n'est plus souligné ; l'autre le reste.
        c.update("un été x\n\nxx");
        assert_eq!(c.faults(), [fault(10..12)]);
        assert_eq!(settle(&mut c, "un été x\n\nxx"), [10..12]);
        assert!(c.fault_at(12).is_some() && c.fault_at(9).is_none());
        assert!(settle(&mut c, "").is_empty());
    }

    #[test]
    fn learned_words_are_accepted() {
        let mut c = checker(&["ab"]);
        assert_eq!(settle(&mut c, "a xx"), [2..4]);
        assert_eq!(c.learn("XX"), "ab\nxx\n");
        assert!(c.faults().is_empty());
        assert!(settle(&mut c, "a xx b").is_empty());
    }

    #[test]
    fn edits_at_every_position_keep_ranges_inside_the_text() {
        let old = "aa xx aa";
        for at in 0..=8 {
            let mut faults = vec![fault(3..5)];
            shift(&mut faults, old, &format!("{}é{}", &old[..at], &old[at..]));
            let expected = match at {
                0..=2 => vec![fault(4..6)],
                6.. => vec![fault(3..5)],
                _ => vec![],
            };
            assert_eq!(faults, expected, "insertion en {at}");
        }
    }
}
