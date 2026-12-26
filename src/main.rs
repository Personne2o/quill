#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod checker;
mod document;
mod french;
mod history;
mod rich_text;
mod settings;

use checker::{Checker, Fault};
use document::{Document, SaveError, count_words};
use eframe::egui::{self, Align, Align2, Color32, FontId, Key, Modifiers, ViewportCommand, vec2};
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use history::History;
use rich_text::{BOLD, HUGE, LARGE, RichText, SIZE, SMALL, Style, UNDERLINE};
use settings::Settings;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// On enregistre après cette pause dans la frappe…
const IDLE: Duration = Duration::from_millis(800);
/// … et au plus tard après ce délai si la frappe ne s'arrête pas.
const MAX_WAIT: Duration = Duration::from_secs(10);

const LINE_HEIGHT: f32 = 1.6;

/// Les tailles au choix, par rapport à celle du texte courant.
const TEXT_SIZES: [(Style, &str, f32); 4] =
    [(SMALL, "Petit", 0.8), (0, "Normal", 1.0), (LARGE, "Grand", 1.35), (HUGE, "Très grand", 1.8)];

const MAX_SUGGESTIONS: usize = 6;

const MAC: bool = cfg!(target_os = "macos");

/// Raccourci pour l'aide : sur Mac, F1 règle d'abord la luminosité.
const HELP_KEY: &str = if MAC { "Cmd + I" } else { "F1" };

const HELP: &[(&str, &str)] = if MAC {
    &[
        ("Cmd + N", "Nouveau texte"),
        ("Cmd + O", "Ouvrir"),
        ("Cmd + S", "Donner un nom / enregistrer"),
        ("Cmd + Maj + S", "Enregistrer sous"),
        ("Cmd + Z / Maj + Z", "Annuler / rétablir"),
        ("Cmd + B / U", "Gras / souligné"),
        ("Cmd + E", "Centrer"),
        ("Cmd + D", "Clair / sombre"),
        ("Cmd + + / − / 0", "Agrandir / réduire l'affichage"),
        ("Ctrl + Cmd + F", "Plein écran"),
        ("Cmd + I", "Afficher ou fermer cette aide"),
    ]
} else {
    &[
        ("Ctrl + N", "Nouveau texte"),
        ("Ctrl + O", "Ouvrir"),
        ("Ctrl + S", "Donner un nom / enregistrer"),
        ("Ctrl + Maj + S", "Enregistrer sous"),
        ("Ctrl + Z / Y", "Annuler / rétablir"),
        ("Ctrl + B / U", "Gras / souligné"),
        ("Ctrl + E", "Centrer"),
        ("Ctrl + D", "Clair / sombre"),
        ("Ctrl + + / − / 0", "Agrandir / réduire l'affichage"),
        ("F11", "Plein écran"),
        ("F1", "Afficher ou fermer cette aide"),
    ]
};

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/quill.png"))
        .expect("icône intégrée valide");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([960.0, 720.0])
            .with_min_inner_size([360.0, 240.0]),
        ..Default::default()
    };
    eframe::run_native("Quill", options, Box::new(|cc| Ok(Box::new(Quill::new(&cc.egui_ctx)?))))
}

struct Quill {
    dir: PathBuf,
    settings: Settings,
    doc: Document,
    /// Change à chaque document, pour ne pas mélanger curseurs et annulations.
    doc_id: u64,
    words: usize,
    first_edit: Option<Instant>,
    last_edit: Option<Instant>,
    /// Vrai pendant la frappe : la ligne du bas s'efface.
    typing: bool,
    message: Option<String>,
    help: bool,
    history: History,
    /// Position du curseur à l'image précédente.
    cursor: Option<CCursorRange>,
    checker: Checker,
    /// Faute dont le menu de corrections est ouvert.
    menu: Option<Fault>,
    title: String,
}

#[derive(Clone, Copy)]
enum Format {
    Style(Style),
    Center,
    Size(Style),
}

impl Quill {
    fn new(ctx: &egui::Context) -> std::io::Result<Self> {
        style(ctx);
        let dir = settings::data_dir();
        let mut settings = Settings::load(&dir.join("reglages.txt"));
        if let Some(dark) = settings.dark {
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        }
        // Un fichier passé en argument (« Ouvrir avec ») l'emporte sur le dernier ouvert.
        let wanted = std::env::args_os().nth(1).map(PathBuf::from).or(settings.last.take());
        let mut message = None;
        let opened = wanted.and_then(|p| {
            Document::open(&p).map_err(|e| message = Some(open_error(&p, &e))).ok()
        });
        let doc = match opened {
            Some(doc) => doc,
            None => Document::draft(&dir.join("brouillon.txt"))?,
        };
        let words = std::fs::read_to_string(dir.join("dictionnaire.txt")).unwrap_or_default();
        let words = words.lines().map(|w| w.trim().to_lowercase()).collect();
        let wake = ctx.clone();
        let checker = Checker::new(words, french::load, move || wake.request_repaint());
        let mut app = Self {
            dir,
            settings,
            words: count_words(doc.text.text()),
            doc,
            doc_id: 0,
            first_edit: None,
            last_edit: None,
            typing: false,
            message,
            help: false,
            history: History::default(),
            cursor: None,
            checker,
            menu: None,
            title: String::new(),
        };
        app.remember();
        // Un brouillon resté d'une version précédente devient tout de suite un fichier.
        if app.doc.is_draft() && app.message.is_none() {
            app.name_draft();
        }
        Ok(app)
    }

