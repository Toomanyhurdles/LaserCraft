//! Artboards: several sheets side by side in one project, saved together in one `.lcab` file. One of them is
//! selected (the red frame): the laser burns that one, and nothing else.
//!
//! An artboard is a rectangle in the drawing area. A shape belongs to the artboard its middle is on, so shapes
//! move between artboards by dragging them. When a job is made, the selected artboard is put in the laser's home
//! corner, wherever it is in the window.
//!
//! All artboards share the project's layer settings, unless one has its own. `Document::cuts` always holds the
//! settings of the selected artboard, so everything that shows or changes layers works on those; the others
//! wait in `Document::shared` or in `Artboard::own`.

use crate::app::App;
use crate::geom::*;
use crate::model::*;
use std::path::Path;

/// The space between artboards, mm, for beds up to a meter or so (larger ones get a little more).
const GAP: f64 = 60.0;
/// The space between rows, as a part of an artboard's height: the labels are there.
const ROW_GAP: f64 = 0.2;
/// How many artboards sit next to each other before a new row starts.
const PER_ROW: usize = 4;
/// The smallest and largest sides of an artboard, mm.
pub const MIN_SIDE: f64 = 5.0;
pub const MAX_SIDE: f64 = 10_000.0;
/// The most artboards in one project.
pub const MAX_BOARDS: usize = 500;

#[derive(Clone, Debug)]
pub struct Artboard {
    pub id: u64,
    pub name: String,
    /// The front-left corner in the drawing area.
    pub at: P2,
    pub w: f64,
    pub h: f64,
    /// It is as large as the laser's bed, and changes with it, until it's given a size.
    pub fits_bed: bool,
    /// It has been burned.
    pub done: bool,
    /// Its own layer settings instead of the shared ones (empty while it is selected: they're in
    /// `Document::cuts` then).
    pub own: Option<Vec<CutSetting>>,
    /// Places marked to be cut again: outlines, counted from the artboard's corner (see recut.rs).
    pub marks: Vec<Vec<P2>>,
}

impl Artboard {
    pub fn new(name: impl Into<String>, at: P2, w: f64, h: f64) -> Artboard {
        Artboard { id: new_id(), name: name.into(), at, w, h, fits_bed: true, done: false, own: None, marks: Vec::new() }
    }
    pub fn rect(&self) -> BBox {
        BBox { min: self.at, max: self.at + p2(self.w, self.h) }
    }
}

impl Document {
    pub fn active(&self) -> Option<&Artboard> {
        self.boards.get(self.board)
    }

    /// The artboard at a point: the selected one if it's there too, otherwise the one on top.
    pub fn board_at(&self, p: P2) -> Option<usize> {
        if self.active().is_some_and(|b| b.rect().contains(p)) {
            return Some(self.board);
        }
        self.boards.iter().rposition(|b| b.rect().contains(p))
    }

    /// The artboard something with these bounds belongs to: the one its middle is on, or the one it covers most.
    pub fn board_of(&self, b: &BBox) -> Option<usize> {
        if b.is_empty() {
            return None;
        }
        if let Some(i) = self.board_at(b.center()) {
            return Some(i);
        }
        let shared = |r: BBox| (r.max.x.min(b.max.x) - r.min.x.max(b.min.x)).max(0.0) * (r.max.y.min(b.max.y) - r.min.y.max(b.min.y)).max(0.0);
        let (i, most) = self.boards.iter().enumerate().map(|(i, a)| (i, shared(a.rect()))).max_by(|x, y| x.1.total_cmp(&y.1))?;
        (most > 0.0).then_some(i)
    }

    /// The layer settings artboard `i` burns with.
    pub fn cuts_of(&self, i: usize) -> &[CutSetting] {
        let live_own = self.active().is_some_and(|b| b.own.is_some());
        match self.boards.get(i) {
            Some(b) if i != self.board && b.own.is_some() => b.own.as_deref().unwrap_or_default(),
            Some(b) if i != self.board && b.own.is_none() && live_own => &self.shared,
            _ => &self.cuts,
        }
    }

    /// Does any artboard have its own layer settings?
    pub fn any_own(&self) -> bool {
        self.boards.iter().any(|b| b.own.is_some())
    }

    /// Put the selected artboard's settings back where they wait, so `cuts` holds the shared ones.
    fn park(&mut self) {
        if let Some(b) = self.boards.get_mut(self.board).filter(|b| b.own.is_some()) {
            b.own = Some(std::mem::replace(&mut self.cuts, std::mem::take(&mut self.shared)));
        }
    }

    /// Take out the selected artboard's own settings, if it has them.
    fn unpark(&mut self) {
        if let Some(own) = self.boards.get_mut(self.board).and_then(|b| b.own.as_mut()) {
            self.shared = std::mem::replace(&mut self.cuts, std::mem::take(own));
        }
    }

    /// Select artboard `i`: the one that burns.
    pub fn select_board(&mut self, i: usize) {
        if i < self.boards.len() && i != self.board {
            self.park();
            self.board = i;
            self.unpark();
        }
    }

    /// A copy with every setting where it is saved: the shared ones in `cuts`, own ones in their artboard.
    pub fn parked(&self) -> Document {
        let mut d = self.clone();
        d.park();
        d
    }

