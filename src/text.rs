//! Text to vector outlines, using an installed system font (see `fonts.rs`) or the built-in font.

use crate::geom::*;
use crate::model::{TextFlow, TextSide, TextStyle};
use ab_glyph::{Font, FontArc, OutlineCurve};
use std::sync::OnceLock;

fn default_font() -> Option<&'static FontArc> {
    static FONT: OnceLock<Option<FontArc>> = OnceLock::new();
    FONT.get_or_init(|| {
        let defs = egui::FontDefinitions::default();
        let name = defs.families.get(&egui::FontFamily::Proportional).and_then(|v| v.first().cloned())?;
        let data = defs.font_data.get(&name)?;
        FontArc::try_from_vec((*data.font).as_ref().to_vec()).ok()
    })
    .as_ref()
}

/// Where a line `wide` starts, left of the text's own zero (which is the text's left, middle or right).
fn line_start(style: &TextStyle, wide: f64) -> f64 {
    match style.side {
        // (on a curve the middle is what sits on it, and Shift along moves it)
        _ if style.path.is_some() => wide / 2.0,
        TextSide::Start => 0.0,
        TextSide::Middle => wide / 2.0,
        TextSide::End => wide,
    }
}

/// How far all lines move up so that the text's own zero is its top, its middle or its bottom (mm). `down`: how
/// far each line is below the one before.
fn level_shift(style: &TextStyle, lines: usize, capitals: f64, down: f64) -> f64 {
    let last = lines.saturating_sub(1) as f64 * down;
    match style.level {
        _ if style.path.is_some() => 0.0,
        None => 0.0,
        Some(TextSide::Start) => -capitals,
        Some(TextSide::Middle) => (last - capitals) / 2.0,
        Some(TextSide::End) => last,
    }
}

/// How high this font's capitals are, in mm.
fn capitals(font: &FontArc, scale: f64, height: f64) -> f64 {
    let h = font.outline(font.glyph_id('H')).map(|o| (o.bounds.height() as f64).abs() * scale).unwrap_or(height);
    if h > height * 0.3 { h } else { height }
}

/// How far each line is below the one before, in mm.
fn line_down(style: &TextStyle, height: f64) -> f64 {
    // (the font's own height is 1.4 times the letters')
    (height * 1.4 * 1.15 + style.line_spacing).max(0.0)
}