    fn draft_path(&self) -> PathBuf {
        self.dir.join("brouillon.txt")
    }

    /// Retient les réglages et le fichier courant.
    fn remember(&mut self) {
        self.settings.last = (!self.doc.is_draft()).then(|| self.doc.path().to_owned());
        if let Err(e) = self.settings.save(&self.dir.join("reglages.txt")) {
            self.message = Some(format!("Réglages non enregistrés : {e}"));
        }
    }

    fn show(&mut self, doc: Document) {
        self.words = count_words(doc.text.text());
        self.doc = doc;
        self.doc_id += 1;
        self.history = History::default();
        self.cursor = None;
        self.first_edit = None;
        self.last_edit = None;
        self.message = None;
        self.remember();
    }

    /// Donne un vrai fichier au texte qui n'en a pas encore. En cas d'échec, il reste un
    /// brouillon, enregistré à part comme avant.
    fn name_draft(&mut self) {
        if !self.doc.is_draft() || self.doc.text.text().trim().is_empty() {
            return;
        }
        let Some(path) = settings::texts_dir().and_then(|d| document::new_auto_file(&d).ok())
        else {
            return;
        };
        if self.doc.save_as(&path).is_ok() {
            self.clear_draft();
            self.remember();
        } else {
            let _ = std::fs::remove_file(&path); // vide : on vient de le créer
        }
    }

    /// Le fichier porte-t-il encore un nom choisi par Quill (« Texte 1.txt ») ?
    fn has_auto_name(&self) -> bool {
        settings::texts_dir().is_some_and(|d| document::is_auto_file(self.doc.path(), &d))
    }

    /// Enregistre sans rien demander. Renvoie faux si le texte n'est pas sur le disque.
    fn autosave(&mut self) -> bool {
        self.first_edit = None;
        self.last_edit = None;
        if !self.doc.dirty {
            return true;
        }
        self.name_draft();
        if !self.doc.dirty {
            return true;
        }
        match self.doc.save() {
            Ok(()) => {
                self.message = None;
                true
            }
            Err(e) => {
                self.message = Some(match e {
                    SaveError::Conflict => format!(
                        "Non enregistré : le fichier a été modifié ailleurs. {}+S pour choisir.",
                        if MAC { "Cmd" } else { "Ctrl" }
                    ),
                    SaveError::Io(e) => format!("Non enregistré : {e}"),
                });
                false
            }
        }
    }

    /// Ctrl+S.
    fn save(&mut self, frame: &eframe::Frame) -> bool {
        if self.doc.is_draft() || (self.has_auto_name() && self.autosave()) {
            return self.save_as(frame);
        }
        // `save` et non `autosave` : on vérifie le disque même sans modification.
        match self.doc.save() {
            Ok(()) => {
                self.message = Some("Enregistré".to_owned());
                true
            }
            Err(SaveError::Io(e)) => {
                self.message = Some(format!("Non enregistré : {e}"));
                false
            }
            Err(SaveError::Conflict) => {
                let answer = ask(
                    frame,
                    "Ce fichier a été modifié par un autre programme. Le remplacer par votre version ?",
                    ["Remplacer", "Enregistrer sous", "Annuler"],
                );
                match answer {
                    Answer::First => match self.doc.overwrite() {
                        Ok(()) => {
                            self.message = Some("Enregistré".to_owned());
                            true
                        }
                        Err(e) => {
                            self.message = Some(format!("Non enregistré : {e}"));
                            false
                        }
                    },
                    Answer::Second => self.save_as(frame),
                    Answer::Cancel => false,
                }
            }
        }
    }

    fn save_as(&mut self, frame: &eframe::Frame) -> bool {
        let was_draft = self.doc.is_draft();
        let auto = self.has_auto_name().then(|| self.doc.path().to_owned());
        let name = if was_draft || auto.is_some() {
            document::suggested_name(self.doc.text.text())
        } else {
            self.doc.title()
        };
        let mut dialog = save_dialog(frame).set_file_name(name);
        if let Some(dir) = auto.as_ref().and_then(|_| settings::texts_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return false;
        };
        // Le fichier au nom automatique sera remplacé par le nouveau, sauf s'il a changé.
        let auto = auto.filter(|_| self.doc.is_ours_on_disk());
        if let Err(e) = self.doc.save_as(&path) {
            self.message = Some(format!("Non enregistré : {e}"));
            return false;
        }
        self.message = Some("Enregistré".to_owned());
        if let Some(auto) = auto.filter(|auto| auto != self.doc.path()) {
            let _ = std::fs::remove_file(auto);
        }
        if was_draft {
            self.clear_draft();
        }
        self.remember();
        true
    }