    /// The other way: a project just read from a file.
    pub fn unparked(mut self) -> Document {
        self.board = self.board.min(self.boards.len().saturating_sub(1));
        self.unpark();
        self
    }

    /// Give artboard `i` its own layer settings (starting as a copy of the shared ones), or the shared ones.
    pub fn set_own(&mut self, i: usize, own: bool) {
        if i >= self.boards.len() || self.boards[i].own.is_some() == own {
            return;
        }
        let was = self.board;
        self.park();
        self.boards[i].own = own.then(|| self.cuts.clone());
        self.board = was;
        self.unpark();
    }

    /// The shapes on artboard `i`.
    pub fn on_board(&self, i: usize) -> Vec<usize> {
        (0..self.shapes.len()).filter(|k| self.board_of(&self.shapes[*k].bbox()) == Some(i)).collect()
    }

    /// Move shapes by `d`.
    pub fn shift(&mut self, which: &[usize], d: P2) {
        let x = Xform::translate(d.x, d.y);
        for i in which {
            if let Some(s) = self.shapes.get_mut(*i) {
                s.xform = s.xform.then(x);
            }
        }
    }

    /// Artboard `i` on its own, moved by `d`: its shapes (only those in `only`, when given) and its settings.
    pub fn just_board(&self, i: usize, only: Option<&[usize]>, d: P2) -> Document {
        let mut out = Document {
            notes: self.notes.clone(),
            material_height: self.material_height,
            mirror_x: self.mirror_x,
            mirror_y: self.mirror_y,
            vartext: self.vartext.clone(),
            title: self.boards.get(i).map(|b| b.name.clone()),
            cuts: self.cuts_of(i).to_vec(),
            ..Document::default()
        };
        out.shapes = self.on_board(i).into_iter().filter(|k| only.is_none_or(|o| o.contains(k))).map(|k| self.shapes[k].clone()).collect();
        let all: Vec<usize> = (0..out.shapes.len()).collect();
        out.shift(&all, d);
        out
    }

    /// A place for another artboard, next to the others: rows of a few, front to back.
    fn free_spot(&self, w: f64, h: f64) -> P2 {
        let Some(first) = self.boards.first() else { return P2::default() };
        let (cw, ch) = self.boards.iter().fold((w, h), |c, b| (c.0.max(b.w), c.1.max(b.h)));
        let gap = GAP.max(cw * 0.08);
        let row_gap = GAP.max(ch * ROW_GAP);
        for row in 0..=MAX_BOARDS {
            for col in 0..PER_ROW {
                let at = first.at + p2(col as f64 * (cw + gap), first.h - h - row as f64 * (ch + row_gap));
                let mine = BBox { min: at, max: at + p2(w, h) }.expand(gap * 0.4);
                if !self.boards.iter().any(|b| b.rect().intersects(&mine)) {
                    return at;
                }
            }
        }
        p2(self.boards.iter().map(|b| b.at.x + b.w).fold(0.0, f64::max) + gap, first.at.y)
    }

    /// A name no other artboard has: "Artboard 3", or "Side 2" for a second "Side".
    pub fn free_name(&self, base: Option<&str>) -> String {
        let taken = |n: &str| self.boards.iter().any(|b| b.name == n);
        match base.map(str::trim).filter(|b| !b.is_empty()) {
            Some(b) if !taken(b) => b.to_string(),
            Some(b) => {
                // "Side 2" counts on from "Side"
                let stem = b.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
                let stem = if stem.is_empty() { b } else { stem };
                (2..).map(|k| format!("{stem} {k}")).find(|n| !taken(n)).unwrap()
            }
            None => (self.boards.len() + 1..).map(|k| format!("Artboard {k}")).find(|n| !taken(n)).unwrap(),
        }
    }

    /// Add an empty artboard next to the others. Returns its place in the list.
    pub fn add_board(&mut self, name: Option<&str>, w: f64, h: f64, fits_bed: bool) -> usize {
        let at = self.free_spot(w, h);
        let name = self.free_name(name);
        self.boards.push(Artboard { fits_bed, ..Artboard::new(name, at, w, h) });
        self.boards.len() - 1
    }

    /// Copy artboard `i` with what's on it.
    pub fn copy_board(&mut self, i: usize) -> Option<usize> {
        let b = self.boards.get(i)?.clone();
        let mine: Vec<Shape> = self.on_board(i).into_iter().map(|k| self.shapes[k].clone()).collect();
        let own = b.own.as_ref().map(|_| self.cuts_of(i).to_vec());
        let n = self.add_board(Some(&b.name), b.w, b.h, b.fits_bed);
        self.boards[n].own = own;
        let start = self.shapes.len();
        self.shapes.extend(mine.into_iter().map(|mut s| {
            s.renew_ids();
            s
        }));
        let new: Vec<usize> = (start..self.shapes.len()).collect();
        self.shift(&new, self.boards[n].at - b.at);
        Some(n)
    }