/// Outlines for `text` with cap-ish height `height` mm, baseline at y=0, centered horizontally.
/// Y axis points up (workspace convention). `font_spec` is a Qt-style font description.
pub fn text_outline(text: &str, font_spec: &str, height: f64, style: &TextStyle, tol: f64) -> Vec<Vec<P2>> {
    let spec = crate::fonts::FontSpec::parse(font_spec);
    let chosen = crate::fonts::load_face(&spec);
    // bold / italic the font has no face for are simulated: outlines grown a little, or slanted
    let (fake_bold, fake_italic) = chosen.as_ref().map(|l| (l.fake_bold, l.fake_italic)).unwrap_or((spec.bold, spec.italic));
    let font: &FontArc = match chosen.as_ref().map(|l| &l.font) {
        Some(f) => f,
        None => match default_font() {
            Some(f) => f,
            None => return Vec::new(),
        },
    };
    let text = style.case.apply(text);
    let units = font.height_unscaled() as f64;
    let scale = if units > 0.0 { height * 1.4 / units } else { 1.0 };
    let spacing_units = style.letter_spacing / scale.max(1e-9);
    let em = font.units_per_em().map(|e| e as f64).unwrap_or(units);
    let bold_grow = if fake_bold { em * BOLD_GROW } else { 0.0 };
    let mut lines_out: Vec<Vec<P2>> = Vec::new();
    // stacked letters: every line is a column, set next to each other at the end
    let stacked = style.flow == TextFlow::Stacked && style.path.is_none();
    let mut columns: Vec<Vec<Vec<Vec<P2>>>> = Vec::new();
    // on a curve the text is one line
    let text = if style.path.is_some() { text.lines().collect::<Vec<_>>().join(" ") } else { text };
    let down = line_down(style, height);
    let shift = level_shift(style, text.lines().count(), capitals(font, scale, height), down);
    for (li, line) in text.lines().enumerate() {
        // where each glyph's middle is along the line (font units, from the line's start)
        let mut centers: Vec<f64> = Vec::new();
        let mut pen = 0.0f64;
        // one entry per glyph so welding can merge them
        let mut glyphs: Vec<Vec<Vec<P2>>> = Vec::new();
        let mut prev: Option<ab_glyph::GlyphId> = None;
        for ch in line.chars() {
            let gid = font.glyph_id(ch);
            if let Some(p) = prev {
                pen += font.kern_unscaled(p, gid) as f64;
            }
            let mut glyph_lines: Vec<Vec<P2>> = Vec::new();
            if let Some(outline) = font.outline(gid) {
                let mut cur: Vec<P2> = Vec::new();
                let mut last: Option<P2> = None;
                for c in &outline.curves {
                    let (start, end) = match c {
                        OutlineCurve::Line(a, b) => (pt(*a), pt(*b)),
                        OutlineCurve::Quad(a, _, b) => (pt(*a), pt(*b)),
                        OutlineCurve::Cubic(a, _, _, b) => (pt(*a), pt(*b)),
                    };
                    if last.map(|l| l.dist(start) > 1e-3).unwrap_or(true) {
                        if cur.len() > 1 {
                            glyph_lines.push(offset(&cur, pen));
                        }
                        cur = vec![start];
                    }
                    match c {
                        OutlineCurve::Line(_, _) => cur.push(end),
                        OutlineCurve::Quad(_, q, _) => flatten_quad(start, pt(*q), end, tol / scale.max(1e-9), &mut cur),
                        OutlineCurve::Cubic(_, q1, q2, _) => flatten_cubic(start, pt(*q1), pt(*q2), end, tol / scale.max(1e-9), &mut cur),
                    }
                    last = Some(end);
                }
                if cur.len() > 1 {
                    glyph_lines.push(offset(&cur, pen));
                }
            }
            if fake_italic {
                for l in &mut glyph_lines {
                    for p in l.iter_mut() {
                        p.x += ITALIC_SLANT * p.y;
                    }
                }
            }
            if bold_grow > 0.0 && !glyph_lines.is_empty() {
                let closed: Vec<Vec<P2>> = glyph_lines.into_iter().map(close).collect();
                glyph_lines = crate::ops::grow(&closed, bold_grow);
                // shift right so the letter keeps its left edge, and widen its advance to match
                for l in &mut glyph_lines {
                    for p in l.iter_mut() {
                        p.x += bold_grow;
                    }
                }
            }
            glyphs.push(glyph_lines);
            let adv = font.h_advance_unscaled(gid) as f64 + 2.0 * bold_grow;
            centers.push(pen + adv / 2.0);
            pen += adv + spacing_units;
            prev = Some(gid);
        }
        if stacked {
            columns.push(glyphs.into_iter().map(|g| g.into_iter().map(|l| close(l).into_iter().map(|p| p * scale).collect()).collect()).collect());
            continue;
        }
        if !glyphs.is_empty() {
            pen -= spacing_units;
        }
        let half = line_start(style, pen);
        let dy = shift - li as f64 * down;
        let place = |l: Vec<P2>| -> Vec<P2> { l.into_iter().map(|p| p2((p.x - half) * scale, p.y * scale + dy)).collect() };
        if let Some(tp) = &style.path {
            // each letter keeps its shape and is turned to follow the curve at its middle
            let cap = height;
            let placed: Vec<Vec<Vec<P2>>> = glyphs
                .into_iter()
                .zip(&centers)
                .map(|(g, c)| {
                    let mid = (c - half) * scale;
                    g.into_iter().map(close).map(place).map(|l| l.into_iter().map(|p| along(tp, mid, p2(p.x - mid, p.y), cap)).collect::<Vec<P2>>()).collect()
                })
                .collect();
            // letters that crowd together on a tight curve are merged, when weld is on
            if style.weld {
                lines_out.extend(weld(placed));
            } else {
                lines_out.extend(placed.into_iter().flatten());
            }
            continue;
        }
        if style.weld {
            lines_out.extend(weld(glyphs.into_iter().map(|g| g.into_iter().map(close).map(place).collect()).collect()));
        } else {
            for g in glyphs {
                lines_out.extend(g.into_iter().map(place));
            }
        }
    }
    if stacked {
        return stack(columns, height, style);
    }
    if style.flow == TextFlow::Turned && style.path.is_none() {
        // a quarter turn clockwise, about the middle of the first line's capitals
        let m = height / 2.0;
        for p in lines_out.iter_mut().flatten() {
            *p = p2(p.y - m, m - p.x);
        }
    }
    lines_out
}