    fn clear_draft(&mut self) {
        if let Err(e) = document::write_atomic(&self.draft_path(), "") {
            self.message = Some(format!("Le brouillon n'a pas pu être vidé : {e}"));
        }
    }

    /// Met le texte courant à l'abri avant de passer à un autre. Faux : on reste ici.
    fn leave(&mut self, frame: &eframe::Frame) -> bool {
        if !self.doc.is_draft() {
            return self.autosave() || self.save(frame);
        }
        if self.doc.text.text().trim().is_empty() {
            return true;
        }
        match ask(
            frame,
            "Ce brouillon n'a pas de nom. L'enregistrer avant de continuer ?",
            ["Enregistrer", "Supprimer le brouillon", "Annuler"],
        ) {
            Answer::First => self.save_as(frame),
            Answer::Second => {
                self.clear_draft();
                true
            }
            Answer::Cancel => false,
        }
    }

    fn new_text(&mut self, frame: &eframe::Frame) {
        if self.leave(frame) {
            match Document::draft(&self.draft_path()) {
                Ok(doc) => self.show(doc),
                Err(e) => self.message = Some(format!("Brouillon illisible : {e}")),
            }
        }
    }

    fn open(&mut self, frame: &eframe::Frame) {
        // On choisit et on lit d'abord : un échec ne doit rien coûter au texte en cours.
        let Some(path) = open_dialog(frame).pick_file() else { return };
        if let Err(e) = Document::open(&path) {
            self.message = Some(open_error(&path, &e));
            return;
        }
        if self.leave(frame) {
            // Relu après `leave`, qui a pu enregistrer dans ce même fichier.
            match Document::open(&path) {
                Ok(doc) => self.show(doc),
                Err(e) => self.message = Some(open_error(&path, &e)),
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let command = |key| ctx.input_mut(|i| take_command(&mut i.events, key));
        let pressed = |key| command(key).is_some();
        if pressed(Key::N) {
            self.new_text(frame);
        }
        if pressed(Key::O) {
            self.open(frame);
        }
        if let Some(modifiers) = command(Key::S) {
            if modifiers.shift { self.save_as(frame) } else { self.save(frame) };
        }
        for (key, format) in [
            (Key::B, Format::Style(BOLD)),
            (Key::U, Format::Style(UNDERLINE)),
            (Key::E, Format::Center),
        ] {
            if pressed(key) {
                self.format(ctx, format);
            }
        }
        // L'annulation intégrée au champ de texte ignorerait la mise en forme.
        if let Some(modifiers) = command(Key::Z) {
            self.undo(ctx, modifiers.shift);
        }
        if pressed(Key::Y) {
            self.undo(ctx, true);
        }
        if pressed(Key::D) {
            let dark = ctx.theme() == egui::Theme::Light;
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            self.settings.dark = Some(dark);
            self.remember();
        }
        let size = self.settings.size;
        let new_size = if pressed(Key::Plus) || pressed(Key::Equals) {
            size + 2.0
        } else if pressed(Key::Minus) {
            size - 2.0
        } else if pressed(Key::Num0) {
            settings::DEFAULT_SIZE
        } else {
            size
        }
        .clamp(*settings::SIZES.start(), *settings::SIZES.end());
        if new_size != size {
            self.settings.size = new_size;
            self.remember();
        }
        if MAC && pressed(Key::W) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let key = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if key(Key::F1) || (MAC && pressed(Key::I)) {
            self.help = !self.help;
        }
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let mac_full = MAC && command(Key::F).is_some_and(|m| m.ctrl);
        if key(Key::F11) || mac_full {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        if (self.help || full) && key(Key::Escape) {
            if self.help {
                self.help = false;
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
        }
    }

    fn text_id(&self) -> egui::Id {
        egui::Id::unique("texte").with(self.doc_id)
    }

    fn selection(&self, ctx: &egui::Context) -> CCursorRange {
        egui::TextEdit::load_state(ctx, self.text_id())
            .and_then(|state| state.cursor.char_range())
            .unwrap_or_else(|| {
                CCursorRange::one(CCursor::new(self.doc.text.text().chars().count()))
            })
    }

    /// À appeler après tout changement du texte.
    fn edited(&mut self) {
        let now = Instant::now();
        self.doc.dirty = true;
        self.words = count_words(self.doc.text.text());
        self.first_edit.get_or_insert(now);
        self.last_edit = Some(now);
        if self.message.as_deref() == Some("Enregistré") {
            self.message = None;
        }
    }

    fn format(&mut self, ctx: &egui::Context, format: Format) {
        let cursor = self.selection(ctx);
        let range = char_range(cursor);
        let before = self.doc.text.clone();
        let changed = match format {
            Format::Style(style) => self.doc.text.toggle_style(range, style),
            Format::Size(size) => self.doc.text.set_size(range, size),
            Format::Center => {
                self.doc.text.toggle_centered(range);
                true
            }
        };
        if changed {
            self.history.record(before, cursor, false);
            self.edited();
        }
    }

    fn undo(&mut self, ctx: &egui::Context, redo: bool) {
        let cursor = self.selection(ctx);
        let Some(cursor) = self.history.step(&mut self.doc.text, cursor, redo) else { return };
        self.move_cursor(ctx, cursor);
        self.edited();
    }

    fn move_cursor(&mut self, ctx: &egui::Context, cursor: CCursorRange) {
        let mut state = egui::TextEdit::load_state(ctx, self.text_id()).unwrap_or_default();
        state.cursor.set_char_range(Some(cursor));
        state.store(ctx, self.text_id());
        self.cursor = Some(cursor);
    }

    /// Menu du clic droit sur une faute.
    fn corrections(&mut self, ui: &egui::Ui, response: &egui::Response, clicked: Option<usize>) {
        if let Some(index) = clicked {
            self.menu = self.checker.fault_at(index).cloned();
        }
        // La faute a pu disparaître depuis : on ne corrige jamais à un endroit périmé.
        self.menu.take_if(|f| !self.checker.faults().contains(f));
        let open = if self.menu.is_none() || response.clicked() && clicked.is_none() {
            Some(false.into())
        } else {
            clicked.map(|_| true.into())
        };
        let popup = egui::Popup::menu(response).open_memory(open).at_pointer_fixed();
        let Some(fault) = self.menu.clone() else {
            popup.show(|_| ());
            return;
        };
        popup.show(|ui| {
            ui.set_max_width(320.0);
            if !fault.message.is_empty() {
                ui.weak(&fault.message);
                ui.separator();
            }
            for suggestion in fault.suggestions.iter().take(MAX_SUGGESTIONS) {
                if ui.button(suggestion).clicked() {
                    self.correct(ui.ctx(), &fault, suggestion);
                }
            }
            if fault.suggestions.is_empty() {
                ui.weak("Pas de correction à proposer");
            }
            if fault.unknown_word {
                ui.separator();
                if ui.button("Ajouter au dictionnaire").clicked() {
                    self.learn(&fault);
                }
            }
        });
        // Échap ferme le menu ; le texte garde le clavier.
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.menu = None;
        }
    }

    fn correct(&mut self, ctx: &egui::Context, fault: &Fault, with: &str) {
        self.history.record(self.doc.text.clone(), self.selection(ctx), false);
        self.doc.text.replace(fault.range.clone(), with);
        let end = CCursor::new(fault.range.start + with.chars().count());
        self.move_cursor(ctx, CCursorRange::one(end));
        self.edited();
        self.menu = None;
    }

    fn learn(&mut self, fault: &Fault) {
        let chars = self.doc.text.text().chars();
        let word: String = chars.skip(fault.range.start).take(fault.range.len()).collect();
        let words = self.checker.learn(&word);
        if let Err(e) = document::write_atomic(&self.dir.join("dictionnaire.txt"), &words) {
            self.message = Some(format!("Dictionnaire non enregistré : {e}"));
        }
        self.menu = None;
    }

    /// Les trois boutons de mise en forme, et le témoin d'enregistrement.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let range = char_range(self.selection(ui.ctx()));
        let text = &self.doc.text;
        let key = if MAC { "Cmd" } else { "Ctrl" };
        let buttons = [
            (Format::Style(BOLD), text.has_style(range.clone(), BOLD), "Gras", "B"),
            (Format::Center, text.all_centered(range.clone()), "Centrer", "E"),
            (Format::Style(UNDERLINE), text.has_style(range.clone(), UNDERLINE), "Souligner", "U"),
        ];
        let size = text.size(range);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(14.0);
            for (format, active, name, letter) in buttons {
                let response = format_button(ui, format, active)
                    .on_hover_text(format!("{name} ({key} + {letter})"));
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, active, name)
                });
                if response.clicked() {
                    self.format(ui.ctx(), format);
                }
            }
            self.size_button(ui, size);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                self.save_light(ui);
            });
        });
    }

    /// Le bouton « AA » et son menu ; `current` est vide si la sélection mêle les tailles.
    fn size_button(&mut self, ui: &mut egui::Ui, current: Option<Style>) {
        let response = format_button(ui, Format::Size(0), current != Some(0));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Taille des caractères")
        });
        let popup = egui::Popup::menu(&response);
        if !popup.is_open() {
            response.on_hover_text("Taille des caractères");
        }
        popup.show(|ui| {
            for (size, name, scale) in TEXT_SIZES {
                let label = egui::RichText::new(name).size(15.0 * scale);
                if ui.selectable_label(current == Some(size), label).clicked() {
                    self.format(ui.ctx(), Format::Size(size));
                }
            }
        });
    }

    fn save_light(&self, ui: &mut egui::Ui) {
        if self.doc.is_draft() && !self.doc.dirty && self.doc.text.text().is_empty() {
            return; // rien à enregistrer
        }
        let (rect, response) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
        let dark = ui.visuals().dark_mode;
        let (center, painter) = (rect.center(), ui.painter());
        let at = |x: f32, y: f32| center + vec2(x, y);
        // Après un essai, `first_edit` est vide : un texte encore modifié a donc échoué.
        let hint = if !self.doc.dirty {
            let green = rgb(if dark { 0x8D_B8_92 } else { 0x4E_80_55 });
            let stroke = egui::Stroke::new(1.5, green);
            painter.circle_stroke(center, 8.0, stroke);
            painter.line(vec![at(-3.5, 0.3), at(-1.0, 2.8), at(3.7, -2.6)], stroke);
            if self.doc.is_draft() {
                "Brouillon enregistré".to_owned()
            } else {
                let path = self.doc.path().display().to_string();
                format!("Enregistré dans {}", path.trim_start_matches(r"\\?\"))
            }
        } else if self.first_edit.is_some() {
            let weak = ui.visuals().weak_text_color();
            for x in [-4.5, 0.0, 4.5] {
                painter.circle_filled(at(x, 0.0), 1.4, weak);
            }
            "Enregistrement…".to_owned()
        } else {
            let orange = rgb(if dark { 0xE8_A5_60 } else { 0xB0_57_10 });
            let stroke = egui::Stroke::new(1.5, orange);
            painter.circle_stroke(center, 8.0, stroke);
            painter.line_segment([at(0.0, -4.0), at(0.0, 1.0)], stroke);
            painter.circle_filled(at(0.0, 3.8), 1.0, orange);
            "Non enregistré".to_owned()
        };
        response.on_hover_text(hint);
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        let size = self.settings.size;
        let font = FontId::proportional(size);
        let ink = ui.visuals().text_color();
        let height = ui.available_height();
        let id = self.text_id();
        let cursor_before = self.selection(ui.ctx());
        // Copie pour l'annulation, seulement quand quelque chose peut changer.
        let before = ui.input(|i| !i.events.is_empty()).then(|| self.doc.text.clone());

        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let text = RichText::from_buffer(text);
            layout(ui, text, size, ink, wrap)
        };

        egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
            // Environ 65 caractères par ligne, la longueur la plus confortable à lire.
            let width = (size * 32.0).min(ui.available_width() - 48.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            let top = (height * 0.07).round();
            ui.add_space(top);
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                let output = egui::TextEdit::multiline(&mut self.doc.text)
                    .id(id)
                    .font(font.clone())
                    .hint_text(egui::RichText::new("Écrivez…").font(font).color(ui.visuals().weak_text_color()))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_width(width)
                    .min_size(vec2(width, height * 0.45))
                    .layouter(&mut layouter)
                    .show(ui);
                let response = &output.response.response;
                let cursor = self.selection(ui.ctx());
                // Rien d'autre à l'écran : le texte garde toujours le clavier.
                if !response.has_focus() {
                    response.request_focus();
                }
                if response.changed() {
                    if let Some(before) = before {
                        self.history.record(before, cursor_before, true);
                    }
                    self.edited();
                    self.typing = true;
                    // La ligne en cours ne colle jamais au bas de la fenêtre.
                    if let Some(range) = output.cursor_range {
                        let cursor = output
                            .galley
                            .pos_from_cursor(range.primary)
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(cursor.expand2(vec2(0.0, height * 0.25)), None);
                    }
                } else if self.cursor.is_some_and(|c| char_range(c) != char_range(cursor)) {
                    // Le curseur est parti ailleurs : le style choisi pour ici ne vaut plus.
                    self.doc.text.pending = None;
                }
                self.cursor = Some(cursor);

                if let Some(wait) = self.checker.update(self.doc.text.text()) {
                    ui.ctx().request_repaint_after(wait);
                }
                underline(ui, &output.galley, output.galley_pos, self.doc.text.styles());
                underline_faults(ui, &output.galley, output.galley_pos, self.checker.faults());
                // Sur Mac, Ctrl + clic vaut un clic droit.
                let right = response.secondary_clicked()
                    || MAC && response.clicked() && ui.input(|i| i.modifiers.ctrl);
                let pointer = response.interact_pointer_pos().filter(|_| right);
                let clicked = pointer.map(|p| {
                    output.galley.cursor_from_pos(p - output.galley_pos).index.0
                });
                self.corrections(ui, response, clicked);
            });
            ui.add_space(height * 0.4);
        });
    }

    fn status(&self, ui: &mut egui::Ui) {
        // Un message d'erreur reste visible ; le reste s'efface pendant la frappe.
        let quiet = ui.ctx().animate_bool(egui::Id::unique("discret"), self.typing);
        let weak = ui.visuals().weak_text_color();
        let rect = ui.max_rect().shrink2(vec2(20.0, 0.0));
        let font = FontId::proportional(13.0);
        let (left, color) = match &self.message {
            Some(m) => (m.clone(), ui.visuals().text_color()),
            None => (self.doc.title(), weak.gamma_multiply(1.0 - quiet)),
        };
        let faded = weak.gamma_multiply(1.0 - quiet);
        let painter = ui.painter();
        painter.text(rect.left_center(), Align2::LEFT_CENTER, left, font.clone(), color);
        let plural = if self.words > 1 { "s" } else { "" };
        let right = format!("{} mot{plural}   ·   {HELP_KEY} : aide", self.words);
        painter.text(rect.right_center(), Align2::RIGHT_CENTER, right, font, faded);
    }
}

