//! Annuler et rétablir, mise en forme comprise.

use crate::rich_text::RichText;
use eframe::egui::text::CCursorRange;
use std::time::{Duration, Instant};

/// Une pause plus longue que cela dans la frappe ouvre une nouvelle étape.
const PAUSE: Duration = Duration::from_secs(1);
const MAX_STEPS: usize = 100;

#[derive(Default)]
pub struct History {
    past: Vec<(RichText, CCursorRange)>,
    future: Vec<(RichText, CCursorRange)>,
    last_typing: Option<Instant>,
}

impl History {
    /// Retient l'état d'avant une modification. La frappe continue forme une seule étape.
    pub fn record(&mut self, before: RichText, cursor: CCursorRange, typing: bool) {
        self.future.clear();
        let same_step = typing && self.last_typing.is_some_and(|t| t.elapsed() < PAUSE);
        self.last_typing = typing.then(Instant::now);
        if !same_step {
            if self.past.len() == MAX_STEPS {
                self.past.remove(0);
            }
            self.past.push((before, cursor));
        }
    }

    /// Recule (ou avance) d'une étape ; rend le curseur à remettre en place.
    pub fn step(
        &mut self,
        text: &mut RichText,
        cursor: CCursorRange,
        redo: bool,
    ) -> Option<CCursorRange> {
        let (from, to) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let (new_text, new_cursor) = from.pop()?;
        to.push((std::mem::replace(text, new_text), cursor));
        self.last_typing = None;
        Some(new_cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_text::BOLD;
    use eframe::egui::text::CCursor;

    #[test]
    fn undo_restores_formatting() {
        let cursor = CCursorRange::one(CCursor::new(0));
        let (mut history, mut text) = (History::default(), RichText::parse("mot"));
        history.record(text.clone(), cursor, false);
        text.toggle_style(0..3, BOLD);
        assert!(history.step(&mut text, cursor, false).is_some());
        assert_eq!(text.serialize(), "mot");
        assert!(history.step(&mut text, cursor, true).is_some());
        assert_eq!(text.serialize(), "**mot**");
        assert!(history.step(&mut text, cursor, true).is_none());
    }

    #[test]
    fn continuous_typing_is_one_step() {
        let cursor = CCursorRange::one(CCursor::new(0));
        let mut history = History::default();
        for t in ["", "a", "ab"] {
            history.record(RichText::parse(t), cursor, true);
        }
        let mut text = RichText::parse("abc");
        history.step(&mut text, cursor, false);
        assert_eq!(text.text(), "");
    }
}