    /// Take artboard `i` away, with what's on it. The last one always stays.
    pub fn remove_board(&mut self, i: usize) {
        if self.boards.len() < 2 || i >= self.boards.len() {
            return;
        }
        let gone: std::collections::HashSet<usize> = self.on_board(i).into_iter().collect();
        let mut k = 0;
        self.shapes.retain(|_| {
            k += 1;
            !gone.contains(&(k - 1))
        });
        self.park();
        self.boards.remove(i);
        if self.board > i || self.board >= self.boards.len() {
            self.board -= 1;
        }
        self.unpark();
    }

    /// What is on each artboard.
    fn on_boards(&self) -> Vec<Vec<usize>> {
        let mut on = vec![Vec::new(); self.boards.len()];
        for (k, s) in self.shapes.iter().enumerate() {
            if let Some(i) = self.board_of(&s.bbox()) {
                on[i].push(k);
            }
        }
        on
    }

    /// Give artboards a new size. The corner at the laser's home corner (`home`, as in `Device::origin`) stays,
    /// so what's on them keeps its place on the sheet. If they would cover each other they're arranged again.
    pub fn resize_boards(&mut self, sizes: &[(usize, f64, f64)], home: [u8; 2]) {
        let on = self.on_boards();
        for (i, w, h) in sizes {
            if let Some(b) = self.boards.get_mut(*i) {
                let part = |k: u8, d: f64| d * k as f64 / 2.0;
                let by = p2(part(home[0], w - b.w), part(home[1], h - b.h));
                b.at = b.at - by;
                b.marks.iter_mut().flatten().for_each(|p| *p = *p + by);
                (b.w, b.h) = (*w, *h);
            }
        }
        let n = self.boards.len();
        if (0..n).any(|i| (i + 1..n).any(|k| crate::boardui::overlap(&self.boards[i].rect(), &self.boards[k].rect()))) {
            self.arrange(on);
        }
    }

    /// Put the artboards in neat rows, in the order of the list. What's on them moves along.
    pub fn tidy_boards(&mut self) {
        let on = self.on_boards();
        self.arrange(on);
    }

    fn arrange(&mut self, on: Vec<Vec<usize>>) {
        let Some(first) = self.boards.first().map(|b| p2(b.at.x, b.at.y + b.h)) else { return };
        let gap = GAP.max(self.boards.iter().map(|b| b.w).fold(0.0, f64::max) * 0.08);
        let (mut x, mut top) = (first.x, first.y);
        for (row, idx) in (0..self.boards.len()).collect::<Vec<_>>().chunks(PER_ROW).enumerate() {
            if row > 0 {
                x = first.x;
            }
            let tall = idx.iter().map(|i| self.boards[*i].h).fold(0.0, f64::max);
            for i in idx {
                let to = p2(x, top - self.boards[*i].h);
                let d = to - self.boards[*i].at;
                self.shift(&on[*i], d);
                self.boards[*i].at = to;
                x += self.boards[*i].w + gap;
            }
            top -= tall + GAP.max(tall * ROW_GAP);
        }
    }

    /// Move artboard `i` up or down the list.
    pub fn reorder_board(&mut self, i: usize, up: bool) {
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        let Some(j) = j.filter(|j| *j < self.boards.len() && i < self.boards.len()) else { return };
        self.boards.swap(i, j);
        if self.board == i {
            self.board = j;
        } else if self.board == j {
            self.board = i;
        }
    }

    /// Everything there is to see: the artboards and the shapes.
    pub fn extent(&self) -> BBox {
        self.boards.iter().fold(self.bbox(), |b, a| b.union(&a.rect()))
    }

    /// Add another project's artboards (or, if it has none, all of it as one artboard) next to these. A layer
    /// with other settings than this project's keeps its own on the new artboard. Returns how many came in.
    pub fn take_boards(&mut self, other: Document, name: &str, bed: (f64, f64)) -> usize {
        let mut other = other.parked();
        if other.boards.is_empty() {
            other.boards.push(Artboard::new(name, P2::default(), bed.0, bed.1));
            other.board = 0;
        }
        let single = other.boards.len() == 1;
        let mut count = 0;
        // read as saved: `cuts` are the shared ones, and nothing is live
        other.board = usize::MAX;
        for i in 0..other.boards.len() {
            if self.boards.len() >= MAX_BOARDS {
                break;
            }
            let b = other.boards[i].clone();
            let theirs = b.own.clone().unwrap_or_else(|| other.cuts.clone());
            let mut on = other.on_board(i);
            if single {
                // shapes lying next to the only artboard come along too
                on = (0..other.shapes.len()).collect();
            }
            let shapes: Vec<Shape> = on.iter().map(|k| other.shapes[*k].clone()).collect();
            let mut used = std::collections::BTreeSet::new();
            shapes.iter().for_each(|s| layers_in(s, &mut used));
            let theirs: Vec<CutSetting> = theirs.into_iter().filter(|c| used.contains(&c.index)).collect();
            self.park();
            let live = self.board;
            self.board = usize::MAX;
            // the same layer with other settings? Then this artboard keeps its own
            let clash = theirs.iter().any(|c| self.cuts.iter().any(|m| m.index == c.index && !same_cut(m, c)));
            if !clash {
                for c in &theirs {
                    if !self.cuts.iter().any(|m| m.index == c.index) {
                        self.cuts.push(c.clone());
                    }
                }
                self.cuts.sort_by_key(|c| c.index);
            }
            let title = if single { name } else { b.name.as_str() };
            let n = self.add_board(Some(title), b.w, b.h, b.fits_bed);
            self.boards[n].done = b.done;
            self.boards[n].marks = b.marks.clone();
            self.boards[n].own = clash.then_some(theirs);
            let start = self.shapes.len();
            self.shapes.extend(shapes.into_iter().map(|mut s| {
                s.renew_ids();
                s
            }));
            let new: Vec<usize> = (start..self.shapes.len()).collect();
            self.shift(&new, self.boards[n].at - b.at);
            self.board = live;
            self.unpark();
            count += 1;
        }
        count
    }
}