impl eframe::App for Quill {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx, frame);

        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.typing = false;
        }

        let paper = ui.visuals().panel_fill;
        egui::Panel::bottom("bas")
            .exact_size(36.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(paper))
            .show(ui, |ui| self.status(ui));
        egui::Panel::top("haut")
            .exact_size(44.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(paper))
            .show(ui, |ui| self.toolbar(ui));
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(paper))
            .show(ui, |ui| self.page(ui));

        if self.help {
            egui::Window::new("aide")
                .title_bar(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(egui::Frame::popup(ui.style()).inner_margin(28.0))
                .show(&ctx, |ui| {
                    egui::Grid::new("raccourcis").spacing([36.0, 12.0]).show(ui, |ui| {
                        for (keys, what) in HELP {
                            ui.label(*keys);
                            ui.weak(*what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(16.0);
                    ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
                        ui.weak("Votre texte s'enregistre tout seul.");
                        ui.weak("Clic droit sur un mot souligné en rouge : corrections.");
                    });
                });
        }

        if let (Some(first), Some(last)) = (self.first_edit, self.last_edit) {
            let wait = IDLE
                .saturating_sub(last.elapsed())
                .min(MAX_WAIT.saturating_sub(first.elapsed()));
            if wait.is_zero() {
                self.autosave();
            } else {
                ctx.request_repaint_after(wait);
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.autosave() {
            let answer = ask(
                frame,
                "Vos dernières modifications n'ont pas pu être enregistrées.",
                ["Enregistrer sous", "Quitter sans enregistrer", "Annuler"],
            );
            let quit = match answer {
                Answer::First => self.save_as(frame),
                Answer::Second => {
                    self.doc.dirty = false;
                    true
                }
                Answer::Cancel => false,
            };
            if !quit {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }

        let title = format!("{} — Quill", self.doc.title());
        // Comparé à notre copie : redemander le titre à chaque image empêcherait tout repos.
        if self.title != title {
            self.title.clone_from(&title);
            ctx.send_viewport_cmd(ViewportCommand::Title(title));
        }
    }

    /// Cmd+Q ou l'arrêt de l'ordinateur ferment sans passer par la fenêtre : dernière
    /// occasion d'enregistrer. À défaut, une copie de secours rouvrira la prochaine fois.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.autosave() {
            return;
        }
        let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let name = format!("secours-{secs}-{}", self.doc.title());
        if self.doc.save_as(&self.dir.join(name)).is_ok() {
            self.remember();
        }
    }
}

fn char_range(cursor: CCursorRange) -> std::ops::Range<usize> {
    let range = cursor.as_sorted_char_range();
    range.start.0..range.end.0
}

fn format_button(ui: &mut egui::Ui, format: Format, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
    let visuals = ui.visuals();
    let (ink, weak) = (visuals.text_color(), visuals.weak_text_color());
    let color = if active || response.hovered() { ink } else { weak };
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, 6.0, visuals.selection.bg_fill);
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, weak.gamma_multiply(0.18));
    }
    let center = rect.center();
    if let Format::Style(style) = format {
        let letter = if style == BOLD { "G" } else { "S" };
        let format = TextFormat {
            font_id: FontId::proportional(16.0),
            color,
            coords: weight(style),
            ..Default::default()
        };
        let galley = painter.layout_job(LayoutJob::single_section(letter.to_owned(), format));
        painter.galley(center - galley.size() / 2.0, galley, color);
        if style == UNDERLINE {
            let y = center.y + 9.0;
            painter.hline(center.x - 5.0..=center.x + 5.0, y, egui::Stroke::new(1.3, color));
        }
    } else if let Format::Size(_) = format {
        // Un petit A et un grand A, posés sur la même ligne.
        for (x, size) in [(-7.0, 11.0), (4.0, 18.0)] {
            let font = FontId::proportional(size);
            let galley = painter.layout_no_wrap("A".to_owned(), font, color);
            let baseline = galley.rows[0].glyphs[0].pos.y;
            let at = center + vec2(x - galley.size().x / 2.0, 6.0 - baseline);
            painter.galley(at, galley, color);
        }
    } else {
        for (i, half) in [7.0, 4.5, 7.0, 4.5].into_iter().enumerate() {
            let y = center.y - 6.0 + 4.0 * i as f32;
            painter.hline(center.x - half..=center.x + half, y, egui::Stroke::new(1.5, color));
        }
    }
    response
}

