// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawings made by `kicad-cli`, matched to the sheets and layers they show.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kicad_cli_runner::fab::{export_plot, PlotFormat};
use kicad_cli_runner::netlist::{export_netlist, Netlist};
use kicad_cli_runner::KicadInstall;
use tamra_core::model::{LayerView, SheetView};

/// How long one export may take.
const LIMIT: Duration = Duration::from_secs(180);

/// Draws every sheet of `root` into `out`, with its frame and title block if `framed`. Returns one
/// file per sheet, in the order given; `None` where KiCad wrote no file that is certainly that sheet's.
pub async fn schematic_svg(
    install: &KicadInstall,
    root: &Path,
    sheets: &[SheetView],
    framed: bool,
    out: &Path,
) -> Result<Vec<Option<PathBuf>>, String> {
    let mut args: Vec<OsString> = vec![
        "sch".into(),
        "export".into(),
        "svg".into(),
        // The page's own background, so that the grid behind the drawing is seen.
        "--no-background-color".into(),
        "--output".into(),
        out.into(),
        root.into(),
    ];
    if !framed {
        args.insert(3, "--exclude-drawing-sheet".into());
    }
    run(&install.cli, &args, LIMIT).await?;
    let stem = root.file_stem().unwrap_or_default().to_string_lossy();
    let names = sheets.iter().map(|s| sheet_file_name(&stem, &s.path)).collect();
    matched(out, names)
}

/// KiCad's netlist of `root`. `out` is a folder to work in. Takes longer than the drawings do.
pub async fn schematic_netlist(install: &KicadInstall, root: &Path, out: &Path) -> Result<Netlist, String> {
    export_netlist(install, root, &out.join("schematic.net"), LIMIT)
        .await
        .map_err(|e| e.to_string())
}

/// The area a drawing covers, `[left, top, width, height]`: its `viewBox`. KiCad's are in the
/// millimetres of the file that was drawn.
pub fn view_box(svg: &[u8]) -> Option<[f64; 4]> {
    let start = String::from_utf8_lossy(&svg[..svg.len().min(4096)]).into_owned();
    let tag = &start[start.find("<svg")?..];
    let tag = &tag[..tag.find('>')?];
    let quotes = ['"', '\''];
    let value = tag
        .split_once("viewBox=")?
        .1
        .strip_prefix(quotes)?
        .split(quotes)
        .next()?;
    let numbers: Vec<f64> = value.split_whitespace().map_while(|n| n.parse().ok()).collect();
    numbers.try_into().ok().filter(|b: &[f64; 4]| b[2] > 0.0 && b[3] > 0.0)
}

/// The colour that most of a layer's drawing is in. KiCad puts black into every drawing, also an
/// empty one, and draws the holes white, which can be more than all else on an inner layer.
pub fn color(svg: &[u8]) -> Option<String> {
    let mut counts: BTreeMap<&[u8], usize> = BTreeMap::new();
    for (at, _) in svg.iter().enumerate().filter(|(_, b)| **b == b'#') {
        let Some(digits) = svg.get(at + 1..at + 7) else { break };
        if digits.iter().all(u8::is_ascii_hexdigit) && digits != b"000000" {
            *counts.entry(digits).or_default() += 1;
        }
    }
    let (digits, _) = counts
        .into_iter()
        .max_by_key(|(digits, count)| (*digits != b"FFFFFF", *count))?;
    Some(format!("#{}", String::from_utf8_lossy(digits)))
}

