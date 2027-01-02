// SPDX-License-Identifier: GPL-3.0-or-later
//! The datasheets of a project, for the assistant. It is a server of tools (MCP) that Tamra starts
//! itself with, in a program of its own: neither assistant can read every PDF by itself, and a file
//! that breaks the reading takes nothing else with it.

mod text;

use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent::{is_inside, At, Server};
use crate::fetch;
use text::{folded, Pdf};

pub const DATASHEETS: &str = "datasheets";
/// The tool that gets a file from the web.
pub const GET: &str = "datasheet_get";
/// Those that only read files of the project.
pub const READING: [&str; 2] = ["datasheet_list", "datasheet_read"];

const FOLDER: &str = "docs/datasheets";
const INDEX: &str = "index.md";
/// What one answer has at most, in bytes. About 6,000 tokens.
const MOST_TEXT: usize = 24_000;
const MOST_FOUND: usize = 40;
const MOST_BYTES: u64 = 60_000_000;

/// The server for an agent that works in `dir`.
pub fn server(dir: &Path) -> Option<Server> {
    let args = vec!["datasheets".to_owned(), dir.to_str()?.to_owned()];
    Some(Server {
        name: DATASHEETS,
        at: At::Program {
            path: std::env::current_exe().ok()?,
            args: args.clone(),
            reading: args,
            env: &[],
        },
    })
}

/// The PDFs that the project keeps, as paths in its folder. Links out of the project do not count.
pub fn files(dir: &Path) -> std::io::Result<Vec<String>> {
    let found = match std::fs::read_dir(dir.join(FOLDER)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        found => found?,
    };
    let mut files = vec![];
    for entry in found {
        if let Ok(name) = entry?.file_name().into_string() {
            let file = format!("{FOLDER}/{name}");
            if is_pdf(Path::new(&file)) && is_inside(dir, Path::new(&file)) {
                files.push(file);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Answers on the standard streams until they close.
pub fn serve(dir: &Path) -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let mut sheets = Sheets {
        dir: dir.to_owned(),
        open: None,
    };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(message) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        // One without an id wants no answer.
        let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
            continue;
        };
        let answer = match runtime.block_on(sheets.answer(&message)) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, text)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text } }),
        };
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    Ok(())
}

struct Sheets {
    dir: PathBuf,
    /// The one that was read last, as it is often read again.
    open: Option<Pdf>,
}

impl Sheets {
    async fn answer(&mut self, message: &Value) -> Result<Value, (i32, String)> {
        let params = &message["params"];
        match message["method"].as_str().unwrap_or_default() {
            "initialize" => Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "tamra-datasheets", "version": env!("CARGO_PKG_VERSION") },
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let input = &params["arguments"];
                let done = match params["name"].as_str().unwrap_or_default() {
                    "datasheet_list" => self.list(),
                    "datasheet_read" => self.read(input),
                    GET => self.get(input).await,
                    other => return Err((-32602, format!("There is no tool {other}."))),
                };
                let is_error = done.is_err();
                let text = done.unwrap_or_else(|why| why);
                Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
            }
            other => Err((-32601, format!("{other} is not known here."))),
        }
    }

    fn list(&self) -> Result<String, String> {
        let files = files(&self.dir).map_err(|e| format!("{FOLDER} could not be read: {e}"))?;
        if files.is_empty() {
            return Ok(format!(
                "There is no datasheet in {FOLDER} yet. Get one with {GET}, or ask the user to put the PDF there."
            ));
        }
        let lines = files.iter().map(|file| match Pdf::open(&self.dir.join(file)) {
            Ok(pdf) => format!("{file}: {} pages", pdf.pages()),
            Err(why) => format!("{file}: {why}"),
        });
        Ok(lines.collect::<Vec<_>>().join("\n"))
    }

    fn read(&mut self, input: &Value) -> Result<String, String> {
        let name = text_of(input, "file")?;
        let inside = [Path::new(FOLDER).join(name), PathBuf::from(name)];
        let file = inside.iter().find(|file| is_pdf(file) && is_inside(&self.dir, file));
        let path = self
            .dir
            .join(file.ok_or_else(|| format!("There is no PDF “{name}” in this project."))?);
        let pdf = match self.open.take() {
            Some(pdf) if pdf.is(&path) => pdf,
            _ => Pdf::open(&path)?,
        };
        let pdf = self.open.insert(pdf);
        if let Some(words) = input["find"].as_str().filter(|w| !w.trim().is_empty()) {
            return Ok(found(pdf, words));
        }
        let wanted = match input["pages"].as_str() {
            Some(pages) => numbers(pages, pdf.pages())?,
            None => BTreeSet::from([1]),
        };
        Ok(pages(pdf, &wanted))
    }

    async fn get(&mut self, input: &Value) -> Result<String, String> {
        let address = text_of(input, "url")?;
        check_address(address)?;
        let name = name_of(text_of(input, "name")?)?;
        let folder = self.dir.join(FOLDER);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        if !is_inside(&self.dir, Path::new(FOLDER)) {
            return Err(format!("{FOLDER} leads out of the project."));
        }
        let to = folder.join(&name);
        if to.exists() {
            return Err(format!(
                "{FOLDER}/{name} is there already. Read it, or choose another name."
            ));
        }
        let mut part = tempfile::Builder::new();
        part.prefix(".part-");
        // Like other files of the project, and not only for the user as temporary files are.
        #[cfg(unix)]
        part.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
        let part = part.tempfile_in(&folder).map_err(|e| e.to_string())?;
        fetch::document(address, part.path(), MOST_BYTES, check_address)
            .await
            .map_err(|why| {
                let hint = if why.contains("error: 404") {
                    "The maker has moved or removed the file. Look for its current address, or"
                } else {
                    "Some makers only answer a browser. Then"
                };
                format!("{why}\n{hint} ask the user to save the PDF as {FOLDER}/{name}.")
            })?;
        let pdf = Pdf::open(part.path()).map_err(|_| {
            format!("{address} is not a PDF that can be read, so nothing was kept. It may be a web page.")
        })?;
        let pages = pdf.pages();
        part.persist_noclobber(&to).map_err(|e| e.to_string())?;
        if let Err(e) = note(&folder, &name, address) {
            // Without its source it is not kept, and can be asked for again.
            let _ = std::fs::remove_file(&to);
            return Err(format!(
                "Nothing was kept, as {FOLDER}/{INDEX} could not be written: {e}"
            ));
        }
        Ok(format!(
            "{FOLDER}/{name} has {pages} pages. Read it with datasheet_read."
        ))
    }
}