fn scale(style: Style) -> f32 {
    TEXT_SIZES.iter().find(|(size, ..)| *size == style & SIZE).map_or(1.0, |(_, _, scale)| *scale)
}

/// Literata est une police variable : le gras n'est qu'un réglage de graisse.
fn weight(style: Style) -> egui::epaint::text::VariationCoords {
    if style & BOLD != 0 {
        egui::epaint::text::VariationCoords::new([(b"wght", 700.0)])
    } else {
        Default::default()
    }
}

fn layout(
    ui: &egui::Ui,
    text: &RichText,
    size: f32,
    ink: Color32,
    wrap: f32,
) -> std::sync::Arc<egui::Galley> {
    let format = |style: Style| {
        let size = size * scale(style);
        TextFormat {
            font_id: FontId::proportional(size),
            color: ink,
            line_height: Some((size * LINE_HEIGHT).round()),
            coords: weight(style),
            ..Default::default()
        }
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    if text.text().is_empty() {
        job.append("", 0.0, format(0));
    }
    for (range, style) in text.runs() {
        job.append(&text.text()[range], 0.0, format(style));
    }
    let mut galley = ui.fonts_mut(|f| f.layout_job(job));
    if text.has_sizes() {
        let page = std::sync::Arc::make_mut(&mut galley);
        for row in &mut page.rows {
            align_baselines(row);
        }
    }
    if text.has_centered() {
        // egui n'aligne qu'un bloc entier : on décale nous-mêmes les lignes à centrer.
        let page = std::sync::Arc::make_mut(&mut galley);
        let mut paragraph = 0;
        page.mesh_bounds = egui::Rect::NOTHING;
        for row in &mut page.rows {
            if text.is_centered(paragraph) {
                row.pos.x += ((wrap - row.row.size.x) / 2.0).max(0.0).round();
            }
            page.mesh_bounds |= row.row.visuals.mesh_bounds.translate(row.pos.to_vec2());
            page.rect.max.x = page.rect.max.x.max(row.pos.x + row.row.size.x);
            paragraph += usize::from(row.ends_with_newline);
        }
    }
    galley
}

/// egui aligne le bas des lettres de tailles différentes ; on les pose sur la même ligne.
fn align_baselines(row: &mut egui::epaint::text::PlacedRow) {
    let tallest = row.glyphs.iter().max_by(|a, b| a.line_height.total_cmp(&b.line_height));
    let Some(baseline) = tallest.map(|g| g.pos.y) else { return };
    if row.glyphs.iter().all(|g| g.pos.y == baseline) {
        return;
    }
    let row = std::sync::Arc::make_mut(&mut row.row);
    let vertices = &mut row.visuals.mesh.vertices;
    for i in 0..row.glyphs.len() {
        let start = row.glyphs[i].first_vertex as usize;
        let next = row.glyphs.get(i + 1).map(|g| g.first_vertex as usize);
        let end = next.unwrap_or(row.visuals.glyph_vertex_range.end);
        let glyph = &mut row.glyphs[i];
        // Un nombre entier de points garde les lettres nettes.
        let shift = (baseline - glyph.pos.y).round();
        glyph.pos.y += shift;
        for vertex in &mut vertices[start..end] {
            vertex.pos.y += shift;
        }
    }
}

/// Les lignes visibles : position du premier caractère, ligne, coin en haut à gauche.
fn visible_rows<'a>(
    ui: &egui::Ui,
    galley: &'a egui::Galley,
    origin: egui::Pos2,
) -> impl Iterator<Item = (usize, &'a egui::epaint::text::PlacedRow, egui::Pos2)> {
    let visible = ui.clip_rect();
    let mut next = 0;
    galley.rows.iter().filter_map(move |row| {
        let start = next;
        next += row.char_count_including_newline().0;
        let rect = row.rect().translate(origin.to_vec2());
        let seen = rect.max.y >= visible.min.y && rect.min.y <= visible.max.y;
        seen.then_some((start, row, rect.min))
    })
}

