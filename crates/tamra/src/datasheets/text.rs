// SPDX-License-Identifier: GPL-3.0-or-later
//! The text of a PDF as it stands on the page. In a datasheet the place of a number says whether it
//! is the lowest or the highest value, so columns stay columns.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pdf_extract::{output_doc_page, Document, MediaBox, OutputDev, OutputError, Transform};

/// Farther to the right nothing is kept in its column.
const WIDEST: usize = 240;

pub struct Pdf {
    document: Document,
    /// Pages that were read before.
    read: Vec<Option<Result<String, String>>>,
    of: Stamp,
}

type Stamp = (PathBuf, u64, Option<SystemTime>);

impl Pdf {
    pub fn open(path: &Path) -> Result<Self, String> {
        let cannot = |e: String| format!("{} could not be read as a PDF: {e}", path.display());
        let of = stamp(path).map_err(|e| cannot(e.to_string()))?;
        let mut document = Document::load(path).map_err(|e| cannot(e.to_string()))?;
        // Many makers only forbid changes, which needs no password to read.
        if document.is_encrypted() && document.decrypt("").is_err() {
            return Err(cannot("it needs a password".to_owned()));
        }
        let read = vec![None; document.get_pages().len()];
        Ok(Self { document, read, of })
    }

    /// Whether it is this file, and the file is still the same.
    pub fn is(&self, path: &Path) -> bool {
        stamp(path).is_ok_and(|now| now == self.of)
    }

    pub fn pages(&self) -> usize {
        self.read.len()
    }

    /// The text of a page. The first page is 1.
    pub fn page(&mut self, number: usize) -> Result<String, String> {
        let Some(kept) = number.checked_sub(1).and_then(|i| self.read.get_mut(i)) else {
            return Err(format!("There is no page {number}."));
        };
        let document = &self.document;
        let read = || {
            let mut page = Page::default();
            // It panics on some files that are not as it expects.
            let reading = std::panic::AssertUnwindSafe(|| output_doc_page(document, &mut page, number as u32));
            match std::panic::catch_unwind(reading) {
                Ok(Ok(())) => Ok(page.text()),
                _ => Err(format!("Page {number} could not be read.")),
            }
        };
        kept.get_or_insert_with(read).clone()
    }
}

fn stamp(path: &Path) -> std::io::Result<Stamp> {
    let about = File::open(path)?.metadata()?;
    Ok((path.to_owned(), about.len(), about.modified().ok()))
}

#[derive(Debug, Clone)]
struct Glyph {
    /// Along the line.
    at: f64,
    end: f64,
    /// Across the lines, downwards.
    down: f64,
    size: f64,
    text: String,
}

/// The characters of a page, by the direction that they are written in: to the right, up, to the
/// left and down.
#[derive(Default)]
struct Page([Vec<Glyph>; 4]);