fn text_of<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    let text = input[key].as_str().map(str::trim).filter(|t| !t.is_empty());
    text.ok_or_else(|| format!("“{key}” is missing."))
}

fn tools() -> Value {
    let file = json!({ "type": "string", "description": "Its name in docs/datasheets, or its path in the project." });
    json!([
        {
            "name": "datasheet_list",
            "description": "The datasheets (PDF) that this project keeps, with their number of pages.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "datasheet_read",
            "description": "The text of a PDF of this project. Search first with `find`, which costs little, then read the pages it names. Columns are kept, so read a value under the heading of its column (MIN, TYP, MAX). Drawings and curves are not in the text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": file,
                    "find": { "type": "string", "description": "Gives the lines that have all these words, with their page." },
                    "pages": { "type": "string", "description": "Such as \"5\" or \"5-7, 12\". Without it and without `find`, page 1." },
                },
                "required": ["file"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": GET,
            "description": "Gets the datasheet of a main part from the web and keeps it in docs/datasheets, with its address and date in index.md. The user is asked each time. Take the address from pcbparts, the symbol or the maker's page, never from memory.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "The address of the PDF itself, with https." },
                    "name": { "type": "string", "description": "The part number, such as \"TPS7A2033\"." },
                },
                "required": ["url", "name"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "openWorldHint": true },
        },
    ])
}

/// The numbers in a text such as `5-7, 12`.
fn numbers(text: &str, last: usize) -> Result<BTreeSet<usize>, String> {
    let wrong = || format!("“{text}” does not name pages from 1 to {last}. Write them as \"5-7, 12\".");
    let mut all = BTreeSet::new();
    for part in text.split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let number = |n: &str| n.trim().parse::<usize>().ok().filter(|n| (1..=last).contains(n));
        let (from, to) = (number(from).ok_or_else(wrong)?, number(to).ok_or_else(wrong)?);
        if from > to {
            return Err(wrong());
        }
        all.extend(from..=to);
    }
    Ok(all)
}

fn pages(pdf: &mut Pdf, wanted: &BTreeSet<usize>) -> String {
    let mut text = String::new();
    for &number in wanted {
        let mut page = pdf.page(number).unwrap_or_else(|why| why);
        if page.trim().is_empty() {
            page = "(no text, perhaps a picture)".to_owned();
        }
        let head = format!("--- Page {number} of {} ---\n", pdf.pages());
        let room = MOST_TEXT.saturating_sub(text.len() + head.len());
        if page.len() > room {
            if text.is_empty() {
                text = head + &page[..page.floor_char_boundary(room)];
                text.push_str(&format!("\n(page {number} is longer and was cut here)"));
            } else {
                text.push_str(&format!(
                    "(no room for page {number} and later ones, ask for them separately)"
                ));
            }
            break;
        }
        text.push_str(&head);
        text.push_str(&page);
        text.push('\n');
    }
    text
}

