// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawings made by `kicad-cli`, matched to the sheets and layers they show.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kicad_cli_runner::fab::{export_plot, PlotFormat};
use kicad_cli_runner::KicadInstall;
use tamra_core::model::{LayerView, SheetView};

/// How long one export may take.
const LIMIT: Duration = Duration::from_secs(180);

/// Draws every sheet of `root` into `out`. Returns one file per sheet, in the order given; `None`
/// where KiCad wrote no file that is certainly that sheet's.
pub async fn schematic_svg(
    install: &KicadInstall,
    root: &Path,
    sheets: &[SheetView],
    out: &Path,
) -> Result<Vec<Option<PathBuf>>, String> {
    let args: Vec<OsString> = vec![
        "sch".into(),
        "export".into(),
        "svg".into(),
        "--exclude-drawing-sheet".into(),
        "--output".into(),
        out.into(),
        root.into(),
    ];
    run(&install.cli, &args).await?;
    let stem = root.file_stem().unwrap_or_default().to_string_lossy();
    let names = sheets.iter().map(|s| sheet_file_name(&stem, &s.path)).collect();
    matched(out, names)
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
    Ok(shown.into_iter().zip(fixed).map(|(a, b)| a.or(b)).collect())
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

/// Runs `cli` directly, never through a shell. The process is ended at the time limit, or when the
/// future is dropped.
async fn run(cli: &Path, args: &[OsString]) -> Result<(), String> {
    let output = tokio::process::Command::new(cli)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(LIMIT, output)
        .await
        .map_err(|_| format!("kicad-cli did not finish within {} s", LIMIT.as_secs()))?
        .map_err(|e| format!("could not start {}: {e}", cli.display()))?;
    if output.status.success() {
        return Ok(());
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
