//! Spell check for the texts in a project, without the internet.
//!
//! Three English dictionaries come with the program. More are found on their own when this computer has them
//! (Linux keeps them in /usr/share/hunspell), or can be added from a file: a .dic with its .aff next to it, or a
//! dictionary for LibreOffice (.oxt). Those are all the same free kind, for "Hunspell".

use crate::app::{App, Pick};
use crate::geom::*;
use crate::model::{Shape, ShapeKind};
use crate::settings::Settings;
use egui::{vec2, Color32, RichText, Stroke};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What is saved in the settings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SpellSettings {
    /// Red lines under wrong words.
    pub on: bool,
    /// The language, such as "en_AU". Empty: this computer's own.
    pub lang: String,
    /// Words the user has added.
    pub words: Vec<String>,
}

impl Default for SpellSettings {
    fn default() -> Self {
        SpellSettings { on: true, lang: String::new(), words: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Source {
    /// In the program (its name in english.zip).
    Built(&'static str),
    Files { aff: PathBuf, dic: PathBuf },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Language {
    pub id: String,
    pub name: String,
    source: Source,
}

static ENGLISH: &[u8] = include_bytes!("../assets/dict/english.zip");
const BUILT: [&str; 3] = ["en_AU", "en_GB", "en_US"];

/// A language's name in English, from its code.
fn name_of(id: &str) -> String {
    let known = match id {
        "en_AU" => "Australian English",
        "en_GB" => "British English",
        "en_US" => "American English",
        "en_CA" => "Canadian English",
        "en_ZA" => "South African English",
        "en_NZ" => "New Zealand English",
        "pt_BR" => "Portuguese (Brazil)",
        "pt_PT" => "Portuguese (Portugal)",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let (lang, place) = id.split_once('_').unwrap_or((id, ""));
    let lang = match lang {
        "en" => "English",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "nl" => "Dutch",
        "pt" => "Portuguese",
        "pl" => "Polish",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "cs" => "Czech",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "hr" => "Croatian",
        "sr" => "Serbian",
        "bg" => "Bulgarian",
        "ro" => "Romanian",
        "hu" => "Hungarian",
        "sv" => "Swedish",
        "da" => "Danish",
        "nb" => "Norwegian (Bokm\u{e5}l)",
        "nn" => "Norwegian (Nynorsk)",
        "fi" => "Finnish",
        "et" => "Estonian",
        "lv" => "Latvian",
        "lt" => "Lithuanian",
        "el" => "Greek",
        "tr" => "Turkish",
        "vi" => "Vietnamese",
        "id" => "Indonesian",
        "af" => "Afrikaans",
        "ca" => "Catalan",
        "gl" => "Galician",
        "eu" => "Basque",
        "is" => "Icelandic",
        "ga" => "Irish",
        "cy" => "Welsh",
        _ => return id.replace('_', "-"),
    };
    if place.is_empty() || place.eq_ignore_ascii_case(id.split('_').next().unwrap_or("")) { lang.into() } else { format!("{lang} ({place})") }
}

/// Where added dictionaries are kept.
fn own_folder() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", "LaserCraft", "LaserCraft").map(|p| p.data_dir().join("dictionaries"))
}

/// Every pair of .aff and .dic files in a folder.
fn in_folder(dir: &Path, out: &mut Vec<Language>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut found: Vec<PathBuf> = list.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "dic")).collect();
    found.sort();
    for dic in found {
        let aff = dic.with_extension("aff");
        let Some(id) = dic.file_stem().map(|s| s.to_string_lossy().replace('-', "_")) else { continue };
        // (hyphenation patterns and thesaurus files can lie there too)
        if aff.is_file() && !id.starts_with("hyph") && !out.iter().any(|l| l.id == id) {
            out.push(Language { name: name_of(&id), id, source: Source::Files { aff, dic } });
        }
    }
}

/// The dictionaries there are: added ones first, then the built-in ones, then this computer's.
pub fn languages() -> Vec<Language> {
    let mut out = Vec::new();
    if let Some(d) = own_folder() {
        in_folder(&d, &mut out);
    }
    for id in BUILT {
        if !out.iter().any(|l: &Language| l.id == id) {
            out.push(Language { id: id.into(), name: name_of(id), source: Source::Built(id) });
        }
    }
    #[cfg(not(any(target_arch = "wasm32", test)))]
    for d in ["/usr/share/hunspell", "/usr/share/myspell", "/usr/share/myspell/dicts", "/Library/Spelling"] {
        in_folder(Path::new(d), &mut out);
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The dictionary for a computer set to this language (as in LANG): the same, a near one, or none.
fn best_for(locale: &str, have: &[Language]) -> Option<String> {
    let id = locale.split(['.', '@']).next().unwrap_or("").replace('-', "_");
    let has = |id: &str| have.iter().any(|l| l.id == id);
    if has(&id) {
        return Some(id);
    }
    let lang = id.split('_').next().unwrap_or("");
    match lang {
        "" | "C" | "POSIX" => Some("en_US".into()),
        // most of the world's English is spelled the British way
        "en" => Some(if id == "en" || id == "en_PH" { "en_US" } else { "en_GB" }.into()),
        _ => have.iter().find(|l| l.id.split('_').next() == Some(lang)).map(|l| l.id.clone()),
    }
}

fn computer_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or_default()
}

/// The text of a dictionary file, whatever its letters are coded in (the .aff says so in its SET line).
fn decode(bytes: &[u8], set: Option<&str>) -> String {
    let coding = match set.map(|s| s.to_ascii_uppercase()).as_deref() {
        None | Some("UTF-8" | "UTF8") => encoding_rs::UTF_8,
        Some(s) => {
            // "ISO8859-1" is what these files call ISO-8859-1, "microsoft-cp1251" is windows-1251
            let s = s.replace("ISO8859", "ISO-8859").replace("MICROSOFT-CP", "WINDOWS-");
            encoding_rs::Encoding::for_label(s.as_bytes()).unwrap_or(encoding_rs::UTF_8)
        }
    };
    coding.decode(bytes).0.trim_start_matches('\u{feff}').to_string()
}

fn load_from(aff: &[u8], dic: &[u8]) -> Result<spellbook::Dictionary, String> {
    let plain = String::from_utf8_lossy(aff);
    let set = plain.lines().find_map(|l| l.trim_start_matches('\u{feff}').strip_prefix("SET ")).map(|s| s.trim().to_string());
    let aff: String = decode(aff, set.as_deref()).lines().map(|l| if l.starts_with("SET ") { "SET UTF-8\n".to_string() } else { format!("{l}\n") }).collect();
    let dic = decode(dic, set.as_deref());
    // (a damaged file must not take the program down)
    std::panic::catch_unwind(|| spellbook::Dictionary::new(&aff, &dic)).map_err(|_| "it is damaged".to_string())?.map_err(|e| e.to_string())
}

fn from_zip(zip: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| e.to_string())?;
    let mut f = z.by_name(name).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    f.by_ref().take(64 << 20).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn load(l: &Language) -> Result<spellbook::Dictionary, String> {
    match &l.source {
        Source::Built(id) => load_from(&from_zip(ENGLISH, &format!("{id}.aff"))?, &from_zip(ENGLISH, &format!("{id}.dic"))?),
        Source::Files { aff, dic } => load_from(&std::fs::read(aff).map_err(|e| e.to_string())?, &std::fs::read(dic).map_err(|e| e.to_string())?),
    }
}

/// Keep a dictionary the user picked. Returns the languages in it.
pub fn add_file(name: &str, bytes: &[u8], path: Option<&Path>, to: &Path) -> Result<Vec<String>, String> {
    let lower = name.to_ascii_lowercase();
    let mut pairs: Vec<(String, Vec<u8>, Vec<u8>)> = Vec::new();
    if lower.ends_with(".oxt") || lower.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "This file can't be read.".to_string())?;
        let names: Vec<String> = (0..z.len()).filter_map(|i| z.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string()))).collect();
        for dic in names.iter().filter(|n| n.to_ascii_lowercase().ends_with(".dic")) {
            let stem = &dic[..dic.len() - 4];
            if let Some(aff) = names.iter().find(|n| n.to_ascii_lowercase() == format!("{}.aff", stem.to_ascii_lowercase())) {
                let id = stem.rsplit(['/', '\\']).next().unwrap_or(stem).to_string();
                pairs.push((id, from_zip(bytes, aff)?, from_zip(bytes, dic)?));
            }
        }
    } else {
        let p = path.ok_or("Choose a LibreOffice dictionary (.oxt).")?;
        let (aff, dic) = (p.with_extension("aff"), p.with_extension("dic"));
        let read = |f: &Path| std::fs::read(f).map_err(|_| format!("A dictionary is two files. Put {} in the same folder, then try again.", f.file_name().unwrap_or_default().to_string_lossy()));
        pairs.push((p.file_stem().unwrap_or_default().to_string_lossy().to_string(), read(&aff)?, read(&dic)?));
    }
    if pairs.is_empty() {
        return Err("There is no spelling dictionary in this file.".into());
    }
    let mut out = Vec::new();
    for (id, aff, dic) in pairs {
        let id: String = id.replace('-', "_").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect();
        if id.is_empty() || id.starts_with("hyph") {
            continue;
        }
        load_from(&aff, &dic).map_err(|e| format!("The dictionary can't be used: {e}."))?;
        std::fs::create_dir_all(to).and_then(|_| std::fs::write(to.join(format!("{id}.aff")), &aff)).and_then(|_| std::fs::write(to.join(format!("{id}.dic")), &dic)).map_err(|e| format!("The dictionary can't be saved: {e}"))?;
        out.push(id);
    }
    if out.is_empty() { Err("There is no spelling dictionary in this file.".into()) } else { Ok(out) }
}