fn underline(ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2, styles: &[Style]) {
    let ink = ui.visuals().text_color();
    for (start, row, corner) in visible_rows(ui, galley, origin) {
        let styled: Vec<_> = row.glyphs.iter().zip(&styles[start.min(styles.len())..]).collect();
        // Une même suite a la même taille et le même soulignement.
        for run in styled.chunk_by(|(a, i), (b, j)| {
            a.line_height == b.line_height && *i & UNDERLINE == *j & UNDERLINE
        }) {
            let ((first, style), (last, _)) = (run[0], run[run.len() - 1]);
            if style & UNDERLINE != 0 {
                let size = first.line_height / LINE_HEIGHT;
                let y = corner.y + first.pos.y + size * 0.17;
                let stroke = egui::Stroke::new((size / 16.0).max(1.0), ink);
                ui.painter().hline(corner.x + first.pos.x..=corner.x + last.max_x(), y, stroke);
            }
        }
    }
}

/// Souligne les fautes d'un trait ondulé rouge.
fn underline_faults(ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2, faults: &[Fault]) {
    let red = rgb(if ui.visuals().dark_mode { 0xF0_7A_70 } else { 0xC9_30_2C });
    for (start, row, corner) in visible_rows(ui, galley, origin) {
        let end = start + row.glyphs.len();
        for fault in faults.iter().filter(|f| f.range.start < end && f.range.end > start) {
            let (from, to) = (fault.range.start.max(start), fault.range.end.min(end));
            let first = &row.glyphs[from - start];
            let size = first.line_height / LINE_HEIGHT;
            let (step, height) = (size * 0.11, size * 0.05);
            let x = |at: usize| corner.x + row.x_offset((at - start).into());
            let (left, right, y) = (x(from), x(to), corner.y + first.pos.y + size * 0.24);
            let waves = ((right - left) / step).ceil().max(2.0) as usize;
            let points = (0..=waves).map(|i| {
                let side = if i % 2 == 0 { height } else { -height };
                egui::pos2((left + i as f32 * step).min(right), y + side)
            });
            let stroke = egui::Stroke::new((size / 15.0).max(1.0), red);
            ui.painter().line(points.collect(), stroke);
        }
    }
}