fn layers_in(s: &Shape, used: &mut std::collections::BTreeSet<usize>) {
    match &s.kind {
        ShapeKind::Group(ch) => ch.iter().for_each(|c| layers_in(c, used)),
        _ => {
            used.insert(s.layer);
        }
    }
}

/// The shapes an importer read (SVG, DXF, PDF): outlines on the layer nearest their color or the one they name,
/// pictures on `image_layer`.
pub fn shapes_of(imp: crate::svg::Imported, image_layer: usize) -> Vec<Shape> {
    let mut shapes: Vec<Shape> = imp.paths.into_iter().map(|(pd, rgb)| Shape::new(ShapeKind::Path(pd), Xform::IDENTITY, crate::svg::nearest_layer(rgb))).collect();
    shapes.extend(imp.on_layers.into_iter().map(|(pd, layer)| Shape::new(ShapeKind::Path(pd), Xform::IDENTITY, layer)));
    shapes.extend(imp.images.into_iter().map(|(bd, w, h, x)| Shape::new(ShapeKind::Bitmap { w, h, data: bd, adjust: ImageAdjust::default() }, x, image_layer)));
    shapes
}

/// Do two layers burn the same way?
fn same_cut(a: &CutSetting, b: &CutSetting) -> bool {
    let plain = |c: &CutSetting| {
        let mut c = c.clone();
        (c.hide, c.priority, c.name, c.extra, c.material) = (false, 0, String::new(), Vec::new(), String::new());
        format!("{c:?}")
    };
    plain(a) == plain(b)
}

impl App {
    /// Every project has at least one artboard, and those that fit the bed follow its size. Once a frame.
    pub fn keep_boards(&mut self) {
        let (w, h) = (self.settings.device.width, self.settings.device.height);
        if self.doc.boards.is_empty() {
            self.doc.boards.push(Artboard::new("Artboard 1", P2::default(), w, h));
            self.doc.board = 0;
        }
        self.doc.board = self.doc.board.min(self.doc.boards.len() - 1);
        let old: Vec<(usize, f64, f64)> = self.doc.boards.iter().enumerate().filter(|(_, b)| b.fits_bed && (b.w != w || b.h != h)).map(|(i, _)| (i, w, h)).collect();
        if !old.is_empty() {
            // (a project opened from elsewhere starts at 0, 0 at the front left, like LightBurn's)
            let home = if self.doc.boards.len() == 1 { [0, 0] } else { crate::gcode::valid_origin(self.settings.device.origin) };
            self.doc.resize_boards(&old, home);
            self.rev += 1;
        }
    }

    /// The area new things go to and "the bed" means on screen: the selected artboard.
    pub fn board_rect(&self) -> BBox {
        self.doc.active().map(|b| b.rect()).unwrap_or(BBox { min: P2::default(), max: p2(self.settings.device.width, self.settings.device.height) })
    }

    pub fn active_board_id(&self) -> Option<u64> {
        self.doc.active().map(|b| b.id)
    }

    /// How far the selected artboard moves to lie on the laser's bed: its home corner goes to the laser's.
    pub fn to_bed(&self) -> P2 {
        let Some(b) = self.doc.active() else { return P2::default() };
        let d = &self.settings.device;
        let o = crate::gcode::valid_origin(d.origin);
        let on = |k: u8, size: f64| size * k as f64 / 2.0;
        p2(on(o[0], d.width) - on(o[0], b.w), on(o[1], d.height) - on(o[1], b.h)) - b.at
    }

    /// What the laser is given: the selected artboard's shapes (or the selected ones with Cut Selected Graphics)
    /// lying on the bed, with that artboard's settings.
    pub fn burn_doc(&self) -> Document {
        self.burn_doc_of((self.cut_selected && !self.recutting).then_some(self.sel.as_slice()))
    }

    /// The same for everything on the artboard, also with Cut Selected Graphics on.
    pub fn whole_burn_doc(&self) -> Document {
        self.burn_doc_of(None)
    }

    fn burn_doc_of(&self, only: Option<&[usize]>) -> Document {
        if self.doc.boards.is_empty() {
            let mut d = self.doc.clone();
            if let Some(o) = only {
                d.shapes = o.iter().filter_map(|i| self.doc.shapes.get(*i).cloned()).collect();
            }
            return d;
        }
        let mut d = self.doc.just_board(self.doc.board, only, self.to_bed());
        self.recut_for(&mut d);
        d
    }