// ---------------------------------------------------------------------------------------------------------
// Words

/// The words of a text that a dictionary can judge (byte ranges). Left out: numbers and anything with a digit in it,
/// single letters, web and mail addresses, and (`fields`) places that are filled in, such as {Name} and %0.
pub fn words(text: &str, fields: bool) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut hide = vec![false; text.len()];
    if fields {
        let mut open = None;
        for (i, c) in text.char_indices() {
            match c {
                '{' => open = Some(i),
                '}' => {
                    if let Some(o) = open.take() {
                        hide[o..=i].fill(true);
                    }
                }
                _ => {}
            }
        }
    }
    let mut start = 0;
    for chunk in text.split(char::is_whitespace) {
        let at = start;
        start += chunk.len();
        // step over the one space (or line end) that split here
        start += text[start..].chars().next().map(|c| c.len_utf8()).unwrap_or(0);
        if chunk.contains('@') || chunk.contains("://") || chunk.starts_with("www.") {
            continue;
        }
        let mut word: Option<usize> = None;
        let chars: Vec<(usize, char)> = chunk.char_indices().chain([(chunk.len(), ' ')]).collect();
        for (k, &(i, c)) in chars.iter().enumerate() {
            let quote = matches!(c, '\'' | '\u{2019}') && word.is_some() && chars.get(k + 1).is_some_and(|n| n.1.is_alphabetic());
            // letters, the marks on them, and digits (to tell that it isn't a plain word)
            let part = (c.is_alphanumeric() || matches!(c as u32, 0x300..=0x36f) || quote) && !hide.get(at + i).copied().unwrap_or(false);
            match (part, word) {
                (true, None) => word = Some(i),
                (false, Some(w)) => {
                    let s = &chunk[w..i];
                    if s.chars().count() > 1 && !s.chars().any(|c| c.is_numeric()) {
                        out.push(at + w..at + i);
                    }
                    word = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// The dictionary in use, and what has been looked up.
#[derive(Default)]
pub struct Speller {
    /// The language it is for, and the dictionary (or why there is none).
    dict: Option<(String, Result<spellbook::Dictionary, String>)>,
    pub languages: Option<Vec<Language>>,
    known: HashMap<String, bool>,
    ideas: HashMap<String, Vec<String>>,
    /// Words to leave alone until the program closes.
    ignored: HashSet<String>,
    /// Goes up when an answer can have changed.
    version: u64,
    marks: Option<((u64, u64), Vec<[P2; 2]>)>,
    count: Option<((u64, u64, usize), usize)>,
}

impl Speller {
    pub fn list(&mut self) -> &[Language] {
        self.languages.get_or_insert_with(languages)
    }

    /// The language that's used: the chosen one, or this computer's.
    pub fn current(&mut self, set: &SpellSettings) -> Option<String> {
        let have = self.list();
        if have.iter().any(|l| l.id == set.lang) {
            return Some(set.lang.clone());
        }
        best_for(&computer_language(), have)
    }

    fn dictionary(&mut self, set: &SpellSettings) -> Option<&spellbook::Dictionary> {
        let id = self.current(set)?;
        if self.dict.as_ref().is_none_or(|(i, _)| *i != id) {
            let l = self.list().iter().find(|l| l.id == id).cloned()?;
            self.dict = Some((id, load(&l)));
            self.forget();
        }
        self.dict.as_ref().and_then(|(_, d)| d.as_ref().ok())
    }

    /// Why the chosen dictionary can't be used.
    pub fn problem(&self) -> Option<String> {
        self.dict.as_ref().and_then(|(_, d)| d.as_ref().err().cloned())
    }

    fn forget(&mut self) {
        self.known.clear();
        self.ideas.clear();
        self.version += 1;
    }

    fn plain(word: &str) -> String {
        word.replace('\u{2019}', "'")
    }

    pub fn right(&mut self, word: &str, set: &SpellSettings) -> bool {
        let w = Self::plain(word);
        if let Some(k) = self.known.get(&w) {
            return *k;
        }
        let low = w.to_lowercase();
        let mine = self.ignored.contains(&low) || set.words.iter().any(|m| m.to_lowercase() == low || low.strip_suffix("'s") == Some(&m.to_lowercase()));
        let Some(d) = self.dictionary(set) else { return true };
        let ok = mine || d.check(&w);
        self.known.insert(w, ok);
        ok
    }

    /// The wrong words of a text.
    pub fn wrong(&mut self, text: &str, fields: bool, set: &SpellSettings) -> Vec<Range<usize>> {
        words(text, fields).into_iter().filter(|r| !self.right(&text[r.clone()], set)).collect()
    }

    /// Words it could be, the likeliest first.
    pub fn ideas(&mut self, word: &str, set: &SpellSettings) -> Vec<String> {
        let w = Self::plain(word);
        if let Some(i) = self.ideas.get(&w) {
            return i.clone();
        }
        let mut out = Vec::new();
        if let Some(d) = self.dictionary(set) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.suggest(&w, &mut out)));
        }
        out.truncate(6);
        self.ideas.insert(w, out.clone());
        out
    }

    fn ignore(&mut self, word: &str) {
        self.ignored.insert(Self::plain(word).to_lowercase());
        self.forget();
    }
}

/// A wrong word somewhere in the project.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Where the text is: the shape, then the place in each group.
    pub path: Vec<usize>,
    pub at: Range<usize>,
    pub word: String,
}