/// Retire des événements un appui sur Ctrl (Cmd sur Mac) + `key`, et rend ses modificateurs.
///
/// On lit ceux de l'événement : ceux de l'instant ont pu être relâchés entre-temps.
/// AltGr vaut Ctrl+Alt sous Windows : sans le filtre sur Alt, taper @ ou } en AZERTY
/// déclencherait des raccourcis.
fn take_command(events: &mut Vec<egui::Event>, key: Key) -> Option<Modifiers> {
    let mut found = None;
    events.retain(|event| match event {
        egui::Event::Key { key: k, pressed: true, modifiers, .. }
            if *k == key && modifiers.command && !modifiers.alt =>
        {
            found = Some(*modifiers);
            false
        }
        _ => true,
    });
    found
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let literata = egui::FontData::from_static(include_bytes!("../assets/Literata.ttf"));
    fonts.font_data.insert("literata".into(), literata.into());
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "literata".into());
    ctx.set_fonts(fonts);
    // Ctrl + et − règlent la taille du texte, pas l'échelle de toute la fenêtre.
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        // Cliquer sur un bouton ne doit pas faire perdre la sélection du texte.
        o.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never;
    });

    let themes = [
        (egui::Theme::Light, 0xFA_F8_F3, 0x2B_29_26, 0x77_72_6A, 0xD9_E4_EC),
        (egui::Theme::Dark, 0x1B_1B_1A, 0xD2_CE_C5, 0x8C_88_80, 0x38_48_54),
    ];
    for (theme, paper, ink, weak, selection) in themes {
        ctx.style_mut_of(theme, |s| {
            let v = &mut s.visuals;
            v.panel_fill = rgb(paper);
            v.window_fill = rgb(paper);
            v.override_text_color = Some(rgb(ink));
            v.weak_text_color = Some(rgb(weak));
            v.selection.bg_fill = rgb(selection);
            v.selection.stroke.color = rgb(ink);
            v.text_cursor.stroke = egui::Stroke::new(2.0, rgb(ink));
        });
    }
}

fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

fn open_error(path: &Path, e: &std::io::Error) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    if e.kind() == std::io::ErrorKind::InvalidData {
        format!("{name} n'est pas un fichier texte UTF-8.")
    } else {
        format!("Impossible d'ouvrir {name} : {e}")
    }
}

fn dialog(frame: &eframe::Frame) -> rfd::FileDialog {
    rfd::FileDialog::new().set_parent(frame)
}

fn open_dialog(frame: &eframe::Frame) -> rfd::FileDialog {
    // macOS ne connaît pas « * » : sans filtre, tout y est déjà proposé.
    if MAC {
        dialog(frame)
    } else {
        save_dialog(frame)
    }
}

fn save_dialog(frame: &eframe::Frame) -> rfd::FileDialog {
    let dialog = dialog(frame).add_filter("Texte", &["txt", "md"]);
    if MAC { dialog } else { dialog.add_filter("Tous les fichiers", &["*"]) }
}

enum Answer {
    First,
    Second,
    Cancel,
}

fn ask(frame: &eframe::Frame, question: &str, [first, second, cancel]: [&str; 3]) -> Answer {
    use rfd::{MessageButtons, MessageDialogResult as R};
    let result = rfd::MessageDialog::new()
        .set_parent(frame)
        .set_title("Quill")
        .set_description(question)
        .set_buttons(MessageButtons::YesNoCancelCustom(first.into(), second.into(), cancel.into()))
        .show();
    match result {
        R::Yes => Answer::First,
        R::No => Answer::Second,
        R::Custom(s) if s == first => Answer::First,
        R::Custom(s) if s == second => Answer::Second,
        _ => Answer::Cancel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn command_keeps_the_modifiers_of_the_key_press() {
        let save_as = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut events = vec![press(Key::S, save_as), press(Key::A, Modifiers::NONE)];
        assert!(take_command(&mut events, Key::S).is_some_and(|m| m.shift));
        assert!(take_command(&mut events, Key::S).is_none());
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn alt_gr_is_not_a_shortcut() {
        let mut events = vec![press(Key::Num0, Modifiers::COMMAND | Modifiers::ALT)];
        assert!(take_command(&mut events, Key::Num0).is_none());
        assert_eq!(events.len(), 1);
    }
}