fn found(pdf: &mut Pdf, words: &str) -> String {
    let wanted = folded(words);
    let wanted: Vec<&str> = wanted.split_whitespace().collect();
    let (mut lines, mut count, mut lost) = (vec![], 0, vec![]);
    for number in 1..=pdf.pages() {
        let Ok(page) = pdf.page(number) else {
            lost.push(number.to_string());
            continue;
        };
        for line in page.lines() {
            let lower = folded(line);
            if wanted.iter().all(|word| lower.contains(word)) {
                count += 1;
                if lines.len() < MOST_FOUND {
                    let short: Vec<&str> = line.split_whitespace().collect();
                    let short: String = short.join(" ").chars().take(240).collect();
                    lines.push(format!("page {number}: {short}"));
                }
            }
        }
    }
    let mut text = match count {
        0 => format!(
            "No line of its {} pages has all of these words. Try fewer, or another word for it.",
            pdf.pages()
        ),
        _ => format!(
            "{}\nRead the page before you use a value: the columns are not kept here.",
            lines.join("\n")
        ),
    };
    if count > lines.len() {
        text.push_str(&format!("\n{} more lines have them.", count - lines.len()));
    }
    if !lost.is_empty() {
        text.push_str(&format!("\nThese pages could not be read: {}.", lost.join(", ")));
    }
    text
}

/// Only what a browser would also get from the open web. The user sees the address before.
fn check_address(address: &str) -> Result<(), String> {
    let wrong = |why: &str| Err(format!("{address} cannot be used: {why}."));
    let Some(rest) = address.strip_prefix("https://") else {
        return wrong("it has to begin with https://");
    };
    if address
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return wrong("it has characters that do not belong in an address");
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.contains('@') {
        return wrong("it has a user name");
    }
    // A name on the web has a last part that is no number, unlike the address of a machine.
    let name = host.split(':').next().unwrap_or_default().trim_end_matches('.');
    let last = name.rsplit_once('.').map(|(_, last)| last.to_ascii_lowercase());
    let is_open = last.is_some_and(|l| {
        l.starts_with(|c: char| c.is_ascii_alphabetic()) && !["local", "localhost", "internal"].contains(&l.as_str())
    });
    if !is_open {
        return wrong("it is not on the open web");
    }
    Ok(())
}

fn name_of(part: &str) -> Result<String, String> {
    let part = part.strip_suffix(".pdf").unwrap_or(part);
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_+.".contains(c);
    let name: String = part.chars().map(|c| if fits(c) { c } else { '-' }).collect();
    if name.len() > 80 || !name.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return Err(format!("“{part}” is no name for a file. Use the part number."));
    }
    // The ending also keeps it apart from the names that Windows uses for devices.
    Ok(format!("{}.pdf", name.trim_end_matches('.')))
}

fn note(folder: &Path, name: &str, address: &str) -> std::io::Result<()> {
    let path = folder.join(INDEX);
    if path.is_symlink() {
        return Err(std::io::Error::other("it is a link"));
    }
    let mut index = std::fs::File::options()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    // A review may get one at the same time as the chat.
    index.lock()?;
    if index.metadata()?.len() == 0 {
        index.write_all(b"# Datasheets\n\n| File | Source | Fetched |\n| --- | --- | --- |\n")?;
    }
    writeln!(index, "| {name} | <{}> | {} |", address.replace('|', "%7C"), today())
}

/// Such as `2027-01-02`, in UTC.
fn today() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    date(now.map_or(0, |d| d.as_secs() / 86_400) as i64)
}

