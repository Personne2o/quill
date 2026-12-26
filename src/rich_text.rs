//! Le texte et sa mise en forme : gras, souligné et taille par caractère, centré par paragraphe.
//!
//! Dans le fichier, la mise en forme s'écrit en Markdown (`**gras**`) et avec des balises
//! que Markdown accepte (`<u>souligné</u>`, `<center>centré</center>`, `<font size="5">grand</font>`).
//! Un texte sans mise en forme reste donc un fichier texte ordinaire.

use eframe::egui::TextBuffer;
use eframe::egui::text::CharIndex;
use std::ops::Range;

/// Ensemble de styles d'un caractère.
pub type Style = u8;
pub const BOLD: Style = 1;
pub const UNDERLINE: Style = 2;
/// Les deux bits de la taille ; 0 est la taille normale.
pub const SIZE: Style = 12;
pub const SMALL: Style = 4;
pub const LARGE: Style = 8;
pub const HUGE: Style = 12;

/// Les tailles et leur valeur dans `<font size>`, où 3 est la normale.
const SIZE_TAGS: [(Style, &str); 3] =
    [(SMALL, "<font size=\"2\">"), (LARGE, "<font size=\"5\">"), (HUGE, "<font size=\"6\">")];
const SIZE_END: &str = "</font>";

/// Caractère invisible glissé dans un `**` ou un `<u>` tapé tel quel, pour qu'il ne soit
/// pas pris pour de la mise en forme à la relecture.
const JOINER: char = '\u{2060}';

#[derive(Clone, Debug, PartialEq)]
pub struct RichText {
    text: String,
    /// Un style par caractère (`char`) de `text`.
    styles: Vec<Style>,
    /// Une valeur par paragraphe, donc une de plus que de `\n`.
    centered: Vec<bool>,
    /// Style imposé à la prochaine insertion ; sinon on continue celui qui précède.
    pub pending: Option<Style>,
}

impl Default for RichText {
    fn default() -> Self {
        Self::plain(String::new())
    }
}

impl RichText {
    fn plain(text: String) -> Self {
        Self {
            styles: vec![0; text.chars().count()],
            centered: vec![false; text.matches('\n').count() + 1],
            text,
            pending: None,
        }
    }