impl OutputDev for Page {
    fn begin_page(&mut self, _: u32, _: &MediaBox, _: Option<(f64, f64, f64, f64)>) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn output_character(
        &mut self,
        place: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        text: &str,
    ) -> Result<(), OutputError> {
        let size = (place.m21.hypot(place.m22) * font_size).abs();
        let long = (place.m11.hypot(place.m12) * font_size * width).abs();
        let (x, y) = (place.m31, place.m32);
        if text.trim().is_empty() || ![size, long, x, y].iter().all(|n| n.is_finite()) || size <= 0.0 {
            return Ok(());
        }
        let quarter = (place.m12.atan2(place.m11) / std::f64::consts::FRAC_PI_2).round() as i32;
        let quarter = quarter.rem_euclid(4) as usize;
        let (at, down) = [(x, -y), (y, x), (-x, y), (-y, -x)][quarter];
        self.0[quarter].push(Glyph {
            at,
            end: at + long,
            down,
            size,
            text: written_out(text),
        });
        Ok(())
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// Letters that are drawn as one sign are found as letters.
fn written_out(text: &str) -> String {
    let long = |c: char| match c {
        '\u{fb00}' => "ff",
        '\u{fb01}' => "fi",
        '\u{fb02}' => "fl",
        '\u{fb03}' => "ffi",
        '\u{fb04}' => "ffl",
        _ => "",
    };
    let mut all = String::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        match long(c) {
            "" => all.push(c),
            letters => all.push_str(letters),
        }
    }
    all
}

/// The same for signs that look the same, and for capitals.
pub fn folded(text: &str) -> String {
    let same = |c| match c {
        '\u{2126}' => '\u{3a9}',
        '\u{b5}' => '\u{3bc}',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        c => c,
    };
    text.chars().map(same).collect::<String>().to_lowercase()
}

impl Page {
    /// The direction with the most text first: a wide table often stands on its side.
    fn text(self) -> String {
        let mut parts = Vec::from(self.0);
        parts.retain(|glyphs| !glyphs.is_empty());
        parts.sort_by_key(|glyphs| std::cmp::Reverse(glyphs.len()));
        let texts: Vec<_> = parts.into_iter().map(laid_out).collect();
        texts.join("\n\n(written in another direction)\n")
    }
}

fn laid_out(mut glyphs: Vec<Glyph>) -> String {
    let left = glyphs.iter().map(|g| g.at).fold(f64::INFINITY, f64::min);
    let mut widths: Vec<f64> = glyphs.iter().map(|g| g.end - g.at).filter(|w| *w > 0.0).collect();
    widths.sort_by(f64::total_cmp);
    let cell = widths.get(widths.len() / 2).copied().unwrap_or(1.0);
    let mut text = String::new();
    let mut last: Option<(f64, f64)> = None;
    glyphs.sort_by(|a, b| a.down.total_cmp(&b.down).then(a.at.total_cmp(&b.at)));
    for mut line in lines(glyphs) {
        let (down, size) = base(&line);
        if let Some((before, height)) = last {
            text.push('\n');
            if down - before > 1.8 * size.max(height) {
                text.push('\n');
            }
        }
        last = Some((down, size));
        line.sort_by(|a, b| a.at.total_cmp(&b.at));
        text.push_str(&one_line(&line, left, cell));
    }
    text
}

/// Where the largest characters stand, and their size. An index stands a bit beside that.
fn base(line: &[Glyph]) -> (f64, f64) {
    let largest = line.iter().max_by(|a, b| a.size.total_cmp(&b.size));
    largest.map_or((0.0, 0.0), |g| (g.down, g.size))
}

fn lines(glyphs: Vec<Glyph>) -> Vec<Vec<Glyph>> {
    let mut lines: Vec<(f64, f64, Vec<Glyph>)> = vec![];
    for glyph in glyphs {
        // An index may stand so low that it looks like a line of its own.
        let mut above = lines.iter_mut().rev().take(3);
        if let Some((_, _, line)) = above.find(|(down, size, line)| is_index(&glyph, *down, *size, line)) {
            line.push(glyph);
            continue;
        }
        match lines.last_mut() {
            Some((down, size, line)) if glyph.down - *down <= 0.5 * size.max(glyph.size) => {
                if glyph.size > *size {
                    (*down, *size) = (glyph.down, glyph.size);
                }
                line.push(glyph);
            }
            _ => lines.push((glyph.down, glyph.size, vec![glyph])),
        }
    }
    lines.into_iter().map(|(_, _, line)| line).collect()
}

/// Whether a small character follows one of a line closely, a bit lower.
fn is_index(glyph: &Glyph, down: f64, size: f64, line: &[Glyph]) -> bool {
    glyph.size < 0.85 * size
        && (0.0..0.8 * size).contains(&(glyph.down - down))
        && line.iter().any(|g| (glyph.at - g.end).abs() < 0.2 * size)
}

fn one_line(line: &[Glyph], left: f64, cell: f64) -> String {
    let mut text = String::new();
    let mut long = 0;
    let mut last: Option<&Glyph> = None;
    for glyph in line {
        // Some programs write a character twice to make it bold.
        if last.is_some_and(|l| l.text == glyph.text && (glyph.at - l.at).abs() < 0.1 * glyph.size) {
            continue;
        }
        let gap = last.map_or(f64::INFINITY, |l| (glyph.at - l.end) / l.size.min(glyph.size));
        let column = (((glyph.at - left) / cell).round().max(0.0) as usize).min(WIDEST);
        let space = match last {
            None => column,
            Some(_) if gap > 1.0 => column.saturating_sub(long).max(2),
            Some(_) => usize::from(gap > 0.15),
        };
        text.extend(std::iter::repeat_n(' ', space));
        text.push_str(&glyph.text);
        long += space + glyph.text.chars().count();
        last = Some(glyph);
    }
    text
}

#[cfg(test)]
pub mod tests {
    use pdf_extract::content::{Content, Operation};
    use pdf_extract::{dictionary, Object, Stream};