/// Lines just under some words of a text (byte ranges), where `text_outline` puts them. Not for text on a curve.
/// Stacked letters get a line beside them.
pub fn word_lines(text: &str, font_spec: &str, height: f64, style: &TextStyle, words: &[std::ops::Range<usize>]) -> Vec<[P2; 2]> {
    let stacked = style.flow == TextFlow::Stacked;
    // the same text with everything but the word left out would move, so measure what comes before and with it
    let one = TextStyle { flow: TextFlow::Across, path: None, warp: None, weld: false, ..style.clone() };
    let spec = crate::fonts::FontSpec::parse(font_spec);
    let chosen = crate::fonts::load_face(&spec);
    let fake_bold = chosen.as_ref().map(|l| l.fake_bold).unwrap_or(spec.bold);
    let Some(font) = chosen.as_ref().map(|l| &l.font).or_else(|| default_font()) else { return Vec::new() };
    let units = font.height_unscaled() as f64;
    let scale = if units > 0.0 { height * 1.4 / units } else { 1.0 };
    let em = font.units_per_em().map(|e| e as f64).unwrap_or(units);
    let extra = one.letter_spacing / scale.max(1e-9) + if fake_bold { 2.0 * em * BOLD_GROW } else { 0.0 };
    let wide = |s: &str| -> f64 {
        let mut prev = None;
        let mut w = 0.0;
        for ch in s.chars() {
            let g = font.glyph_id(ch);
            if let Some(p) = prev {
                w += font.kern_unscaled(p, g) as f64;
            }
            w += font.h_advance_unscaled(g) as f64 + extra;
            prev = Some(g);
        }
        w
    };
    let mut out = Vec::new();
    let mut start = 0;
    let down = line_down(style, height);
    let shift = level_shift(style, text.lines().count(), capitals(font, scale, height), down);
    for (li, line) in text.split('\n').enumerate() {
        let here = start..start + line.len();
        start = here.end + 1;
        for w in words.iter().filter(|w| w.start >= here.start && w.end <= here.end) {
            let (from, to) = (w.start - here.start, w.end - here.start);
            let case = |s: &str| one.case.apply(s);
            if stacked {
                // beside the letters: their heights, measured by laying out the column's letters up to there
                let lay = |s: &str| {
                    let l = text_outline(s, font_spec, height, &TextStyle { flow: TextFlow::Stacked, path: None, warp: None, ..style.clone() }, 0.5);
                    BBox::from_points(l.iter().flatten())
                };
                let all = text_outline(text, font_spec, height, &TextStyle { path: None, warp: None, ..style.clone() }, 0.5);
                let whole = BBox::from_points(all.iter().flatten());
                if text.contains('\n') {
                    // (several columns: under the whole text)
                    out.push([p2(whole.min.x, whole.min.y - height * 0.18), p2(whole.max.x, whole.min.y - height * 0.18)]);
                    continue;
                }
                let before = if from == 0 { height } else { lay(&line[..from]).min.y - height * STACK_GAP };
                out.push([p2(whole.min.x - height * 0.18, before), p2(whole.min.x - height * 0.18, lay(&line[..to]).min.y)]);
                continue;
            }
            let half = line_start(style, wide(&case(line)) - if line.is_empty() { 0.0 } else { one.letter_spacing / scale.max(1e-9) });
            let y = shift - li as f64 * down - height * 0.18;
            let x = |s: &str| (wide(&case(s)) - half) * scale;
            let mut l = [p2(x(&line[..from]), y), p2(x(&line[..to]) - one.letter_spacing, y)];
            if style.flow == TextFlow::Turned {
                let m = height / 2.0;
                l = l.map(|p| p2(p.y - m, m - p.x));
            }
            out.push(l);
        }
    }
    out
}

/// The space between stacked letters, and between columns, as a part of the text's height.
const STACK_GAP: f64 = 0.24;
const COLUMN_GAP: f64 = 0.6;