    /// Is there nothing for the laser to do?
    pub fn nothing_to_burn(&self) -> bool {
        let here = |i: usize| self.doc.boards.is_empty() || self.doc.board_of(&self.shape_box(i)) == Some(self.doc.board);
        if self.cut_selected {
            !self.sel.iter().any(|i| *i < self.doc.shapes.len() && here(*i))
        } else {
            !(0..self.doc.shapes.len()).any(here)
        }
    }

    /// A name for the job: the artboard's, or the project's.
    pub fn job_name(&self) -> String {
        match self.doc.active() {
            Some(b) if self.doc.boards.len() > 1 => b.name.clone(),
            _ => self.doc.title.clone().or_else(|| self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "job".into()),
        }
    }

    /// Select artboard `i`: the one that burns.
    pub fn pick_board(&mut self, i: usize) {
        if i < self.doc.boards.len() && i != self.doc.board {
            self.doc.select_board(i);
            // drawn outlines stay; fills and hidden layers can differ
            self.rev += u64::from(self.doc.any_own());
            self.content_rev += u64::from(self.doc.any_own());
            self.job = None;
        }
    }

    /// Select artboard `i` and bring it into view.
    pub fn show_board(&mut self, i: usize) {
        self.pick_board(i);
        self.canvas.pending_fit = Some(self.board_rect());
    }

    pub fn new_board(&mut self) {
        if self.doc.boards.len() >= MAX_BOARDS {
            return;
        }
        self.checkpoint();
        // the same size as the one it's made from
        let (w, h, fits) = self.doc.active().map(|b| (b.w, b.h, b.fits_bed)).unwrap_or((self.settings.device.width, self.settings.device.height, true));
        let n = self.doc.add_board(None, w, h, fits);
        self.sel.clear();
        self.show_board(n);
    }

    pub fn duplicate_board(&mut self, i: usize) {
        if self.doc.boards.len() >= MAX_BOARDS {
            return;
        }
        self.checkpoint();
        if let Some(n) = self.doc.copy_board(i) {
            self.sel.clear();
            self.show_board(n);
        }
    }

    pub fn delete_board(&mut self, i: usize, now: f64) {
        let Some(name) = self.doc.boards.get(i).map(|b| b.name.clone()) else { return };
        if self.doc.boards.len() < 2 {
            self.toast("A project always keeps one artboard.", now);
            return;
        }
        self.checkpoint();
        self.doc.remove_board(i);
        self.sel.clear();
        self.canvas.nodes.clear();
        self.toast(format!("\u{201c}{name}\u{201d} and everything on it was deleted. Undo brings it back."), now);
    }

    pub fn rename_board(&mut self, i: usize, name: &str) {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        if name.is_empty() || self.doc.boards.get(i).is_none_or(|b| b.name == name) {
            return;
        }
        self.checkpoint();
        self.doc.boards[i].name = name;
    }

    /// The laser has finished an artboard: tick it, and select the next one that isn't done. Start is never
    /// pressed for the user.
    pub fn board_burned(&mut self, id: u64, now: f64) {
        let Some(i) = self.doc.boards.iter().position(|b| b.id == id) else {
            // it's in another project tab, or was deleted meanwhile
            for t in self.tabs.iter_mut().flatten() {
                if let Some(b) = t.doc.boards.iter_mut().find(|b| b.id == id) {
                    b.done = true;
                    t.dirty = true;
                }
            }
            self.toast("The job is finished.", now);
            return;
        };
        self.doc.boards[i].done = true;
        self.dirty = true;
        let name = self.doc.boards[i].name.clone();
        let n = self.doc.boards.len();
        if n == 1 {
            self.toast("The job is finished.", now);
            return;
        }
        // (only when the user hasn't picked another one meanwhile)
        let next = (1..n).map(|k| (i + k) % n).find(|k| !self.doc.boards[*k].done);
        match next {
            Some(k) if self.doc.board == i => {
                let to = self.doc.boards[k].name.clone();
                self.show_board(k);
                self.toast(format!("\u{201c}{name}\u{201d} is done. Next is \u{201c}{to}\u{201d}: change the sheet, then press Start."), now);
            }
            Some(_) => self.toast(format!("\u{201c}{name}\u{201d} is done."), now),
            None => self.toast(format!("\u{201c}{name}\u{201d} is done. That was the last artboard."), now),
        }
    }

    /// Undo and redo go back to an older drawing, but keep which artboard is selected and which are done.
    pub fn after_undo(&mut self, was: Option<u64>, done: Vec<u64>) {
        for b in &mut self.doc.boards {
            b.done = done.contains(&b.id);
        }
        if let Some(i) = was.and_then(|id| self.doc.boards.iter().position(|b| b.id == id)) {
            self.doc.select_board(i);
        }
    }

    pub fn done_boards(&self) -> Vec<u64> {
        self.doc.boards.iter().filter(|b| b.done).map(|b| b.id).collect()
    }