    use super::*;

    /// Each page has texts with their place and size.
    pub fn write(path: &Path, pages: &[&[(f64, f64, f64, &str)]]) {
        let mut document = Document::with_version("1.5");
        let tree = document.new_object_id();
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier", "Encoding" => "WinAnsiEncoding",
            "FirstChar" => 32, "LastChar" => 126, "Widths" => vec![Object::from(600); 95],
        });
        let fonts = document.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
        let pages: Vec<Object> = pages
            .iter()
            .map(|texts| {
                let real = |n: f64| Object::Real(n as f32);
                let operations = texts.iter().flat_map(|(x, y, size, text)| {
                    [
                        Operation::new("BT", vec![]),
                        Operation::new("Tf", vec!["F1".into(), real(*size)]),
                        Operation::new("Td", vec![real(*x), real(*y)]),
                        Operation::new("Tj", vec![Object::string_literal(*text)]),
                        Operation::new("ET", vec![]),
                    ]
                });
                let content = Content::<Vec<_>> {
                    operations: operations.collect(),
                };
                let content = document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
                let page = dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => content };
                document.add_object(page).into()
            })
            .collect();
        let count = pages.len() as i64;
        let all = dictionary! {
            "Type" => "Pages", "Kids" => pages, "Count" => count, "Resources" => fonts,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        };
        document.objects.insert(tree, Object::Dictionary(all));
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        document.trailer.set("Root", catalog);
        document.save(path).unwrap();
    }

    #[test]
    fn keeps_a_value_in_its_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        let table: &[_] = &[
            (50.0, 700.0, 10.0, "Parameter"),
            (200.0, 700.0, 10.0, "MIN"),
            (260.0, 700.0, 10.0, "TYP"),
            (320.0, 700.0, 10.0, "MAX"),
            // Drawn in another order than it is read, with the index below the line.
            (320.0, 685.0, 10.0, "6.0"),
            (56.0, 683.0, 6.0, "IN"),
            (50.0, 685.0, 10.0, "V"),
            (50.0, 670.0, 10.0, "Pulldown"),
            (260.0, 670.0, 10.0, "500"),
        ];
        write(&path, &[&[(50.0, 700.0, 20.0, "XR33 regulator")], table]);
        let mut pdf = Pdf::open(&path).unwrap();
        assert_eq!(pdf.pages(), 2);
        assert_eq!(pdf.page(1).unwrap(), "XR33 regulator");
        let text = pdf.page(2).unwrap();
        let [head, supply, pulldown] = text.lines().collect::<Vec<_>>()[..] else {
            panic!("{text}")
        };
        assert!(supply.starts_with("VIN "), "{text}");
        assert_eq!(supply.find("6.0"), head.find("MAX"), "{text}");
        assert_eq!(pulldown.find("500"), head.find("TYP"), "{text}");
        assert!(pdf.page(3).is_err() && pdf.page(0).is_err());
    }

    #[test]
    fn keeps_a_low_index_with_its_letter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        let table: &[_] = &[
            (50.0, 700.0, 10.0, "V"),
            (56.0, 693.5, 6.0, "IH"),
            (200.0, 700.0, 10.0, "2.0"),
            // Small text of a neighbouring cell is no index.
            (300.0, 693.5, 6.0, "see note"),
            (50.0, 686.0, 10.0, "V"),
            (56.0, 679.5, 6.0, "IL"),
            (200.0, 686.0, 10.0, "0.8"),
        ];
        write(&path, &[table]);
        let text = Pdf::open(&path).unwrap().page(1).unwrap();
        let lines: Vec<Vec<_>> = text.lines().map(|l| l.split_whitespace().collect()).collect();
        assert_eq!(
            lines,
            [vec!["VIH", "2.0"], vec!["see", "note"], vec!["VIL", "0.8"]],
            "{text}"
        );
    }

    #[test]
    fn finds_signs_in_any_form() {
        assert_eq!(written_out("con\u{fb01}gure"), "configure");
        assert_eq!(
            folded("\u{2212}40 k\u{2126} 1 \u{b5}F"),
            folded("-40 K\u{3a9} 1 \u{3bc}f")
        );
    }

    #[test]
    fn says_what_is_no_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        std::fs::write(&path, "<html>").unwrap();
        assert!(Pdf::open(&path).err().unwrap().contains("could not be read as a PDF"));
    }
}