fn each_text<'a>(shapes: &'a [Shape], path: &mut Vec<usize>, f: &mut dyn FnMut(&[usize], &'a Shape)) {
    for (i, s) in shapes.iter().enumerate() {
        path.push(i);
        match &s.kind {
            ShapeKind::Text { .. } => f(path, s),
            ShapeKind::Group(ch) => each_text(ch, path, f),
            _ => {}
        }
        path.pop();
    }
}

impl App {
    /// Every wrong word in the project, or only on one artboard.
    pub fn misspelled(&mut self, board: Option<usize>) -> Vec<Found> {
        let mut texts: Vec<(Vec<usize>, String, bool)> = Vec::new();
        each_text(&self.doc.shapes, &mut Vec::new(), &mut |p, s| {
            if let ShapeKind::Text { text, style, .. } = &s.kind {
                texts.push((p.to_vec(), text.clone(), style.variable));
            }
        });
        if let Some(b) = board {
            texts.retain(|t| self.doc.board_of(&self.doc.shapes[t.0[0]].bbox()) == Some(b));
        }
        let mut out = Vec::new();
        for (path, text, fields) in texts {
            for at in self.spell.wrong(&text, fields, &self.settings.spell) {
                out.push(Found { path: path.clone(), word: text[at.clone()].to_string(), at });
            }
        }
        out
    }