/// Letters one below the other, each in the middle of its column: the same space between all of them, whatever
/// their height. The first letter stays where the text was.
fn stack(columns: Vec<Vec<Vec<Vec<P2>>>>, height: f64, style: &TextStyle) -> Vec<Vec<P2>> {
    let bounds = |g: &[Vec<P2>]| BBox::from_points(g.iter().flatten());
    let gap = (height * STACK_GAP + style.letter_spacing).max(-height * 0.5);
    let wide = columns.iter().map(|c| c.iter().map(|g| bounds(g)).filter(|b| !b.is_empty()).map(|b| b.width()).fold(height * 0.3, f64::max)).collect::<Vec<_>>();
    let between = (height * COLUMN_GAP + style.line_spacing).max(0.0);
    let total: f64 = wide.iter().sum::<f64>() + between * wide.len().saturating_sub(1) as f64;
    let mut x = -total / 2.0;
    let mut out = Vec::new();
    for (col, w) in columns.into_iter().zip(wide) {
        let mid = x + w / 2.0;
        x += w + between;
        // capitals are as high as the text's height, near enough: every column starts there
        let mut top = height;
        let mut placed: Vec<Vec<Vec<P2>>> = Vec::new();
        for g in col {
            let b = bounds(&g);
            if b.is_empty() {
                // a space
                top -= height * 0.5;
                continue;
            }
            let d = p2(mid - b.center().x, top - b.max.y);
            placed.push(g.into_iter().map(|l| l.into_iter().map(|p| p + d).collect()).collect());
            top -= b.height() + gap;
        }
        if style.weld {
            out.extend(weld(placed));
        } else {
            out.extend(placed.into_iter().flatten());
        }
    }
    out
}

/// Where a point of a letter goes on a text path: `s` is the letter's middle along the text (mm from the text's
/// middle), `local` the point relative to it (x along, y up from the baseline), `cap` the text height.
pub fn along(tp: &crate::model::TextPath, s: f64, local: P2, cap: f64) -> P2 {
    let s = s + tp.offset;
    if tp.curve.len() < 2 {
        // a circle around the text's position: over the top clockwise, or inside along the bottom
        let r = tp.radius.max(0.1);
        let (inside, flip) = (tp.inside, tp.flip);
        // the angle where the letter's middle sits, and the direction the text runs
        let (a, dir) = match (inside, flip) {
            (false, false) => (std::f64::consts::FRAC_PI_2 - s / r, -1.0),
            (true, false) => (-std::f64::consts::FRAC_PI_2 + s / r, 1.0),
            (false, true) => (-std::f64::consts::FRAC_PI_2 + s / r, 1.0),
            (true, true) => (std::f64::consts::FRAC_PI_2 - s / r, -1.0),
        };
        let base = p2(r * a.cos(), r * a.sin());
        // the text's direction along the circle, and "up" for the letters (to its left)
        let t = p2(-a.sin() * dir, a.cos() * dir);
        let up = p2(-t.y, t.x);
        return base + t * local.x + up * local.y;
    }
    // a curve: measured from its middle; letters on its left (the top, going left to right), or hanging below
    let pts: Vec<P2> = if tp.flip { tp.curve.iter().rev().copied().collect() } else { tp.curve.clone() };
    let total: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
    let target = total / 2.0 + s;
    // the direction at the start: of the first piece that has a length
    let t0 = pts.windows(2).map(|w| w[1] - w[0]).find(|d| d.len() > 1e-12).map(|d| d.normalized()).unwrap_or(p2(1.0, 0.0));
    let (mut run, mut base, mut t) = (0.0, pts[0], t0);
    if target <= 0.0 {
        base = pts[0] + t * target;
    } else {
        let mut found = false;
        for w in pts.windows(2) {
            let d = w[0].dist(w[1]);
            if d > 0.0 && run + d >= target {
                t = (w[1] - w[0]).normalized();
                base = w[0] + t * (target - run);
                found = true;
                break;
            }
            run += d;
            if d > 0.0 {
                t = (w[1] - w[0]).normalized();
            }
        }
        if !found {
            base = *pts.last().unwrap() + t * (target - total);
        }
    }
    let up = p2(-t.y, t.x);
    let y = if tp.inside { local.y - cap } else { local.y };
    base + t * local.x + up * y
}

