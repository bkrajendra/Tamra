// SPDX-License-Identifier: GPL-3.0-or-later
//! The board in three dimensions, as KiCad exports it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kicad_cli_runner::KicadInstall;

use crate::export::run;
use crate::project::for_kicad;

/// Boards with many detailed models take minutes.
const LIMIT: Duration = Duration::from_secs(900);

/// What to show, where the installed KiCad has the option.
const OPTIONS: [&str; 7] = [
    "--subst-models",
    "--include-tracks",
    "--include-pads",
    "--include-zones",
    "--include-inner-copper",
    "--include-silkscreen",
    "--include-soldermask",
];

pub struct Scene {
    /// A GLB file.
    pub file: PathBuf,
    /// The files of the 3D models that KiCad did not find.
    pub missing_models: Vec<String>,
}

/// Exports the copy `board` of a board of the project in `project`. `out` is a folder to work in.
pub async fn glb(install: &KicadInstall, board: &Path, project: &Path, out: &Path) -> Result<Scene, String> {
    let ask = ["pcb", "export", "glb", "--help"].map(OsString::from);
    let help = run(&install.cli, &ask, Duration::from_secs(60))
        .await
        .unwrap_or_default();
    if !help.contains(OPTIONS[0]) {
        return Err(format!(
            "KiCad {} cannot export this 3D view. A newer version is needed.",
            install.version.full
        ));
    }

    let text = tokio::fs::read_to_string(board).await.map_err(|e| e.to_string())?;
    let copy = out.join(board.file_name().unwrap_or_default());
    tokio::fs::write(&copy, with_models_of(project, &text))
        .await
        .map_err(|e| e.to_string())?;
    let settings = board.with_extension("kicad_pro");
    if settings.exists() {
        tokio::fs::copy(&settings, copy.with_extension("kicad_pro"))
            .await
            .map_err(|e| e.to_string())?;
    }

    let file = out.join("board.glb");
    let mut args = ["pcb", "export", "glb", "--force", "--output"]
        .map(OsString::from)
        .to_vec();
    args.push(file.clone().into());
    args.extend(OPTIONS.iter().filter(|o| help.contains(*o)).map(OsString::from));
    args.push(copy.into());
    let said = run(&install.cli, &args, LIMIT).await?;
    check(&file).await?;
    Ok(Scene {
        file,
        missing_models: missing(&said),
    })
}

/// The board with the places of its 3D models as they are seen from its own folder, not the copy's.
fn with_models_of(project: &Path, board: &str) -> String {
    let dir = for_kicad(project);
    let board = board.replace("${KIPRJMOD}", &dir).replace("$(KIPRJMOD)", &dir);
    let mut parts = board.split("(model \"");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str("(model \"");
        let name = part.split('"').next().unwrap_or_default();
        // One without a folder of its own is looked for in the project's.
        if Path::new(name).is_relative() && project.join(name).is_file() {
            out.push_str(&dir);
            out.push('/');
        }
        out.push_str(part);
    }
    out
}

/// The names after KiCad's words for a model it did not find. In other languages than English
/// there are none.
fn missing(said: &str) -> Vec<String> {
    let mut names: Vec<String> = said
        .lines()
        .filter_map(|line| Some(line.split_once("File not found: ")?.1.trim().to_owned()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Whether this is a whole GLB file: it starts with `glTF`, a version, and its length.
async fn check(file: &Path) -> Result<(), String> {
    use tokio::io::AsyncReadExt;
    let mut head = [0; 12];
    let whole = async {
        let mut open = tokio::fs::File::open(file).await?;
        open.read_exact(&mut head).await?;
        Ok::<_, std::io::Error>(open.metadata().await?.len())
    }
    .await
    .map_err(|e| format!("KiCad made no 3D file: {e}"))?;
    let length = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    if head.starts_with(b"glTF") && u64::from(length) == whole {
        Ok(())
    } else {
        Err("the 3D file that KiCad made is damaged".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_looked_for_in_the_projects_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("own.step"), "").unwrap();
        let own = for_kicad(dir.path());
        let board = r#"(a (model "${KIPRJMOD}/x.step" (hide no)) (model "own.step") (model "${KICAD9_3DMODEL_DIR}/r.step") (model "gone.step"))"#;
        assert_eq!(
            with_models_of(dir.path(), board),
            format!(
                r#"(a (model "{own}/x.step" (hide no)) (model "{own}/own.step") (model "${{KICAD9_3DMODEL_DIR}}/r.step") (model "gone.step"))"#
            )
        );
    }

    #[test]
    fn names_each_missing_model_once() {
        let said = "Could not add 3D model for R1.\nFile not found: /a b/r.step\n\
                    Could not add 3D model for R2.\nFile not found: /a b/r.step\nDone\n";
        assert_eq!(missing(said), ["/a b/r.step"]);
    }

    #[tokio::test]
    async fn half_a_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("board.glb");
        assert!(check(&file).await.is_err());
        let mut content = b"glTF\x02\0\0\0\x10\0\0\0".to_vec();
        std::fs::write(&file, &content).unwrap();
        assert!(check(&file).await.is_err());
        content.extend([0; 4]);
        std::fs::write(&file, &content).unwrap();
        assert!(check(&file).await.is_ok());
    }
}