    /// Retrouve le type d'origine de ce qu'egui rend à la mise en page.
    pub fn from_buffer(buffer: &dyn TextBuffer) -> &Self {
        assert_eq!(buffer.type_id(), std::any::TypeId::of::<Self>());
        // SAFETY: le type concret vient d'être vérifié ; c'est la méthode qu'egui documente.
        unsafe { &*std::ptr::from_ref(buffer).cast::<Self>() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn has_centered(&self) -> bool {
        self.centered.contains(&true)
    }

    pub fn has_sizes(&self) -> bool {
        self.styles.iter().any(|s| s & SIZE != 0)
    }

    pub fn is_centered(&self, paragraph: usize) -> bool {
        self.centered.get(paragraph).copied().unwrap_or(false)
    }

    /// Suites de caractères de même style, en octets.
    pub fn runs(&self) -> Vec<(Range<usize>, Style)> {
        let mut runs: Vec<(Range<usize>, Style)> = Vec::new();
        for ((at, c), &style) in self.text.char_indices().zip(&self.styles) {
            let end = at + c.len_utf8();
            match runs.last_mut() {
                Some((range, s)) if *s == style => range.end = end,
                _ => runs.push((at..end, style)),
            }
        }
        runs
    }

    /// Style que prendrait un caractère tapé ici : celui qui précède dans le paragraphe,
    /// ou celui qui suit en début de paragraphe.
    fn style_at(&self, index: usize) -> Style {
        let newline = |i: usize| self.text.chars().nth(i) == Some('\n');
        if index > 0 && !newline(index - 1) {
            self.styles[index - 1]
        } else if index < self.styles.len() && !newline(index) {
            self.styles[index]
        } else {
            0
        }
    }

    /// Vrai si toute la sélection a ce style (ou si la frappe à venir l'aura).
    pub fn has_style(&self, selection: Range<usize>, style: Style) -> bool {
        if selection.is_empty() {
            return self.pending.unwrap_or_else(|| self.style_at(selection.start)) & style != 0;
        }
        let mut visible = self.visible(&selection).peekable();
        visible.peek().is_some() && visible.all(|i| self.styles[i] & style != 0)
    }

    fn visible(&self, selection: &Range<usize>) -> impl Iterator<Item = usize> {
        let (start, len) = (selection.start, selection.len());
        let chars = self.text.chars().enumerate().skip(start).take(len);
        chars.filter(|(_, c)| !c.is_whitespace()).map(|(i, _)| i)
    }

    /// Met ou enlève un style. Sans sélection, il s'applique à ce qu'on va taper.
    /// Rend vrai si le texte lui-même a changé.
    pub fn toggle_style(&mut self, selection: Range<usize>, style: Style) -> bool {
        if selection.is_empty() {
            let current = self.pending.unwrap_or_else(|| self.style_at(selection.start));
            self.pending = Some(current ^ style);
            return false;
        }
        let on = !self.has_style(selection.clone(), style);
        for s in &mut self.styles[selection] {
            *s = if on { *s | style } else { *s & !style };
        }
        true
    }

    /// Taille commune à la sélection, ou de la frappe à venir ; `None` si elle varie.
    pub fn size(&self, selection: Range<usize>) -> Option<Style> {
        if selection.is_empty() {
            let style = self.pending.unwrap_or_else(|| self.style_at(selection.start));
            return Some(style & SIZE);
        }
        let mut sizes = self.visible(&selection).map(|i| self.styles[i] & SIZE);
        let first = sizes.next()?;
        sizes.all(|size| size == first).then_some(first)
    }

    /// Change la taille. Sans sélection, elle s'applique à ce qu'on va taper.
    /// Rend vrai si le texte lui-même a changé.
    pub fn set_size(&mut self, selection: Range<usize>, size: Style) -> bool {
        if selection.is_empty() {
            let current = self.pending.unwrap_or_else(|| self.style_at(selection.start));
            self.pending = Some(current & !SIZE | size);
            return false;
        }
        for s in &mut self.styles[selection] {
            *s = *s & !SIZE | size;
        }
        true
    }

    pub fn styles(&self) -> &[Style] {
        &self.styles
    }

    fn paragraph_at(&self, index: usize) -> usize {
        self.text.chars().take(index).filter(|&c| c == '\n').count()
    }

    fn paragraphs(&self, selection: Range<usize>) -> Range<usize> {
        self.paragraph_at(selection.start)..self.paragraph_at(selection.end) + 1
    }

    pub fn all_centered(&self, selection: Range<usize>) -> bool {
        self.centered[self.paragraphs(selection)].iter().all(|&c| c)
    }

    pub fn toggle_centered(&mut self, selection: Range<usize>) {
        let on = !self.all_centered(selection.clone());
        let paragraphs = self.paragraphs(selection);
        self.centered[paragraphs].fill(on);
    }

    /// Lit un fichier. Les marques incomplètes restent du texte ordinaire.
    pub fn parse(source: &str) -> Self {
        let mut out = Self { centered: Vec::new(), ..Self::default() };
        for (n, line) in source.split('\n').enumerate() {
            if n > 0 {
                out.push('\n', 0);
            }
            let inner =
                line.strip_prefix("<center>").and_then(|rest| rest.strip_suffix("</center>"));
            out.centered.push(inner.is_some());
            out.parse_line(inner.unwrap_or(line));
        }
        out
    }

    fn push(&mut self, c: char, style: Style) {
        self.text.push(c);
        self.styles.push(style);
    }

    fn parse_line(&mut self, line: &str) {
        let mut style = 0;
        let mut at = 0;
        // Une marque fermante introuvable ne sera pas recherchée à nouveau.
        let (mut no_bold, mut no_underline, mut no_size) = (false, false, false);
        while let Some(c) = line[at..].chars().next() {
            let rest = &line[at..];
            if line[..at].ends_with('*') && rest.strip_prefix(JOINER).is_some_and(|r| r.starts_with('*')) {
                at += JOINER.len_utf8();
                continue;
            }
            if rest.starts_with("**") {
                if style & BOLD != 0 && !line[..at].ends_with(char::is_whitespace) {
                    style &= !BOLD;
                    at += 2;
                    continue;
                }
                if style & BOLD == 0 && !no_bold && !rest[2..].starts_with(char::is_whitespace) {
                    if closes_bold(&rest[2..]) {
                        style |= BOLD;
                        at += 2;
                        continue;
                    }
                    no_bold = !rest[2..].contains("**");
                }
            } else if style & UNDERLINE != 0 && rest.starts_with("</u>") {
                style &= !UNDERLINE;
                at += 4;
                continue;
            } else if style & UNDERLINE == 0 && !no_underline && rest.starts_with("<u>") {
                if rest[3..].contains("</u>") {
                    style |= UNDERLINE;
                    at += 3;
                    continue;
                }
                no_underline = true;
            } else if style & SIZE != 0 && rest.starts_with(SIZE_END) {
                style &= !SIZE;
                at += SIZE_END.len();
                continue;
            } else if style & SIZE == 0
                && !no_size
                && let Some((size, tag)) = SIZE_TAGS.iter().find(|(_, tag)| rest.starts_with(tag))
            {
                if rest.contains(SIZE_END) {
                    style |= size;
                    at += tag.len();
                    continue;
                }
                no_size = true;
            }
            self.push(c, style);
            at += c.len_utf8();
            // Protection posée par `write` : juste après `<` ou après elle-même.
            if (c == '<' || c == JOINER) && line[at..].starts_with(JOINER) {
                at += JOINER.len_utf8();
            }
        }
    }

    /// Contenu du fichier. Les protections invisibles ne servent qu'en cas d'ambiguïté.
    pub fn serialize(&self) -> String {
        if !self.has_centered() && self.styles.iter().all(|&s| s == 0) && !self.has_marks() {
            return self.text.clone();
        }
        let simple = self.write(false);
        if Self::parse(&simple).same_as(self) { simple } else { self.write(true) }
    }

    fn has_marks(&self) -> bool {
        self.text.contains("**") || self.text.contains(JOINER) || self.text.contains('<')
    }

    fn same_as(&self, other: &Self) -> bool {
        self.text == other.text
            && self.centered == other.centered
            && self.trimmed_styles() == other.trimmed_styles()
    }

    /// Les styles tels qu'ils s'écrivent : Markdown refuse un gras bordé d'espaces.
    fn trimmed_styles(&self) -> Vec<Style> {
        let chars: Vec<char> = self.text.chars().collect();
        let mut styles = self.styles.clone();
        let mut trim = |order: &mut dyn Iterator<Item = usize>| {
            let mut inside = false;
            for i in order {
                if chars[i] == '\n' {
                    styles[i] = 0;
                    inside = false;
                } else if styles[i] & BOLD == 0 {
                    inside = false;
                } else if !inside && chars[i].is_whitespace() {
                    styles[i] &= !BOLD;
                } else {
                    inside = true;
                }
            }
        };
        trim(&mut (0..chars.len()));
        trim(&mut (0..chars.len()).rev());
        styles
    }

    fn write(&self, protect: bool) -> String {
        let styles = self.trimmed_styles();
        let mut out = String::with_capacity(self.text.len() + 64);
        let mut at = 0;
        for (line, &centered) in self.text.split('\n').zip(&self.centered) {
            if at > 0 {
                out.push('\n');
            }
            if centered {
                out.push_str("<center>");
            }
            let line_start = out.len();
            let mut style = 0;
            for c in line.chars() {
                let next = styles[at];
                change_style(&mut out, style, next, protect);
                style = next;
                if protect && c == '*' && out[line_start..].ends_with('*') {
                    out.push(JOINER);
                }
                out.push(c);
                if protect && (c == '<' || c == JOINER) {
                    out.push(JOINER);
                }
                at += 1;
            }
            change_style(&mut out, style, 0, protect);
            if centered {
                out.push_str("</center>");
            }
            at += 1; // le retour à la ligne
        }
        out
    }
}

/// Y a-t-il plus loin un `**` qui ferme, c'est-à-dire collé à un mot ?
fn closes_bold(rest: &str) -> bool {
    rest.match_indices("**").any(|(i, _)| i > 0 && !rest[..i].ends_with(char::is_whitespace))
}

fn change_style(out: &mut String, from: Style, to: Style, protect: bool) {
    let (underline_changes, bold_changes) = ((from ^ to) & UNDERLINE != 0, (from ^ to) & BOLD != 0);
    let stars = |out: &mut String| {
        if protect && out.ends_with('*') {
            out.push(JOINER);
        }
        out.push_str("**");
    };
    // On ferme avant d'ouvrir, avec le gras à l'intérieur du souligné, lui-même dans la taille.
    if bold_changes && from & BOLD != 0 {
        stars(out);
    }
    if underline_changes && from & UNDERLINE != 0 {
        out.push_str("</u>");
    }
    if from & SIZE != to & SIZE {
        if from & SIZE != 0 {
            out.push_str(SIZE_END);
        }
        if let Some((_, tag)) = SIZE_TAGS.iter().find(|(size, _)| *size == to & SIZE) {
            out.push_str(tag);
        }
    }
    if underline_changes && to & UNDERLINE != 0 {
        out.push_str("<u>");
    }
    if bold_changes && to & BOLD != 0 {
        stars(out);
    }
}

impl TextBuffer for RichText {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn insert_text(&mut self, text: &str, index: CharIndex) -> usize {
        let index = index.0.min(self.styles.len());
        let style = self.pending.take().unwrap_or_else(|| self.style_at(index));
        let paragraph = self.paragraph_at(index);
        let centered = self.centered[paragraph];
        let new_lines = text.matches('\n').count();
        self.centered
            .splice(paragraph..paragraph, std::iter::repeat_n(centered, new_lines));
        let count = text.chars().count();
        self.styles.splice(index..index, std::iter::repeat_n(style, count));
        let byte = self.byte(index);
        self.text.insert_str(byte, text);
        if style != 0 && text.ends_with('\n') {
            self.pending = Some(style); // le gras continue au paragraphe suivant
        }
        count
    }

    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        let end = range.end.0.min(self.styles.len());
        let start = range.start.0.min(end);
        let paragraphs = self.paragraph_at(start)..self.paragraph_at(end);
        // Le paragraphe fusionné garde l'alignement du premier.
        self.centered.drain(paragraphs.start + 1..paragraphs.end + 1);
        self.styles.drain(start..end);
        let bytes = self.byte(start)..self.byte(end);
        self.text.replace_range(bytes, "");
    }

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}

impl RichText {
    /// Remplace un mot en gardant sa mise en forme.
    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        self.pending = self.styles.get(range.start).copied();
        let start = CharIndex(range.start);
        self.delete_char_range(start..CharIndex(range.end));
        self.insert_text(with, start);
        self.pending = None;
    }