/// Simulated bold: outlines grown by this much of the em size on each side.
pub const BOLD_GROW: f64 = 0.025;
/// Simulated italic: x moves right by this times the height above the baseline.
pub const ITALIC_SLANT: f64 = 0.2;

fn close(mut l: Vec<P2>) -> Vec<P2> {
    if !is_closed(&l) && l.len() > 2 {
        l.push(l[0]);
    }
    l
}

/// Union every glyph's outline so overlapping letters (script fonts, tight spacing) become one shape.
fn weld(glyphs: Vec<Vec<Vec<P2>>>) -> Vec<Vec<P2>> {
    use geo::BooleanOps;
    let mut acc: Option<geo::MultiPolygon<f64>> = None;
    for g in glyphs {
        let mp = crate::ops::to_multipolygon(&g);
        if mp.0.is_empty() {
            continue;
        }
        acc = Some(match acc {
            Some(a) => a.union(&mp),
            None => mp,
        });
    }
    acc.map(|a| crate::ops::from_multipolygon(&a)).unwrap_or_default()
}

fn pt(p: ab_glyph::Point) -> P2 {
    p2(p.x as f64, p.y as f64)
}

fn offset(l: &[P2], dx: f64) -> Vec<P2> {
    l.iter().map(|p| p2(p.x + dx, p.y)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(lines: &[Vec<P2>]) -> BBox {
        let mut b = BBox::EMPTY;
        for p in lines.iter().flatten() {
            b.add(*p);
        }
        b
    }

    #[test]
    fn bold_and_italic_are_simulated_when_the_font_has_no_such_face() {
        // the built-in font has one face only, so both are simulated
        let st = TextStyle::default();
        let plain = text_outline("Il", ",-1,100,5,50,0,0,0,0,0", 10.0, &st, 0.05);
        let bold = text_outline("Il", ",-1,100,5,75,0,0,0,0,0", 10.0, &st, 0.05);
        let italic = text_outline("Il", ",-1,100,5,50,1,0,0,0,0", 10.0, &st, 0.05);
        assert!(!plain.is_empty());
        let (p, b, i) = (bounds(&plain), bounds(&bold), bounds(&italic));
        // bold: thicker strokes, so wider and a little taller
        assert!(b.width() > p.width() + 0.2, "bold {} vs {}", b.width(), p.width());
        assert!(b.height() > p.height());
        // italic: same height, leaning right (wider, top moved right)
        assert!((i.height() - p.height()).abs() < 1e-6);
        assert!(i.width() > p.width() + 0.5, "italic {} vs {}", i.width(), p.width());
        assert_eq!(crate::fonts::simulated(&crate::fonts::FontSpec::parse(",-1,100,5,75,1,0,0,0,0")), (true, true));
    }

    #[test]
    fn text_follows_a_circle_or_a_curve() {
        use crate::model::TextPath;
        let font = crate::fonts::DEFAULT_FONT;
        let style = |tp: TextPath| TextStyle { path: Some(tp), ..Default::default() };
        let dist = |lines: &[Vec<P2>]| lines.iter().flatten().map(|p| p.len()).fold((f64::INFINITY, 0.0f64), |(lo, hi), d| (lo.min(d), hi.max(d)));
        // outside a 30 mm circle: every point between the circle and a letter's height (plus descenders) out
        let out = text_outline("HELLO", font, 5.0, &style(TextPath { radius: 30.0, ..Default::default() }), 0.05);
        assert!(!out.is_empty());
        let (lo, hi) = dist(&out);
        assert!(lo > 29.5 && hi < 37.5, "{lo} {hi}");
        // over the top
        assert!(out.iter().flatten().all(|p| p.y > 0.0));
        // inside: along the bottom, within the circle
        let inside = text_outline("HELLO", font, 5.0, &style(TextPath { radius: 30.0, inside: true, ..Default::default() }), 0.05);
        let (lo, hi) = dist(&inside);
        assert!(lo > 22.5 && hi < 30.5, "{lo} {hi}");
        assert!(inside.iter().flatten().all(|p| p.y < 0.0));
        // a straight curve gives the same as straight text
        let flat = text_outline("Hi", font, 5.0, &TextStyle::default(), 0.05);
        let on_line = text_outline("Hi", font, 5.0, &style(TextPath { curve: vec![p2(-50.0, 0.0), p2(50.0, 0.0)], ..Default::default() }), 0.05);
        let b = |l: &[Vec<P2>]| l.iter().flatten().fold(BBox::EMPTY, |mut b, p| {
            b.add(*p);
            b
        });
        let (a, c) = (b(&flat), b(&on_line));
        assert!(a.min.dist(c.min) < 1e-6 && a.max.dist(c.max) < 1e-6, "{a:?} {c:?}");
        // shifted along it
        let moved = text_outline("Hi", font, 5.0, &style(TextPath { curve: vec![p2(-50.0, 0.0), p2(50.0, 0.0)], offset: 10.0, ..Default::default() }), 0.05);
        assert!((b(&moved).min.x - (a.min.x + 10.0)).abs() < 1e-6);
    }

    #[test]
    fn stacked_letters_stand_one_below_the_other_and_turned_text_lies_on_its_side() {
        let font = crate::fonts::DEFAULT_FONT;
        let with = |t: &str, flow: TextFlow, sp: f64| text_outline(t, font, 10.0, &TextStyle { flow, letter_spacing: sp, ..Default::default() }, 0.05);
        // one outline each: H I L
        let s = with("HIL", TextFlow::Stacked, 0.0);
        assert_eq!(s.len(), 3);
        let b: Vec<BBox> = s.iter().map(|l| BBox::from_points(l)).collect();
        for k in 0..3 {
            assert!(b[k].center().x.abs() < 1e-6, "in the middle of the column");
        }
        let gaps = [b[0].min.y - b[1].max.y, b[1].min.y - b[2].max.y];
        assert!((gaps[0] - 2.4).abs() < 1e-6 && (gaps[1] - 2.4).abs() < 1e-6, "{gaps:?}");
        // the letters themselves are the same size as in normal text
        let flat = with("H", TextFlow::Across, 0.0);
        assert!((BBox::from_points(&flat[0]).height() - b[0].height()).abs() < 1e-6);
        // letter spacing opens it up, a space leaves a gap, a second line is a second column to the right
        let wide = with("HI", TextFlow::Stacked, 3.0);
        assert!((BBox::from_points(&wide[0]).min.y - BBox::from_points(&wide[1]).max.y - 5.4).abs() < 1e-6);
        let two = with("H\nI", TextFlow::Stacked, 0.0);
        let (h, i) = (BBox::from_points(&two[0]), BBox::from_points(&two[1]));
        assert!(i.min.x > h.max.x && (i.max.y - h.max.y).abs() < 1e-6);
        let sp = with("H I", TextFlow::Stacked, 0.0);
        assert!((BBox::from_points(&sp[0]).min.y - BBox::from_points(&sp[1]).max.y - 7.4).abs() < 1e-6);
        // turned: the same outline, a quarter turn clockwise, so the first letter is on top
        let (a, t) = (with("HIL", TextFlow::Across, 0.0), with("HIL", TextFlow::Turned, 0.0));
        let (ba, bt) = (bounds(&a), bounds(&t));
        assert!((ba.width() - bt.height()).abs() < 1e-6 && (ba.height() - bt.width()).abs() < 1e-6);
        assert!(BBox::from_points(&t[0]).min.y > BBox::from_points(&t[2]).max.y);
        assert!((signed_area(&t[0]) - signed_area(&a[0])).abs() < 1e-6, "turned, not mirrored");
    }

    #[test]
    fn the_way_a_text_runs_is_saved() {
        use crate::model::*;
        for flow in TextFlow::ALL {
            let mut doc = Document::default();
            doc.shapes.push(Shape::new(ShapeKind::Text { text: "Up".into(), font: crate::fonts::DEFAULT_FONT.into(), height: 5.0, style: TextStyle { flow, ..Default::default() }, backup: None }, Xform::translate(30.0, 30.0), 0));
            doc.sync_cuts();
            for back in [crate::lbrn::load_str(&crate::lbrn::save_string(&doc, &[])).unwrap().doc, crate::burn::load(&crate::burn::save(&doc, &[]).unwrap()).unwrap().doc] {
                let ShapeKind::Text { style, .. } = &back.shapes[0].kind else { unreachable!() };
                assert_eq!(style.flow, flow);
            }
        }
    }

    #[test]
    fn text_paths_are_saved_in_lightburn_files() {
        use crate::model::*;
        let mut doc = Document::default();
        let style = TextStyle { path: Some(TextPath { curve: vec![p2(0.0, 0.0), p2(10.0, 5.0), p2(20.0, 0.0)], offset: 2.5, flip: true, ..Default::default() }), ..Default::default() };
        doc.shapes.push(Shape::new(ShapeKind::Text { text: "Arc".into(), font: crate::fonts::DEFAULT_FONT.into(), height: 5.0, style: style.clone(), backup: None }, Xform::translate(30.0, 30.0), 0));
        doc.sync_cuts();
        let l = crate::lbrn::load_str(&crate::lbrn::save_string(&doc, &[])).unwrap();
        let ShapeKind::Text { style: back, .. } = &l.doc.shapes[0].kind else { unreachable!() };
        assert_eq!(back.path, style.path);
    }

    /// Left, middle, right; top, middle, bottom; and the space between lines.
    #[test]
    fn lines_line_up_and_spread() {
        let lay = |t: &str, st: TextStyle| {
            let l = text_outline(t, "", 10.0, &st, 0.05);
            BBox::from_points(l.iter().flatten())
        };
        let with = |side: TextSide, level: Option<TextSide>, line_spacing: f64| TextStyle { side, level, line_spacing, ..Default::default() };
        let near = |a: f64, b: f64| (a - b).abs() < 1.3;
        let two = "HHHHHH\nH";
        let (l, m, r) = (lay(two, with(TextSide::Start, None, 0.0)), lay(two, with(TextSide::Middle, None, 0.0)), lay(two, with(TextSide::End, None, 0.0)));
        assert!(near(l.min.x, 0.0) && near(m.center().x, 0.0) && near(r.max.x, 0.0), "{l:?} {m:?} {r:?}");
        // the short line, on its own side of the long one
        let short = |side: TextSide| {
            let v = text_outline(two, "", 10.0, &with(side, None, 0.0), 0.05);
            BBox::from_points(v.iter().flatten().filter(|p| p.y < -2.0))
        };
        assert!((short(TextSide::Start).min.x - l.min.x).abs() < 1e-6 && (short(TextSide::End).max.x - r.max.x).abs() < 1e-6);
        // up and down: capitals are as high as the text's height, near enough
        let (t, c, b) = (lay(two, with(TextSide::Middle, Some(TextSide::Start), 0.0)), lay(two, with(TextSide::Middle, Some(TextSide::Middle), 0.0)), lay(two, with(TextSide::Middle, Some(TextSide::End), 0.0)));
        assert!(t.max.y.abs() < 0.1 && c.center().y.abs() < 0.1 && b.min.y.abs() < 0.1, "{t:?} {c:?} {b:?}");
        // 5 mm more between two lines makes the text 5 mm higher; nothing changes for one line
        assert!((lay(two, with(TextSide::Middle, None, 5.0)).height() - m.height() - 5.0).abs() < 1e-6);
        assert_eq!(lay("H", with(TextSide::Middle, None, 5.0)).height(), lay("H", TextStyle::default()).height());
    }

    #[test]
    fn lining_up_differently_leaves_the_text_where_it_is() {
        let mut s = crate::model::Shape::new(crate::model::ShapeKind::Text { text: "One\nlonger line".into(), font: String::new(), height: 10.0, style: TextStyle::default(), backup: None }, Xform::translate(50.0, 60.0), 0);
        let was = s.bbox();
        s.align_text(TextSide::Start, Some(TextSide::Start));
        let now = s.bbox();
        assert!((was.min - now.min).len() < 0.3 && (was.max - now.max).len() < 0.3, "{was:?} {now:?}");
        // and then it grows to the right and down only
        if let crate::model::ShapeKind::Text { text, .. } = &mut s.kind {
            text.push_str(" and more\nand a third");
        }
        let grown = s.bbox();
        assert!((grown.min.x - now.min.x).abs() < 0.5 && (grown.max.y - now.max.y).abs() < 0.3 && grown.max.x > now.max.x + 10.0 && grown.min.y < now.min.y - 5.0, "{now:?} {grown:?}");
    }
}