/// Draws every layer of `board` into `out`, all cut to the same area. Returns one file per layer,
/// in the order given.
pub async fn board_svg(
    install: &KicadInstall,
    board: &Path,
    layers: &[LayerView],
    out: &Path,
) -> Result<Vec<Option<PathBuf>>, String> {
    let ids: Vec<String> = layers.iter().map(|l| l.id.clone()).collect();
    export_plot(install, board, out, PlotFormat::Svg, &ids, LIMIT)
        .await
        .map_err(|e| e.to_string())?;
    let stem = board.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let by = |name: fn(&LayerView) -> &str| layers.iter().map(|l| format!("{stem}-{}", name(l))).collect();
    // KiCad names the file after the layer's displayed name in some versions, its fixed one in others.
    let shown = matched(out, by(|l| &l.name))?;
    let fixed = matched(out, by(|l| &l.id))?;
    let files: Vec<Option<PathBuf>> = shown.into_iter().zip(fixed).map(|(a, b)| a.or(b)).collect();
    if !placed(&files) {
        place(install, board, &ids, &files, out).await?;
    }
    Ok(files)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether the drawings say where on the page they are. KiCad 10 starts all of them at 0, 0.
fn placed(files: &[Option<PathBuf>]) -> bool {
    let first = files.iter().flatten().next().and_then(|f| view_box(&read(f).ok()?));
    !matches!(first, Some([0.0, 0.0, ..]))
}

/// Puts drawings that start at 0, 0 where the board is on the page. KiCad draws the whole page for
/// that, which has everything in its place, and it is cut to the area of the drawings.
async fn place(
    install: &KicadInstall,
    board: &Path,
    ids: &[String],
    files: &[Option<PathBuf>],
    out: &Path,
) -> Result<(), String> {
    let pages = out.join("pages");
    std::fs::create_dir(&pages).map_err(|e| format!("{}: {e}", pages.display()))?;
    let args: Vec<OsString> = vec![
        "pcb".into(),
        "export".into(),
        "svg".into(),
        "--mode-multi".into(),
        "--exclude-drawing-sheet".into(),
        "--page-size-mode".into(),
        "1".into(),
        "--output".into(),
        pages.clone().into(),
        "--layers".into(),
        ids.join(",").into(),
        "--check-zones".into(),
        board.into(),
    ];
    run(&install.cli, &args, LIMIT).await?;
    let mut both = Vec::new();
    for cut in files.iter().flatten() {
        let page = pages.join(cut.file_name().unwrap_or_default());
        both.push((cut, read(cut)?, read(&page)?));
    }
    // The same shape is the first one in both drawings of a layer, unless the layer is empty.
    let Some([left, top]) = both.iter().find_map(|(_, cut, page)| {
        let ([x, y], [on_page_x, on_page_y]) = (first_place(cut)?, first_place(page)?);
        Some([on_page_x - x, on_page_y - y])
    }) else {
        return Ok(());
    };
    for (file, cut, page) in &both {
        let placed = cut_to(page, cut, [left, top]).ok_or("KiCad's drawing of the board is not as expected")?;
        std::fs::write(file, placed).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(())
}

/// The first place that a drawing's shapes name.
fn first_place(svg: &[u8]) -> Option<[f64; 2]> {
    let text = String::from_utf8_lossy(svg);
    let shape = ["<path", "<circle"].iter().filter_map(|s| text.find(s)).min()?;
    let digits = |c: char| c.is_ascii_digit() || c == '.' || c == '-';
    let shape = &text[shape..];
    // Styles hold numbers too.
    let start = ["d=\"", "cx=\""]
        .iter()
        .filter_map(|s| shape.find(&format!(" {s}")))
        .min()?;
    let mut numbers = shape[start..].split(|c| !digits(c)).filter_map(|n| n.parse().ok());
    Some([numbers.next()?, numbers.next()?])
}

/// `page` with the size of `cut`, which begins at `origin` on it.
fn cut_to(page: &[u8], cut: &[u8], [left, top]: [f64; 2]) -> Option<Vec<u8>> {
    let find = |text: &[u8], what: &[u8]| text.windows(what.len()).position(|w| w == what);
    let head = |svg: &[u8]| {
        let start = find(svg, b"<svg")?;
        let from = start + find(&svg[start..], b" width=").or_else(|| find(&svg[start..], b"\nwidth="))?;
        Some((from, start + find(&svg[start..], b">")?))
    };
    let (from, to) = head(page)?;
    let [_, _, width, height] = view_box(cut)?;
    let size = format!(" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"{left:.4} {top:.4} {width} {height}\"");
    Some([&page[..from], size.as_bytes(), &page[to..]].concat())
}

/// `mixer` for the root, `mixer-CH1-Filter` for `/CH1/Filter/`.
fn sheet_file_name(stem: &str, path: &str) -> String {
    std::iter::once(stem)
        .chain(path.split('/').filter(|p| !p.is_empty()))
        .collect::<Vec<_>>()
        .join("-")
}

/// KiCad replaces characters a file name cannot hold, so names are compared without them.
fn key(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}

/// The SVG in `dir` for each of `names`. A file that could be for two of them is given to neither.
fn matched(dir: &Path, names: Vec<String>) -> Result<Vec<Option<PathBuf>>, String> {
    let files: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .filter_map(|p| Some((key(p.file_stem()?.to_str()?), p)))
        .collect();
    let keys: Vec<String> = names.iter().map(|n| key(n)).collect();
    Ok(keys
        .iter()
        .map(|k| {
            let mut found = files.iter().filter(|(f, _)| f == k);
            match (found.next(), found.next()) {
                (Some((_, path)), None) if keys.iter().filter(|other| *other == k).count() == 1 => Some(path.clone()),
                _ => None,
            }
        })
        .collect())
}

/// The parts of a drawing that say what it shows. KiCad writes the file's name and the time into the
/// title, so two exports of the same thing are never the same file.
pub fn what_it_shows(svg: &[u8]) -> [&[u8]; 2] {
    let find = |text: &[u8], from: usize| Some(from + svg.get(from..)?.windows(text.len()).position(|w| w == text)?);
    match find(b"<title>", 0).and_then(|start| Some((start, find(b"</title>", start)?))) {
        Some((start, end)) => [&svg[..start], &svg[end..]],
        None => [svg, &[]],
    }
}

/// Runs `cli` directly, never through a shell, and returns what it said. The process is ended at the time limit, or when the
/// future is dropped.
pub(crate) async fn run(cli: &Path, args: &[OsString], limit: Duration) -> Result<String, String> {
    let output = crate::command(kicad_cli_runner::launch_path(cli))
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(limit, output)
        .await
        .map_err(|_| format!("kicad-cli did not finish within {} s", limit.as_secs()))?
        .map_err(|e| format!("could not start {}: {e}", cli.display()))?;
    if output.status.success() {
        let said = [output.stdout, output.stderr].concat();
        return Ok(String::from_utf8_lossy(&said).into_owned());
    }
    let text = if output.stderr.is_empty() {
        output.stdout
    } else {
        output.stderr
    };
    let text: String = String::from_utf8_lossy(&text).trim().chars().take(2000).collect();
    Err(format!("kicad-cli failed ({}): {text}", output.status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_sheet_path() {
        assert_eq!(sheet_file_name("mixer", "/"), "mixer");
        assert_eq!(sheet_file_name("mixer", "/CH1/Filter/"), "mixer-CH1-Filter");
    }

    #[test]
    fn a_drawing_is_the_same_whenever_it_was_made() {
        let made = |time: &str, width: &str| {
            format!("<svg width='{width}'><title>SVG Image created as a.svg date {time} </title><g/></svg>")
        };
        let (first, later) = (made("2026-12-24T01:21:29", "1"), made("2026-12-24T01:21:32", "1"));
        assert_eq!(what_it_shows(first.as_bytes()), what_it_shows(later.as_bytes()));
        let other = made("2026-12-24T01:21:29", "2");
        assert_ne!(what_it_shows(first.as_bytes()), what_it_shows(other.as_bytes()));
        for odd in ["<svg/>", "<svg><title>", ""] {
            assert_eq!(what_it_shows(odd.as_bytes()).concat(), odd.as_bytes());
        }
    }

    #[test]
    fn a_drawing_says_what_area_it_covers() {
        let svg = br#"<?xml version="1.0"?><svg xmlns="x" width="100mm" viewBox="94.5 98.7 100.9 73.7"><g/></svg>"#;
        assert_eq!(view_box(svg), Some([94.5, 98.7, 100.9, 73.7]));
        for odd in [
            "",
            "<svg>",
            "<svg viewBox=>",
            "<svg viewBox='0 0 1'>",
            "<svg viewBox='0 0 0 5'>",
        ] {
            assert_eq!(view_box(odd.as_bytes()), None, "{odd}");
        }
    }

    #[test]
    fn a_drawing_from_0_0_is_put_in_its_place_on_the_page() {
        let svg = |size: &str, shape: &str| {
            format!(
                "<?xml version=\"1.0\"?><svg\n  xmlns=\"x\"\n  {size}>\n<g style=\"fill:#000000\">{shape}</g></svg>"
            )
        };
        let whole = "width=\"297.0022mm\" height=\"210.0072mm\" viewBox=\"0.0000 0.0000 297.0022 210.0072\"";
        let board = "width=\"58.4200mm\" height=\"22.8600mm\" viewBox=\"0.0000 0.0000 58.4200 22.8600\"";
        let shape = "<path style=\"stroke-width:0.1\" d=\"M174.9800 116.4100 L1 2\" />";
        let (page, cut) = (
            svg(whole, shape),
            svg(board, "<path style=\"a\" d=\"M55.8800,22.8600 L1 2\" />"),
        );
        let ([x, y], [on_x, on_y]) = (
            first_place(cut.as_bytes()).unwrap(),
            first_place(page.as_bytes()).unwrap(),
        );
        let placed = cut_to(page.as_bytes(), cut.as_bytes(), [on_x - x, on_y - y]).unwrap();
        assert_eq!(view_box(&placed), Some([119.1, 93.55, 58.42, 22.86]));
        let text = String::from_utf8(placed).unwrap();
        assert!(text.contains(shape) && text.contains("xmlns=\"x\"") && !text.contains("297.0022"));
        assert_eq!(first_place(svg(whole, "").as_bytes()), None);
    }

    #[test]
    fn a_layer_has_the_colour_of_most_of_its_drawing() {
        let svg =
            b"<g style='fill:#000000'/><g style='fill:#C83434'/><g style='fill:#FFFFFF'/><g style='stroke:#C83434'/>";
        assert_eq!(color(svg).as_deref(), Some("#C83434"));
        let holes = b"<g style='fill:#FFFFFF'/><g style='fill:#FFFFFF'/><g style='fill:#7FC87F'/>";
        assert_eq!(color(holes).as_deref(), Some("#7FC87F"));
        for odd in ["", "<g style='fill:#000000'/>", "url(#clip)", "#C834"] {
            assert_eq!(color(odd.as_bytes()), None, "{odd}");
        }
    }

    #[test]
    fn matches_files_and_refuses_ambiguous_ones() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["mixer.svg", "mixer-I_O.svg", "mixer-A_B.svg", "notes.txt"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        let names = ["mixer", "mixer-I:O", "mixer-A B", "mixer-A_B", "mixer-Gone"];
        let found = matched(dir.path(), names.map(String::from).to_vec()).unwrap();
        assert_eq!(
            found,
            [
                Some(dir.path().join("mixer.svg")),
                Some(dir.path().join("mixer-I_O.svg")),
                None,
                None,
                None
            ]
        );
    }
}