    /// How many wrong words there are on the selected artboard (0 when the check is off).
    pub fn misspelled_here(&mut self) -> usize {
        if !self.settings.spell.on {
            return 0;
        }
        let key = (self.rev, self.spell.version, self.doc.board);
        if let Some((k, n)) = &self.spell.count {
            if *k == key {
                return *n;
            }
        }
        let n = self.misspelled(Some(self.doc.board)).len();
        // (looking words up can load the dictionary, which counts as a change)
        self.spell.count = Some(((self.rev, self.spell.version, self.doc.board), n));
        n
    }

    /// Put another word in the place of a wrong one, here or everywhere in the project.
    pub fn respell(&mut self, f: &Found, with: &str, everywhere: bool) {
        let list: Vec<Found> = if everywhere { self.misspelled(None).into_iter().filter(|o| o.word == f.word).collect() } else { vec![f.clone()] };
        self.checkpoint();
        // from the end of each text, so the places before it stay right
        for o in list.iter().rev() {
            let Some((first, rest)) = o.path.split_first() else { continue };
            let mut s = self.doc.shapes.get_mut(*first);
            for k in rest {
                s = match s.map(|s| &mut s.kind) {
                    Some(ShapeKind::Group(ch)) => ch.get_mut(*k),
                    _ => None,
                };
            }
            if let Some(ShapeKind::Text { text, backup, .. }) = s.map(|s| &mut s.kind) {
                if text.get(o.at.clone()) == Some(o.word.as_str()) {
                    text.replace_range(o.at.clone(), with);
                    *backup = None;
                }
            }
        }
        self.touch();
    }

    pub fn add_word(&mut self, word: &str, now: f64) {
        let w = Speller::plain(word);
        let w = w.strip_suffix("'s").unwrap_or(&w).to_string();
        if !self.settings.spell.words.contains(&w) {
            self.settings.spell.words.push(w);
            self.settings.spell.words.sort_by_key(|w| w.to_lowercase());
        }
        self.spell.forget();
        self.save_settings(now);
    }