    fn byte(&self, index: usize) -> usize {
        self.text.char_indices().nth(index).map_or(self.text.len(), |(at, _)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(t: &mut RichText, at: usize, s: &str) {
        t.insert_text(s, CharIndex(at));
    }

    fn delete(t: &mut RichText, r: Range<usize>) {
        t.delete_char_range(CharIndex(r.start)..CharIndex(r.end));
    }

    #[test]
    fn writes_and_reads_marks() {
        let mut t = RichText::parse("Un été chaud\nfin");
        assert!(t.toggle_style(3..6, BOLD));
        t.toggle_style(7..12, UNDERLINE);
        t.toggle_centered(0..0);
        let file = "<center>Un **été** <u>chaud</u></center>\nfin";
        assert_eq!(t.serialize(), file);
        assert_eq!(RichText::parse(file), t);
        t.toggle_style(3..6, BOLD);
        t.toggle_style(7..12, UNDERLINE);
        t.toggle_centered(0..0);
        assert_eq!(t.serialize(), "Un été chaud\nfin");
    }

    #[test]
    fn sizes_are_written_and_read() {
        let mut t = RichText::parse("Un grand titre");
        assert!(t.set_size(3..8, HUGE));
        t.toggle_style(3..8, BOLD);
        let file = "Un <font size=\"6\">**grand**</font> titre";
        assert_eq!(t.serialize(), file);
        assert_eq!(RichText::parse(file), t);
        assert_eq!((t.size(3..8), t.size(0..8), t.size(5..5)), (Some(HUGE), None, Some(HUGE)));
        // Le gras et la taille sont indépendants.
        t.toggle_style(3..8, BOLD);
        t.set_size(0..14, SMALL);
        assert_eq!(t.serialize(), "<font size=\"2\">Un grand titre</font>");
        t.set_size(0..14, 0);
        assert_eq!(t.serialize(), "Un grand titre");
        assert!(!t.set_size(14..14, LARGE));
        insert(&mut t, 14, "!");
        assert_eq!(t.serialize(), "Un grand titre<font size=\"5\">!</font>");
    }

    #[test]
    fn typing_continues_the_style_unless_told_otherwise() {
        let mut t = RichText::parse("**ab**");
        insert(&mut t, 2, "c");
        assert_eq!(t.serialize(), "**abc**");
        assert!(!t.toggle_style(3..3, BOLD));
        insert(&mut t, 3, "d");
        assert_eq!(t.serialize(), "**abc**d");
        insert(&mut t, 3, "\n");
        insert(&mut t, 4, "e");
        assert_eq!(t.serialize(), "**abc**\n**e**d");
    }

    #[test]
    fn a_corrected_word_keeps_its_style() {
        let mut t = RichText::parse("un **gatau** frais");
        t.replace(3..8, "gâteau");
        assert_eq!(t.serialize(), "un **gâteau** frais");
        t.replace(0..2, "deux");
        assert_eq!(t.serialize(), "deux **gâteau** frais");
    }

    #[test]
    fn centering_follows_paragraphs() {
        let mut t = RichText::parse("a\n<center>b</center>\nc");
        insert(&mut t, 0, "x\n");
        assert_eq!(t.serialize(), "x\na\n<center>b</center>\nc");
        insert(&mut t, 5, "\nd");
        assert_eq!(t.serialize(), "x\na\n<center>b</center>\n<center>d</center>\nc");
        delete(&mut t, 2..7);
        assert_eq!(t.serialize(), "x\n\nc");
    }

    #[test]
    fn untouched_files_are_not_rewritten() {
        for s in ["2 ** 3 ** 4", "a**b", "<u>x", "\\\\serveur\\a \\* b", "***a***", "x < y", "<center>", "** a **"] {
            assert_eq!(RichText::parse(s).serialize(), s);
            assert_eq!(RichText::parse(&format!("{s}\n")).text().matches('\n').count(), 1);
        }
    }

    /// Des milliers de textes au hasard, pleins de pièges : rien ne doit se perdre.
    #[test]
    fn nothing_is_lost_on_a_round_trip() {
        let pieces = ["*", "**", "a", " ", "é", "\n", "<u>", "</u>", "<center>", "</center>", "<", "<font size=\"5\">", "</font>", "\u{2060}", "\\"];
        let mut seed = 42u64;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..60_000 {
            let mut t = RichText::default();
            for _ in 0..random(9) {
                let at = random(t.styles.len() + 1);
                t.pending = Some(random(16) as Style);
                insert(&mut t, at, pieces[random(pieces.len())]);
                if random(6) == 0 {
                    let at = random(t.styles.len() + 1);
                    t.toggle_centered(at..at);
                }
                if random(8) == 0 {
                    let end = random(t.styles.len() + 1);
                    delete(&mut t, random(end + 1)..end);
                }
            }
            assert_eq!(t.styles.len(), t.text.chars().count());
            assert_eq!(t.centered.len(), t.text.matches('\n').count() + 1);
            let file = t.serialize();
            let back = RichText::parse(&file);
            assert!(back.same_as(&t), "{t:?}\n{file:?}\n{back:?}");
        }
    }
}
