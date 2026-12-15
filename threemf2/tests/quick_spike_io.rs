//! Spike: the quick-xml core reader against instant-xml on every model part of the test files.
#![cfg(all(feature = "spike-quick-xml", feature = "package-read"))]

use std::io::Read;
use std::path::{Path, PathBuf};

use threemf2::model::domain::model::Model;
use threemf2::model::domain::{
    SpikeQuickError, spike_quick_read_model, spike_quick_read_model_fast,
};

fn packages(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            packages(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "3mf") {
            found.push(path);
        }
    }
}

#[test]
fn quick_reader_matches_instant_xml() {
    let mut files = Vec::new();
    packages(Path::new("tests/data"), &mut files);
    packages(Path::new("../threemf2-tests/tests/data"), &mut files);

    let (mut same, mut unsupported, mut mismatches) = (0, Vec::new(), Vec::new());
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
            continue; // a Git LFS pointer
        };
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let Ok(part) = entry.name().map(|name| name.to_string()) else {
                continue;
            };
            if !part.ends_with(".model") {
                continue;
            }
            let name = format!("{}:{part}", file.display());
            let mut text = String::new();
            if entry.read_to_string(&mut text).is_err() {
                continue;
            }
            for (mode, read) in [
                ("plain", spike_quick_read_model(&text)),
                ("fast", spike_quick_read_model_fast(&text)),
            ] {
                let name = format!("{name} [{mode}]");
                let expected = instant_xml::from_str::<Model>(&text);
                match (read, expected) {
                    (Err(SpikeQuickError::Unsupported(what)), _) => {
                        unsupported.push(format!("{name}: {what}"))
                    }
                    (Ok(read), Ok(expected)) if read == expected => same += 1,
                    (Err(_), Err(_)) => same += 1,
                    (read, expected) => mismatches.push(format!(
                        "{name}: quick {:?} / instant-xml {:?}",
                        read.as_ref().map(|_| "ok").map_err(|e| e.to_string()),
                        expected.as_ref().map(|_| "ok").map_err(|e| e.to_string()),
                    )),
                }
            }
        }
    }

    println!("same: {same}, unsupported: {}", unsupported.len());
    for line in &unsupported {
        println!("  unsupported {line}");
    }
    for line in &mismatches {
        println!("  MISMATCH {line}");
    }
    assert!(mismatches.is_empty(), "{} mismatches", mismatches.len());
}

/// How each reader treats malformed XML: prints which accept it.
#[test]
fn malformed_xml() {
    const HEAD: &str =
        r#"<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02""#;
    let mesh = |vertex: &str| {
        format!(
            r#"{HEAD}><resources><object id="1"><mesh><vertices>{vertex}</vertices><triangles/></mesh></object></resources><build/></model>"#
        )
    };
    let cases = [
        ("well-formed", mesh(r#"<vertex x="1" y="2" z="3"/>"#)),
        (
            "duplicate attribute",
            mesh(r#"<vertex x="1" x="5" y="2" z="3"/>"#),
        ),
        (
            "mismatched end tag",
            mesh(r#"<vertex x="1" y="2" z="3"></vertexx>"#),
        ),
        (
            "undeclared prefix",
            mesh(r#"<vertex x="1" y="2" z="3" q:a="1"/>"#),
        ),
        (
            "bare & in value",
            mesh(r#"<vertex x="1" y="2" z="3" n="a&b"/>"#),
        ),
        ("< in value", mesh(r#"<vertex x="1" y="2" z="3" n="a<b"/>"#)),
        (
            "unknown entity",
            mesh(r#"<vertex x="1" y="2" z="3" n="&foo;"/>"#),
        ),
        (
            "char ref in number",
            mesh(r#"<vertex x="&#49;" y="2" z="3"/>"#),
        ),
        (
            "control char",
            mesh("<vertex x=\"1\" y=\"2\" z=\"3\" n=\"\u{1}\"/>"),
        ),
        ("unquoted value", mesh(r#"<vertex x=1 y="2" z="3"/>"#)),
        (
            "missing root end",
            mesh(r#"<vertex x="1" y="2" z="3"/>"#).replace("</model>", ""),
        ),
        (
            "text after root",
            format!("{}junk", mesh(r#"<vertex x="1" y="2" z="3"/>"#)),
        ),
        (
            "two roots",
            format!("{0}{0}", mesh(r#"<vertex x="1" y="2" z="3"/>"#)),
        ),
        (
            "DOCTYPE",
            format!("<!DOCTYPE model>{}", mesh(r#"<vertex x="1" y="2" z="3"/>"#)),
        ),
    ];
    for (name, xml) in cases {
        let instant = instant_xml::from_str::<Model>(&xml).is_ok();
        let quick = spike_quick_read_model(&xml).map_err(|e| e.to_string());
        let fast = spike_quick_read_model_fast(&xml).is_ok();
        println!(
            "{name:<22} instant-xml: {:<6} quick: {:<6} quick fast: {:<6} {}",
            if instant { "ok" } else { "error" },
            if quick.is_ok() { "ok" } else { "error" },
            if fast { "ok" } else { "error" },
            quick.err().unwrap_or_default()
        );
    }
}
