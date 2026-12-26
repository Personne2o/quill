# Quill

Une page, votre texte, rien d'autre. Écrite en Rust avec [egui](https://github.com/emilk/egui).

- Le texte s'enregistre tout seul, moins d'une seconde après la dernière frappe.
- Sans nom de fichier, il est gardé comme brouillon et revient à la prochaine ouverture.
- Fichiers `.txt` et `.md` ordinaires, en UTF-8.
- Gras, centré et souligné : trois boutons en haut à gauche. Le fichier les garde en Markdown
  (`**gras**`, `<u>souligné</u>`, `<center>centré</center>`) ; sans mise en forme, c'est du texte pur.
- En haut à droite, une coche verte indique que le texte est enregistré.
- Le nom du fichier et le nombre de mots s'effacent pendant la frappe ; bougez la souris pour les revoir.

Sur Mac, remplacez Ctrl par Cmd. Aide : Cmd + I. Plein écran : Ctrl + Cmd + F. Rétablir : Cmd + Maj + Z.

| Raccourci | Action |
|---|---|
| Ctrl + N / O | Nouveau texte / ouvrir |
| Ctrl + S | Enregistrer (donne un nom au brouillon) |
| Ctrl + Maj + S | Enregistrer sous |
| Ctrl + Z / Y | Annuler / rétablir |
| Ctrl + B / E / U | Gras / centrer / souligner |
| Ctrl + D | Clair / sombre |
| Ctrl + + / − / 0 | Taille du texte |
| F11 | Plein écran |
| F1 | Aide |

Le brouillon et les réglages sont dans `%APPDATA%\Quill` (Windows), `~/Library/Application Support/Quill` (Mac) ou `~/.local/share/Quill` (Linux).

## Compiler

Avec [Rust](https://rustup.rs) installé : `cargo build --release`. Le programme est dans `target/release/`.
Tests : `cargo test`.

La police Literata (`assets/`) est distribuée sous licence SIL OFL 1.1.

Sur Mac, `macos/creer-app.sh target/release/quill .` assemble ensuite `Quill.app`.
Pour une puce Intel depuis un autre type de Mac : `cargo build --release --target x86_64-apple-darwin`.