    /// A dictionary file was picked.
    pub fn add_dictionary(&mut self, name: &str, bytes: &[u8], path: Option<&Path>, now: f64) {
        let Some(to) = own_folder() else { return self.error("There is no folder to keep the dictionary in.", now) };
        match add_file(name, bytes, path, &to) {
            Ok(ids) => {
                self.spell.languages = None;
                self.spell.dict = None;
                self.settings.spell.lang = ids[0].clone();
                self.spell.forget();
                self.save_settings(now);
                self.toast(format!("Added {}.", ids.iter().map(|i| name_of(i)).collect::<Vec<_>>().join(", ")), now);
            }
            Err(e) => self.error(e, now),
        }
    }

    /// Where to draw red lines on the artboards.
    fn wrong_lines(&mut self) -> &[[P2; 2]] {
        let key = (self.rev, self.spell.version);
        if self.spell.marks.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut lines = Vec::new();
            let mut texts: Vec<(Xform, Shape)> = Vec::new();
            for s in &self.doc.shapes {
                let mut leaves = Vec::new();
                s.leaves(Xform::IDENTITY, &mut leaves);
                texts.extend(leaves.into_iter().filter(|(l, _)| matches!(l.kind, ShapeKind::Text { .. })).map(|(l, x)| (x, l)));
            }
            for (x, s) in texts {
                let ShapeKind::Text { text, font, height, style, .. } = &s.kind else { continue };
                // (a text on a curve, bent, or filled in while burning isn't where these lines would be)
                if style.path.is_some() || style.warp.is_some() || style.variable {
                    continue;
                }
                let wrong = self.spell.wrong(text, false, &self.settings.spell);
                if !wrong.is_empty() {
                    lines.extend(crate::text::word_lines(text, font, *height, style, &wrong).into_iter().map(|l| l.map(|p| x.apply(p))));
                }
            }
            self.spell.marks = Some(((self.rev, self.spell.version), lines));
        }
        self.spell.marks.as_ref().map(|m| m.1.as_slice()).unwrap_or_default()
    }
}

pub const WRONG: Color32 = Color32::from_rgb(220, 40, 40);

/// Red wavy lines under wrong words on the artboards. They're only on the screen and never burn.
pub fn draw(app: &mut App, painter: &egui::Painter, to: &dyn Fn(P2) -> egui::Pos2) {
    if !app.settings.spell.on || app.preview_on {
        return;
    }
    for [a, b] in app.wrong_lines() {
        let (a, b) = (to(*a), to(*b));
        let d = b - a;
        let len = d.length();
        if !(6.0..=20_000.0).contains(&len) {
            continue;
        }
        let (along, side) = (d / len, vec2(-d.y, d.x) / len * 1.6);
        let n = (len / 3.5).ceil().min(3000.0) as usize;
        let pts = (0..=n).map(|k| a + along * (len * k as f32 / n as f32) + if k % 2 == 0 { side } else { -side }).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.3, WRONG)));
    }
}

/// The text box in Properties, with a red line under wrong words.
pub fn text_box(ui: &mut egui::Ui, text: &mut String, wrong: &[Range<usize>], seen: &str) -> egui::Response {
    let ink = ui.visuals().text_color();
    let mut layout = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let t = buf.as_str();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let plain = egui::TextFormat { font_id: font.clone(), color: ink, ..Default::default() };
        let marked = egui::TextFormat { underline: Stroke::new(1.5, WRONG), ..plain.clone() };
        let mut job = egui::text::LayoutJob::default();
        let mut at = 0;
        // (while typing, the words are checked a moment later: only mark a text that was checked)
        for r in wrong.iter().filter(|_| t == seen) {
            job.append(&t[at..r.start], 0.0, plain.clone());
            job.append(&t[r.clone()], 0.0, marked.clone());
            at = r.end;
        }
        job.append(&t[at..], 0.0, plain);
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY).layouter(&mut layout))
}

/// What to do with a wrong word.
pub enum Fix {
    With(String),
    Add,
    Ignore,
}

/// A wrong word and what it could be. `None` until something is chosen. `show` (with how often the word is there)
/// adds a button to go to the text.
fn choices(ui: &mut egui::Ui, word: &str, ideas: &[String], show: Option<(&mut bool, usize)>) -> Option<Fix> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(word).color(WRONG).strong());
        for i in ideas.iter().take(4) {
            if ui.button(i).on_hover_text("Use this word").clicked() {
                out = Some(Fix::With(i.clone()));
            }
        }
        if ideas.is_empty() {
            ui.label(RichText::new("no suggestions").weak());
        }
        ui.menu_button("\u{2026}", |ui| {
            for i in ideas.iter().skip(4) {
                if ui.button(i).clicked() {
                    out = Some(Fix::With(i.clone()));
                    ui.close();
                }
            }
            if ui.button("Add to my words").on_hover_text("This word is right: never mark it again").clicked() {
                out = Some(Fix::Add);
                ui.close();
            }
            if ui.button("Ignore for now").on_hover_text("Until you close LaserCraft").clicked() {
                out = Some(Fix::Ignore);
                ui.close();
            }
        });
        if let Some((show, n)) = show {
            *show = ui.button("Show").on_hover_text("Go to this text").clicked();
            if n > 1 {
                ui.label(RichText::new(format!("{n} times")).weak()).on_hover_text("A word you choose is used in all of them");
            }
        }
    });
    out
}