    /// Bring other files in, each as an artboard of its own.
    pub fn add_files_as_boards(&mut self, files: Vec<(String, Vec<u8>)>, now: f64) {
        if files.is_empty() {
            return;
        }
        self.checkpoint();
        // an untouched first artboard gives way to the files
        let blank = self.doc.boards.len() == 1 && self.doc.shapes.is_empty();
        let bed = (self.settings.device.width, self.settings.device.height);
        let (mut came, mut failed) = (0, Vec::new());
        for (name, bytes) in files {
            let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.clone());
            match self.read_design(&name, bytes) {
                Ok((doc, notes)) => {
                    came += self.doc.take_boards(doc, &stem, bed);
                    self.warnings.extend(notes.into_iter().map(|n| format!("{stem}: {n}")));
                }
                Err(e) => failed.push(format!("{name}: {e}")),
            }
        }
        if blank && came > 0 {
            self.doc.remove_board(0);
            self.doc.tidy_boards();
        }
        self.doc.sync_cuts();
        self.sel.clear();
        self.touch();
        if came == 0 {
            self.undo.pop();
        } else {
            self.zoom_to_fit_all();
            self.toast(format!("Added {came} artboard{}.", if came == 1 { "" } else { "s" }), now);
        }
        for f in failed {
            self.error(format!("Couldn't add {f}"), now);
        }
    }

    /// Read a design file without putting it anywhere: a project, or a drawing.
    pub fn read_design(&self, name: &str, bytes: Vec<u8>) -> Result<(Document, Vec<String>), String> {
        let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let (w, h) = (self.settings.device.width, self.settings.device.height);
        let drawing = |imp: crate::svg::Imported| {
            let mut d = Document::default();
            let pictures = !imp.images.is_empty();
            let mut notes = imp.notes.clone();
            if imp.skipped_text > 0 {
                notes.push(format!("{} text item(s) left out: convert text to outlines in the program that made it first", imp.skipped_text));
            }
            d.shapes = shapes_of(imp, 1);
            if pictures {
                d.cut_mut(1).mode = CutMode::Image;
            }
            d.sync_cuts();
            let b = d.bbox();
            if !(BBox { min: P2::default(), max: p2(w, h) }).contains_box(&b) && !b.is_empty() {
                let all: Vec<usize> = (0..d.shapes.len()).collect();
                d.shift(&all, p2(w / 2.0, h / 2.0) - b.center());
            }
            (d, notes)
        };
        match ext.as_str() {
            "lcab" | "burn" | "lbrn2" | "lbrn" => {
                if crate::burn::looks_like(&bytes) {
                    crate::burn::load(&bytes).map(|l| (l.doc, l.warnings))
                } else {
                    crate::lbrn::load_str(&String::from_utf8_lossy(&bytes)).map(|l| (l.doc, l.warnings))
                }
            }
            "svg" => crate::svg::import(&bytes, h).map(drawing),
            "dxf" => crate::dxf::import(&bytes).map(drawing),
            "pdf" => crate::pdf::import(&bytes, 1, h).map(drawing),
            _ => {
                // a picture, in the middle, no larger than the sheet
                let bd = crate::lbrn::decode_bitmap(bytes, name).ok_or("this kind of file can't be added")?;
                let (pw, ph) = (bd.width as f64 * 0.1, bd.height as f64 * 0.1);
                let k = (w * 0.8 / pw).min(h * 0.8 / ph).min(1.0);
                let mut d = Document::default();
                d.shapes.push(Shape::new(ShapeKind::Bitmap { w: pw * k, h: ph * k, data: bd, adjust: ImageAdjust::default() }, Xform::translate(w / 2.0, h / 2.0), 1));
                d.cut_mut(1).mode = CutMode::Image;
                Ok((d, Vec::new()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::Controller;
    use crate::ruida::Note;

    fn rect(x: f64, y: f64, layer: usize) -> Shape {
        Shape::new(ShapeKind::Rect { w: 10.0, h: 10.0, cr: 0.0 }, Xform::translate(x, y), layer)
    }

    /// Three artboards on a 900 × 600 mm Ruida that homes at the back right, with a square 50 mm from the left and
    /// the front of each.
    fn app() -> App {
        let mut app = App::new(Default::default());
        let d = &mut app.settings.device;
        (d.controller, d.width, d.height, d.origin, d.home_set) = (Controller::Ruida, 900.0, 600.0, [2, 2], true);
        app.keep_boards();
        app.doc.shapes.push(rect(50.0, 50.0, 0));
        app.doc.sync_cuts();
        app.doc.copy_board(0);
        app.doc.copy_board(0);
        app.sel.clear();
        app
    }

    fn burned(j: &crate::gcode::Job) -> BBox {
        j.moves.iter().filter(|m| m.power > 0.0).fold(BBox::EMPTY, |mut b, m| {
            b.add(m.from);
            b.add(m.to);
            b
        })
    }

    #[test]
    fn only_the_selected_artboard_burns_and_always_in_the_same_place() {
        let mut app = app();
        assert_eq!(app.doc.boards.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Artboard 1", "Artboard 2", "Artboard 3"]);
        for i in 0..3 {
            app.pick_board(i);
            let j = app.machine_job();
            assert!((j.cut_length - 40.0).abs() < 1e-6, "one square, not three");
            let b = burned(&j);
            assert!(b.center().dist(p2(50.0, 50.0)) < 1e-6, "artboard {i}: {b:?}");
        }
        // a smaller artboard lies in the home corner, here the back right
        app.doc.boards[1].fits_bed = false;
        app.doc.resize_boards(&[(1, 300.0, 200.0)], [2, 2]);
        app.pick_board(1);
        app.doc.shapes.push(rect(0.0, 0.0, 0));
        let r = app.board_rect();
        app.doc.shift(&[3], r.max - p2(20.0, 20.0));
        let b = burned(&app.machine_job());
        assert!(b.max.dist(p2(885.0, 585.0)) < 1e-6, "20 mm from the back right corner of the bed: {b:?}");
        // nothing on it: nothing burns
        app.doc.add_board(None, 900.0, 600.0, true);
        app.pick_board(3);
        assert!(app.nothing_to_burn() && !app.enabled(crate::actions::Action::LaserStart));
        assert!(app.why_not(crate::actions::Action::LaserStart).unwrap().contains("this artboard"));
    }

    #[test]
    fn cut_selected_graphics_never_reaches_another_artboard() {
        let mut app = app();
        app.cut_selected = true;
        app.sel = vec![0, 1];
        app.pick_board(1);
        assert!((app.machine_job().cut_length - 40.0).abs() < 1e-6);
        app.pick_board(2);
        assert!(app.nothing_to_burn(), "nothing on this one is selected");
    }

    #[test]
    fn an_artboard_can_have_its_own_cut_settings() {
        let mut app = app();
        app.doc.cut_mut(0).speed = 20.0;
        app.doc.set_own(1, true);
        app.pick_board(1);
        app.doc.cut_mut(0).speed = 5.0;
        assert_eq!(app.machine_job().moves.iter().find(|m| m.power > 0.0).unwrap().speed, 5.0);
        assert_eq!((app.doc.cuts_of(0)[0].speed, app.doc.cuts_of(1)[0].speed, app.doc.cuts_of(2)[0].speed), (20.0, 5.0, 20.0));
        app.pick_board(2);
        assert_eq!(app.doc.cut(0).unwrap().speed, 20.0);
        assert_eq!((app.doc.cuts_of(0)[0].speed, app.doc.cuts_of(1)[0].speed), (20.0, 5.0));
        // saved while an artboard with its own settings is selected, and read back
        app.pick_board(1);
        app.doc.boards[1].name = "Acrylic".into();
        app.doc.boards[2].done = true;
        app.doc.shapes[0].starts = vec![p2(5.0, 5.0)];
        let l = crate::burn::load(&app.project_bytes(true).unwrap()).unwrap().doc;
        assert_eq!((l.boards.len(), l.board, l.boards[1].name.as_str(), l.boards[2].done), (3, 1, "Acrylic", true));
        assert_eq!((l.cuts_of(0)[0].speed, l.cuts_of(1)[0].speed, l.cuts_of(2)[0].speed), (20.0, 5.0, 20.0));
        assert_eq!(l.shapes[0].starts, [p2(5.0, 5.0)]);
        for (a, b) in app.doc.boards.iter().zip(&l.boards) {
            assert_eq!((a.at, a.w, a.h, a.fits_bed), (b.at, b.w, b.h, b.fits_bed));
        }
        // back to the shared ones
        app.doc.set_own(1, false);
        assert_eq!(app.doc.cut(0).unwrap().speed, 20.0);
        assert!(!app.doc.any_own());
    }

    #[test]
    fn a_finished_artboard_is_ticked_and_the_next_one_selected_but_not_started() {
        let mut app = app();
        app.laser.connected = true;
        app.laser.ruida = true;
        app.job_estimate = 60.0;
        let finish = |app: &mut App, note: Note| {
            app.work.board = app.active_board_id();
            app.laser_note(Note::Started, 0.0);
            app.laser_note(note, 60.0);
        };
        finish(&mut app, Note::Ended { seconds: 62.0, stopped: false });
        assert_eq!((app.doc.boards[0].done, app.doc.board), (true, 1));
        assert!(app.job_started.is_none() && app.work.sending.is_none() && app.work.board.is_none(), "nothing starts by itself");
        // stopped, or over much too soon: not done
        finish(&mut app, Note::Ended { seconds: 62.0, stopped: true });
        finish(&mut app, Note::Ended { seconds: 8.0, stopped: false });
        assert_eq!((app.doc.boards[1].done, app.doc.board), (false, 1));
        // the user looked at another one meanwhile: that stays selected
        app.work.board = app.active_board_id();
        app.laser_note(Note::Started, 0.0);
        app.pick_board(0);
        app.laser_note(Note::Ended { seconds: 62.0, stopped: false }, 60.0);
        assert_eq!((app.doc.boards[1].done, app.doc.board), (true, 0));
        // undo takes back drawing, not what was burned
        app.checkpoint();
        app.doc.boards[2].done = true;
        let (d, _) = app.undo.pop().unwrap();
        let (was, done) = (app.active_board_id(), app.done_boards());
        app.doc = d;
        app.after_undo(was, done);
        assert!(app.doc.boards.iter().all(|b| b.done));
    }

    #[test]
    fn copying_removing_and_arranging_keep_things_together() {
        let mut app = app();
        // what's on an artboard goes along with it
        app.doc.boards[0].name = "Side".into();
        let n = app.doc.copy_board(0).unwrap();
        assert_eq!((app.doc.boards[n].name.as_str(), app.doc.on_board(n).len()), ("Side 2", 1));
        app.doc.remove_board(1);
        assert_eq!((app.doc.boards.len(), app.doc.shapes.len()), (3, 3));
        app.doc.reorder_board(2, true);
        app.doc.tidy_boards();
        for i in 0..3 {
            let on = app.doc.on_board(i);
            assert_eq!(on.len(), 1);
            assert!((app.doc.shapes[on[0]].bbox().center() - app.doc.boards[i].at).dist(p2(50.0, 50.0)) < 1e-6);
            for k in i + 1..3 {
                assert!(!crate::boardui::overlap(&app.doc.boards[i].rect(), &app.doc.boards[k].rect()));
            }
        }
        // growing one makes room
        app.doc.resize_boards(&[(0, 2000.0, 600.0)], [2, 2]);
        assert!(!crate::boardui::overlap(&app.doc.boards[0].rect(), &app.doc.boards[1].rect()));
        assert_eq!(app.doc.on_board(1).len(), 1);
        // the last one stays
        app.doc.remove_board(2);
        app.doc.remove_board(1);
        app.doc.remove_board(0);
        assert_eq!(app.doc.boards.len(), 1);
    }

    #[test]
    fn files_come_in_as_artboards_with_their_settings() {
        let file = |speed: f64| {
            let mut d = Document { shapes: vec![rect(50.0, 50.0, 0)], ..Default::default() };
            d.sync_cuts();
            d.cut_mut(0).speed = speed;
            crate::lbrn::save_string(&d, &[]).into_bytes()
        };
        let mut app = App::new(Default::default());
        (app.settings.device.width, app.settings.device.height) = (900.0, 600.0);
        app.keep_boards();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50"><rect x="10" y="5" width="20" height="10" fill="none" stroke="#ff0000"/></svg>"##;
        app.add_files_as_boards(vec![("Side.lbrn2".into(), file(12.0)), ("Door.lbrn2".into(), file(12.0)), ("Glass.lbrn2".into(), file(3.0)), ("Logo.svg".into(), svg.to_vec()), ("notes.xyz".into(), vec![1, 2, 3])], 0.0);
        assert_eq!(app.doc.boards.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Side", "Door", "Glass", "Logo"], "the empty first artboard made room");
        assert_eq!((0..4).map(|i| app.doc.on_board(i).len()).collect::<Vec<_>>(), [1, 1, 1, 1]);
        // the same settings are shared; other ones stay with their artboard
        assert_eq!(app.doc.boards.iter().map(|b| b.own.is_some()).collect::<Vec<_>>(), [false, false, true, false]);
        for (i, v) in [(0, 12.0), (1, 12.0), (2, 3.0)] {
            assert_eq!(app.doc.cuts_of(i).iter().find(|c| c.index == 0).unwrap().speed, v);
        }
        // a whole .lcab file adds all of its artboards
        let mine = app.project_bytes(true).unwrap();
        app.add_files_as_boards(vec![("Project.lcab".into(), mine)], 0.0);
        assert_eq!(app.doc.boards.len(), 8);
        assert_eq!(app.doc.boards[4].name, "Side 2");
        assert_eq!(app.doc.cuts_of(6).iter().find(|c| c.index == 0).unwrap().speed, 3.0);
    }

    #[test]
    fn saving_puts_every_artboard_in_one_lcab_and_one_in_a_lightburn_file() {
        let dir = std::env::temp_dir().join(format!("lcab-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app();
        app.save_to(dir.join("Cabinet"), 0.0);
        let p = dir.join("Cabinet.lcab");
        assert_eq!((app.path.as_deref(), app.dirty), (Some(p.as_path()), false));
        // LightBurn's format holds one sheet, so the project itself stays where it was, still unsaved
        app.pick_board(2);
        app.dirty = true;
        app.save_to(dir.join("One.lbrn2"), 0.0);
        assert_eq!((app.path.as_deref(), app.dirty), (Some(p.as_path()), true));
        let one = crate::lbrn::load_str(&std::fs::read_to_string(dir.join("One.lbrn2")).unwrap()).unwrap().doc;
        assert_eq!(one.shapes.len(), 1);
        assert!(one.shapes[0].bbox().center().dist(p2(50.0, 50.0)) < 1e-6);
        // and opening the .lcab brings them all back
        let bytes = std::fs::read(&p).unwrap();
        app.open_bytes("Cabinet.lcab", bytes, Some(p.clone()), 0.0);
        assert_eq!((app.doc.boards.len(), app.doc.shapes.len()), (3, 3));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_start_point_set_by_hand_is_where_the_laser_starts() {
        let mut app = app();
        app.settings.device.opt.best_start = true;
        app.doc.shapes[0].starts = vec![p2(0.0, 5.0)];
        let j = app.machine_job();
        let first = j.moves.iter().find(|m| m.power > 0.0).unwrap();
        assert!(first.from.dist(p2(50.0, 55.0)) < 1e-6, "{first:?}");
        assert!((j.cut_length - 40.0).abs() < 1e-6, "and all the way round");
        app.doc.cut_mut(0).kerf = 0.2;
        let j = app.machine_job();
        assert!(j.moves.iter().find(|m| m.power > 0.0).unwrap().from.dist(p2(50.0, 55.0)) < 0.3, "also with a kerf");
    }
}