/// The date so many days after the first of January 1970.
fn date(days: i64) -> String {
    // Years that begin in March have their odd day at the end.
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, later) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    format!("{:04}-{month:02}-{day:02}", year + era * 400 + later)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheets(dir: &Path) -> Sheets {
        std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
        let pin: &[_] = &[(50.0, 700.0, 10.0, "3  EN  Enable input, active high")];
        let first: &[_] = &[(50.0, 700.0, 20.0, "XR33 regulator")];
        text::tests::write(&dir.join(FOLDER).join("XR33.pdf"), &[first, pin]);
        Sheets {
            dir: dir.to_owned(),
            open: None,
        }
    }

    #[test]
    fn reads_by_page_and_by_words() {
        let dir = tempfile::tempdir().unwrap();
        let mut sheets = sheets(dir.path());
        assert_eq!(sheets.list().unwrap(), "docs/datasheets/XR33.pdf: 2 pages");
        let mut read = |input: Value| sheets.read(&input);
        let first = read(json!({ "file": "XR33.pdf" })).unwrap();
        assert_eq!(first, "--- Page 1 of 2 ---\nXR33 regulator\n");
        let second = read(json!({ "file": "docs/datasheets/XR33.pdf", "pages": "2" })).unwrap();
        assert!(second.contains("EN") && !second.contains("regulator"), "{second}");
        let found = read(json!({ "file": "XR33.pdf", "find": "enable HIGH" })).unwrap();
        assert!(found.starts_with("page 2: 3 EN Enable input, active high\n"), "{found}");
        assert!(read(json!({ "file": "XR33.pdf", "find": "boost" }))
            .unwrap()
            .starts_with("No line"));
        assert!(read(json!({ "file": "XR33.pdf", "pages": "3" })).is_err());
    }

    #[test]
    fn reads_only_pdfs_of_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let outside = other.path().join("a.pdf");
        text::tests::write(&outside, &[&[(50.0, 700.0, 10.0, "secret")]]);
        std::fs::write(dir.path().join("a.txt"), "x").unwrap();
        let mut sheets = sheets(dir.path());
        for file in [outside.to_str().unwrap(), "../a.pdf", "a.txt", "none.pdf"] {
            assert!(sheets.read(&json!({ "file": file })).is_err(), "{file}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn follows_no_link_out_of_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let sheets = sheets(dir.path());
        let folder = dir.path().join(FOLDER);
        let outside = other.path().join("a.pdf");
        text::tests::write(&outside, &[&[(50.0, 700.0, 10.0, "secret")]]);
        std::os::unix::fs::symlink(&outside, folder.join("a.pdf")).unwrap();
        assert_eq!(sheets.list().unwrap(), "docs/datasheets/XR33.pdf: 2 pages");
        let index = other.path().join("index.md");
        std::os::unix::fs::symlink(&index, folder.join(INDEX)).unwrap();
        assert!(note(&folder, "a.pdf", "https://a.com/a.pdf").is_err() && !index.exists());
    }

    #[test]
    fn writes_the_head_of_the_index_once() {
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|all| {
            for n in 0..8 {
                let dir = dir.path();
                all.spawn(move || note(dir, &format!("{n}.pdf"), "https://a.com/a|b.pdf").unwrap());
            }
        });
        let index = std::fs::read_to_string(dir.path().join(INDEX)).unwrap();
        assert!(index.starts_with("# Datasheets\n"), "{index}");
        assert_eq!((index.matches("# Data").count(), index.lines().count()), (1, 12));
    }

    #[test]
    fn knows_an_address_on_the_open_web() {
        for good in ["https://www.ti.com/lit/gpn/TPS7A20", "https://a.b.com:8443/x.pdf?y=[1]"] {
            assert_eq!(check_address(good), Ok(()), "{good}");
        }
        let bad = [
            "http://a.com/x.pdf",
            "file:///etc/passwd",
            "https://localhost/x.pdf",
            "https://127.0.0.1/x.pdf",
            "https://[::1]/x.pdf",
            "https://printer.local/x.pdf",
            "https://good.com@evil.com/x.pdf",
            "https://a.com/x y.pdf",
        ];
        for bad in bad {
            assert!(check_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names_a_file_by_its_part() {
        assert_eq!(name_of("TPS7A2033PDBVR").unwrap(), "TPS7A2033PDBVR.pdf");
        assert_eq!(name_of("a/b c.pdf").unwrap(), "a-b-c.pdf");
        assert!(name_of("../x").is_err() && name_of(".x").is_err());
        assert_eq!(numbers("5-7, 12", 20).unwrap(), BTreeSet::from([5, 6, 7, 12]));
        assert!(numbers("0", 20).is_err() && numbers("7-5", 20).is_err() && numbers("21", 20).is_err());
        assert_eq!(
            [0, 19_782, 20_820].map(date),
            ["1970-01-01", "2024-02-29", "2027-01-02"]
        );
    }

    #[tokio::test]
    async fn speaks_the_protocol() {
        let dir = tempfile::tempdir().unwrap();
        let mut sheets = sheets(dir.path());
        let hello = json!({ "method": "initialize", "params": { "protocolVersion": "2025-11-25" } });
        assert_eq!(sheets.answer(&hello).await.unwrap()["protocolVersion"], "2025-11-25");
        let tools = sheets.answer(&json!({ "method": "tools/list" })).await.unwrap();
        let names: Vec<_> = tools["tools"].as_array().unwrap().iter().map(|t| &t["name"]).collect();
        assert_eq!(names, [READING[0], READING[1], GET]);
        let call = json!({ "method": "tools/call", "params": { "name": GET, "arguments": { "url": "http://a.com", "name": "a" } } });
        assert_eq!(sheets.answer(&call).await.unwrap()["isError"], true);
        assert!(sheets.answer(&json!({ "method": "other" })).await.is_err());
    }
}
