use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::PathBuf,
};

use scraper::{ElementRef, Html, Selector};
use serde::Serialize;

#[derive(Serialize)]
struct QtComponentDocs {
    description: String,
    members: BTreeMap<String, String>,
}

fn find_doc_paths() -> Vec<PathBuf> {
    let paths: HashSet<PathBuf> = ["qtpaths6", "qtpaths", "qmake6", "qmake"]
        .into_iter()
        .filter_map(|tool| {
            let flag = if tool.starts_with("qmake") {
                "-query"
            } else {
                "--query"
            };
            std::process::Command::new(tool)
                .args([flag, "QT_INSTALL_DOCS"])
                .output()
                .ok()
        })
        .filter(|output| output.status.success())
        .filter_map(|output| String::from_utf8(output.stdout).ok())
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| p.exists())
        .collect();

    paths.into_iter().collect()
}

fn collect_qml_doc_files(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut dirs_to_visit = roots;
    let mut html_files = Vec::new();

    while let Some(dir) = dirs_to_visit.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs_to_visit.push(path);
                continue;
            }

            let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };

            if filename.starts_with("qml-")
                && filename.ends_with(".html")
                && !filename.ends_with("-members.html")
            {
                html_files.push(path);
            }
        }
    }

    html_files.sort();
    html_files.dedup();
    html_files
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let html_file_paths = collect_qml_doc_files(find_doc_paths());
    if html_file_paths.is_empty() {
        eprintln!("Documentation dir not found. Make sure qt-doc and/or qt6-doc are installed.");
        return Ok(());
    }

    let mut docs: BTreeMap<String, QtComponentDocs> = BTreeMap::new();
    let title_selector = Selector::parse("h1.title").unwrap();
    let descr_selector = Selector::parse("h1.title ~ p").unwrap();
    let member_header_selector = Selector::parse(
        "h3.qml-property, h3.qml-attached-property, h3.qml-method, h3.qml-attached-method",
    )
    .unwrap();
    let member_name_selector = Selector::parse("span.name").unwrap();

    for path in html_file_paths {
        let Ok(html) = fs::read_to_string(&path) else {
            continue;
        };

        let document = Html::parse_document(&html);

        let Some(name) = document
            .select(&title_selector)
            .next()
            .and_then(|h1| {
                let raw = h1.text().collect::<String>();
                let trimmed = raw.trim();
                if !trimmed.contains(" QML ") {
                    return None;
                }
                trimmed.split_whitespace().next().map(str::to_string)
            })
            .filter(|name| !name.is_empty())
        else {
            continue;
        };

        let Some(description) = document
            .select(&descr_selector)
            .next()
            .map(|p| {
                p.text()
                    .collect::<String>()
                    .replace("More...", "")
                    .trim()
                    .to_string()
            })
            .filter(|desc| !desc.is_empty())
        else {
            continue;
        };

        let members: BTreeMap<String, String> = document
            .select(&member_header_selector)
            .filter_map(|header| {
                let member_name = header
                    .select(&member_name_selector)
                    .next()?
                    .text()
                    .collect::<String>()
                    .trim()
                    .to_string();

                let member_desc =
                    std::iter::successors(header.next_sibling(), |node| node.next_sibling())
                        .find_map(|node| {
                            ElementRef::wrap(node).filter(|e| e.value().name() == "p")
                        })?
                        .text()
                        .collect::<String>()
                        .trim()
                        .to_string();

                Some((member_name, member_desc)).filter(|(n, d)| !n.is_empty() && !d.is_empty())
            })
            .collect();

        docs.insert(
            name,
            QtComponentDocs {
                description,
                members,
            },
        );
    }

    fs::create_dir_all("data")?;
    let json = serde_json::to_string_pretty(&docs)?;
    fs::write("data/qt_docs.json", json)?;

    Ok(())
}