/// Under the text box: the wrong words of this text. True when the text was changed; a word to add to the user's
/// own is put in `add`.
pub fn under_box(ui: &mut egui::Ui, text: &mut String, wrong: &[Range<usize>], spell: &mut Speller, set: &Settings, add: &mut Option<String>) -> bool {
    let mut seen = HashSet::new();
    for r in wrong {
        let Some(word) = text.get(r.clone()).map(str::to_string) else { break };
        if seen.len() == 4 || !seen.insert(word.clone()) {
            continue;
        }
        let ideas = spell.ideas(&word, &set.spell);
        match choices(ui, &word, &ideas, None) {
            Some(Fix::With(new)) => {
                text.replace_range(r.clone(), &new);
                return true;
            }
            Some(Fix::Add) => {
                *add = Some(word);
                return false;
            }
            Some(Fix::Ignore) => {
                spell.ignore(&word);
                return false;
            }
            None => {}
        }
    }
    false
}

/// The Check Spelling window: every wrong word in the project, the language, and the user's own words.
pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.win_spell {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut save = false;
    let mut act: Option<(Found, Fix, bool)> = None;
    let mut show: Option<Found> = None;
    let mut pick = false;
    let current = app.spell.current(&app.settings.spell);
    let langs = app.spell.list().to_vec();
    let found = app.misspelled(None);
    let mut words: Vec<(Found, usize)> = Vec::new();
    for f in found {
        match words.iter_mut().find(|(o, _)| o.word == f.word) {
            Some(o) => o.1 += 1,
            None => words.push((f, 1)),
        }
    }
    let ideas: Vec<Vec<String>> = words.iter().take(60).map(|(f, _)| app.spell.ideas(&f.word, &app.settings.spell)).collect();
    let problem = app.spell.problem();
    egui::Window::new("Check Spelling").open(&mut open).default_width(430.0).max_height(crate::dialogs::fit_h(ctx)).max_width(crate::dialogs::fit_w(ctx)).show(ctx, |ui| {
        let s = &mut app.settings.spell;
        ui.horizontal(|ui| {
            ui.label("Language");
            let shown = langs.iter().find(|l| Some(&l.id) == current.as_ref()).map(|l| l.name.clone()).unwrap_or_else(|| "none".into());
            egui::ComboBox::from_id_salt("spell_lang").selected_text(shown).width(190.0).show_ui(ui, |ui| {
                for l in &langs {
                    if ui.selectable_label(Some(&l.id) == current.as_ref(), &l.name).clicked() {
                        s.lang = l.id.clone();
                        save = true;
                    }
                }
            });
            pick = ui.button("Add a dictionary\u{2026}").on_hover_text("From a file: a free LibreOffice dictionary (.oxt), or a .dic file with its .aff file next to it").clicked();
        });
        save |= ui.checkbox(&mut s.on, "Red lines under wrong words").on_hover_text("Only on the screen: they never burn").changed();
        if let Some(p) = &problem {
            ui.colored_label(WRONG, format!("This dictionary can't be used: {p}."));
        } else if current.is_none() {
            ui.label("There is no dictionary for this computer's language yet. Choose one, or add one from a file.");
        }
        ui.separator();
        if words.is_empty() {
            ui.label(if current.is_none() { "" } else { "No wrong words in this project." });
        }
        egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
            for ((f, n), ideas) in words.iter().zip(&ideas) {
                let mut go = false;
                if let Some(x) = choices(ui, &f.word, ideas, Some((&mut go, *n))) {
                    act = Some((f.clone(), x, true));
                }
                if go {
                    show = Some(f.clone());
                }
                ui.add_space(4.0);
            }
        });
        if !s.words.is_empty() {
            egui::CollapsingHeader::new(format!("My words ({})", s.words.len())).id_salt("my_words").show(ui, |ui| {
                let mut gone = None;
                ui.horizontal_wrapped(|ui| {
                    for (i, w) in s.words.iter().enumerate() {
                        if ui.button(format!("{w}  \u{d7}")).on_hover_text("Take this word off the list").clicked() {
                            gone = Some(i);
                        }
                    }
                });
                if let Some(i) = gone {
                    s.words.remove(i);
                    save = true;
                }
            });
        }
    });
    if save {
        app.spell.forget();
        app.save_settings(now);
    }
    if let Some((f, x, all)) = act {
        match x {
            Fix::With(w) => app.respell(&f, &w, all),
            Fix::Add => app.add_word(&f.word, now),
            Fix::Ignore => app.spell.ignore(&f.word),
        }
    }
    if let Some(f) = show {
        let i = f.path[0];
        if let Some(b) = app.doc.board_of(&app.doc.shapes[i].bbox()) {
            app.pick_board(b);
        }
        app.sel = vec![i];
        app.set_tool(crate::app::Tool::Select);
        let b = app.doc.shapes[i].bbox();
        app.canvas.pending_fit = Some(b.expand(b.width().max(b.height()) * 0.8));
        app.open_panel(crate::app::SideTab::Properties);
    }
    if pick {
        app.pick_file(Pick::Dictionary, "Dictionaries (.oxt, .dic)", &["oxt", "dic", "aff", "zip"], now);
    }
    app.win_spell &= open;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn set(lang: &str) -> SpellSettings {
        SpellSettings { lang: lang.into(), ..Default::default() }
    }
    fn wrong(text: &str, lang: &str) -> Vec<String> {
        Speller::default().wrong(text, false, &set(lang)).into_iter().map(|r| text[r].to_string()).collect()
    }

    #[test]
    fn each_kind_of_english_has_its_own_spelling() {
        assert_eq!(wrong("Colour the centre grey", "en_US"), ["Colour", "centre", "grey"]);
        assert!(wrong("Colour the centre, organise it", "en_AU").is_empty());
        assert!(wrong("Colour the centre, organise it", "en_GB").is_empty());
        assert!(wrong("Color the center", "en_US").is_empty());
        assert_eq!(wrong("Color the center", "en_AU"), ["Color", "center"]);
        // capitals, and a word that is wrong everywhere
        for l in BUILT {
            assert_eq!(wrong("HAPPY BIRTHDAY, you recieve a gift", l), ["recieve"], "{l}");
        }
    }

    #[test]
    fn it_finds_the_word_that_was_meant() {
        let mut s = Speller::default();
        for (w, right) in [("recieve", "receive"), ("Birhtday", "Birthday"), ("Congradulations", "Congratulations")] {
            let ideas = s.ideas(w, &set("en_AU"));
            assert!(ideas.iter().take(4).any(|i| i == right), "{w}: {ideas:?}");
        }
    }

    #[test]
    fn numbers_addresses_and_fields_are_left_alone() {
        let list = |t: &str, f: bool| words(t, f).into_iter().map(|r| t[r].to_string()).collect::<Vec<_>>();
        assert_eq!(list("Don\u{2019}t cut 3mm at A5, ok? it's x", false), ["Don\u{2019}t", "cut", "at", "ok", "it's"]);
        assert_eq!(list("see www.exmple.com or me@exmple.com  'quoted' caf\u{e9}\nnext-line", false), ["see", "or", "quoted", "caf\u{e9}", "next", "line"]);
        assert_eq!(list("Dear {Nmae} number %0", true), ["Dear", "number"]);
        assert_eq!(list("Dear {Nmae}", false), ["Dear", "Nmae"]);
        assert!(words("", false).is_empty());
    }

    #[test]
    fn the_computers_language_picks_the_dictionary() {
        let have = [languages(), vec![Language { id: "de_DE".into(), name: "German".into(), source: Source::Built("x") }]].concat();
        let b = |l: &str| best_for(l, &have);
        assert_eq!(b("en_AU.UTF-8").as_deref(), Some("en_AU"));
        assert_eq!(b("en_NZ.UTF-8").as_deref(), Some("en_GB"));
        assert_eq!(b("C.UTF-8").as_deref(), Some("en_US"));
        assert_eq!(b("").as_deref(), Some("en_US"));
        assert_eq!(b("de_AT.UTF-8").as_deref(), Some("de_DE"));
        // no red lines under everything in a language there is no dictionary for
        assert_eq!(b("fr_FR.UTF-8"), None);
        assert_eq!((name_of("de_DE").as_str(), name_of("de_AT").as_str(), name_of("xx_YY").as_str()), ("German", "German (AT)", "xx-YY"));
    }

    fn text(t: &str, at: P2) -> Shape {
        Shape::new(ShapeKind::Text { text: t.into(), font: crate::fonts::DEFAULT_FONT.into(), height: 10.0, style: TextStyle::default(), backup: None }, Xform::translate(at.x, at.y), 0)
    }

    #[test]
    fn wrong_words_are_found_and_replaced_everywhere_also_in_groups() {
        let mut app = App::new(Default::default());
        app.settings.spell.lang = "en_AU".into();
        let g = Shape::new(ShapeKind::Group(vec![text("fine", P2::default()), text("Wellcome wellcome Wellcome", P2::default())]), Xform::IDENTITY, 0);
        app.doc.shapes = vec![text("Wellcome home", p2(50.0, 50.0)), g];
        app.touch();
        let found = app.misspelled(None);
        assert_eq!(found.iter().map(|f| (f.path.clone(), f.word.as_str())).collect::<Vec<_>>(), [(vec![0], "Wellcome"), (vec![1, 1], "Wellcome"), (vec![1, 1], "wellcome"), (vec![1, 1], "Wellcome")]);
        app.respell(&found[0], "Welcome", true);
        let ShapeKind::Group(ch) = &app.doc.shapes[1].kind else { unreachable!() };
        let ShapeKind::Text { text, .. } = &ch[1].kind else { unreachable!() };
        assert_eq!(text, "Welcome wellcome Welcome");
        assert_eq!(app.misspelled(None).len(), 1);
        assert_eq!(app.undo.len(), 1, "one step to undo");
        // words of the user's own, and words to ignore
        app.settings.spell.words.push("Wellcome".into());
        app.spell.forget();
        assert!(app.misspelled(None).is_empty());
        assert!(app.spell.right("Wellcome's", &app.settings.spell.clone()));
        app.settings.spell.words.clear();
        app.spell.ignore("wellcome");
        assert!(app.misspelled(None).is_empty());
    }

    #[test]
    fn red_lines_lie_under_the_wrong_words() {
        let mut app = App::new(Default::default());
        app.settings.spell.lang = "en_AU".into();
        app.doc.shapes = vec![text("Good moorning\nmy freind", p2(100.0, 100.0))];
        app.touch();
        let lines = app.wrong_lines().to_vec();
        assert_eq!(lines.len(), 2);
        let b = app.doc.shapes[0].bbox();
        // "moorning" is the end of the first line, "freind" the end of the second
        assert!((lines[0][1].x - b.max.x).abs() < 1.5 && lines[0][0].x > 85.0, "{lines:?} {b:?}");
        assert!(lines[1][0].y < lines[0][0].y - 10.0);
        // turned text: the lines are turned with it
        if let ShapeKind::Text { style, .. } = &mut app.doc.shapes[0].kind {
            style.flow = TextFlow::Turned;
        }
        app.touch();
        let l = app.wrong_lines()[0];
        assert!((l[0].x - l[1].x).abs() < 1e-9 && l[1].y < l[0].y);
    }

    #[test]
    fn a_dictionary_can_be_added_from_a_file() {
        let dir = std::env::temp_dir().join(format!("lasercraft-dict-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        // a small one in Latin-1, as many older ones are
        let (aff, dic): (&[u8], &[u8]) = (b"SET ISO8859-1\nSFX S Y 1\nSFX S 0 n e\n", b"2\nStra\xdfe/S\nsch\xf6n\n");
        std::fs::write(from.join("de-DE.aff"), aff).unwrap();
        std::fs::write(from.join("de-DE.dic"), dic).unwrap();
        let p = from.join("de-DE.dic");
        assert_eq!(add_file("de-DE.dic", dic, Some(&p), &to).unwrap(), ["de_DE"]);
        let mut list = Vec::new();
        in_folder(&to, &mut list);
        assert_eq!((list.len(), list[0].name.as_str()), (1, "German"));
        let d = load(&list[0]).unwrap();
        assert!(d.check("Straßen") && d.check("schön") && !d.check("schon"));
        // the .aff is missing
        std::fs::remove_file(from.join("de-DE.aff")).unwrap();
        assert!(add_file("de-DE.dic", dic, Some(&p), &to).unwrap_err().contains("de-DE.aff"));
        // a LibreOffice dictionary
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, b) in [("dictionaries/fr.aff", aff), ("dictionaries/fr.dic", dic), ("hyph_fr.dic", dic), ("description.xml", b"")] {
            use std::io::Write;
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
        let oxt = z.finish().unwrap().into_inner();
        assert_eq!(add_file("French.oxt", &oxt, None, &to).unwrap(), ["fr"]);
        assert!(add_file("x.oxt", b"not a zip", None, &to).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_settings_are_kept() {
        let mut s = Settings { spell: SpellSettings { on: false, lang: "en_GB".into(), words: vec!["Lasercraft".into()] }, ..Default::default() };
        s.recut = crate::recut::How { passes: 3, speed: 0.8, power: 1.1 };
        let back = Settings::from_json(&s.to_json());
        assert_eq!((back.spell, back.recut), (s.spell, s.recut));
    }
}
