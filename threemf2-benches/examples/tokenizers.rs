//! Spike: how fast quick-xml and xmlparser (the tokenizer under instant-xml) walk large 3MF parts,
//! before any model is built. Run with
//! `cargo run --release -p threemf2-benches --example tokenizers -- <model files...>`.

use std::time::{Duration, Instant};

use quick_xml::events::Event;
use quick_xml::{NsReader, Reader};
use threemf2::model::domain::model::Model;
use threemf2::model::domain::toolpath_layer::Layer;
use threemf2::threemf_namespaces::TOOLPATH_NS;

const RUNS: usize = 5;

/// The fastest of `RUNS` runs of `f`, and the count it returned.
fn time(f: impl Fn() -> usize) -> (Duration, usize) {
    let mut best = Duration::MAX;
    let mut count = 0;
    for _ in 0..RUNS {
        let start = Instant::now();
        count = std::hint::black_box(f());
        best = best.min(start.elapsed());
    }
    (best, count)
}

/// xmlparser: every token, attributes included.
fn xmlparser_tokens(text: &str) -> usize {
    let mut count = 0;
    for token in xmlparser::Tokenizer::from(text) {
        token.unwrap();
        count += 1;
    }
    count
}

/// quick-xml `Reader`: every event, and the attributes of each start tag (duplicates checked).
fn quick_tokens(text: &str) -> usize {
    let mut reader = Reader::from_str(text);
    let mut count = 0;
    loop {
        match reader.read_event().unwrap() {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                count += 1;
                for attr in e.attributes() {
                    attr.unwrap();
                    count += 1;
                }
            }
            _ => count += 1,
        }
    }
    count
}

/// quick-xml `NsReader`: every event with its namespace resolved, the namespace of each attribute
/// resolved, and each attribute value unescaped, which a reader has to do.
fn quick_ns_tokens(text: &str) -> usize {
    let mut reader = NsReader::from_str(text);
    let mut count = 0;
    loop {
        let (_, event) = reader.read_resolved_event().unwrap();
        match event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                count += 1;
                for attr in e.attributes() {
                    let attr = attr.unwrap();
                    let _ = std::hint::black_box(reader.resolver().resolve_attribute(attr.key));
                    let _ = std::hint::black_box(
                        attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .unwrap(),
                    );
                    count += 1;
                }
            }
            _ => count += 1,
        }
    }
    count
}

/// quick-xml `Reader` without the duplicate attribute check.
fn quick_tokens_unchecked(text: &str) -> usize {
    let mut reader = Reader::from_str(text);
    let mut count = 0;
    loop {
        match reader.read_event().unwrap() {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                count += 1;
                for attr in e.attributes().with_checks(false) {
                    attr.unwrap();
                    count += 1;
                }
            }
            _ => count += 1,
        }
    }
    count
}

/// quick-xml `NsReader`: namespaces of elements and attributes resolved, values left raw.
fn quick_ns_resolve(text: &str) -> usize {
    let mut reader = NsReader::from_str(text);
    let mut count = 0;
    loop {
        let (_, event) = reader.read_resolved_event().unwrap();
        match event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                count += 1;
                for attr in e.attributes().with_checks(false) {
                    let attr = attr.unwrap();
                    if attr.key.prefix().is_some() {
                        let _ = std::hint::black_box(reader.resolver().resolve_attribute(attr.key));
                    }
                    count += 1;
                }
            }
            _ => count += 1,
        }
    }
    count
}

fn report(name: &str, bytes: usize, (duration, count): (Duration, usize)) {
    let mb_s = bytes as f64 / duration.as_secs_f64() / 1e6;
    println!(
        "  {name:<34} {:>9.1} ms {:>8.0} MB/s {count:>11} tokens",
        duration.as_secs_f64() * 1e3,
        mb_s
    );
}

/// The synthetic layer of the toolpath_layer benchmark.
fn layer_xml(segments: usize, lines: usize) -> String {
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><layer xmlns="{TOOLPATH_NS}"><parts><part id="1" uuid="2f1d3c4b-5a6e-4d7c-8b9a-0c1d2e3f4a5b"/></parts><profiles><profile id="1" uuid="54066b90-8346-402b-8bc9-7d7cfdd54686"/></profiles><segments>"#
    );
    for s in 0..segments {
        xml.push_str(r#"<segment type="hatch" profileid="1" partid="1">"#);
        for l in 0..lines {
            let y = (s * lines + l) as i64 * 100;
            xml.push_str(&format!(
                r#"<hatch x1="-50000" y1="{y}" x2="50000" y2="{y}"/>"#
            ));
        }
        xml.push_str("</segment>");
    }
    for s in 0..segments {
        xml.push_str(r#"<segment type="loop" profileid="1" partid="1">"#);
        for l in 0..lines {
            let x = (s * 1000 + l) as i64;
            xml.push_str(&format!(r#"<point x="{x}" y="{}" e="0.5"/>"#, x * 2));
        }
        xml.push_str("</segment>");
    }
    xml.push_str("</segments></layer>");
    xml
}

/// Packs `model` as the root model part of a package, without compression.
fn package(model: &str) -> Vec<u8> {
    use std::io::Write;
    const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;
    const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    for (name, content) in [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", RELS),
        ("3D/3dmodel.model", model),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).unwrap();
        println!("{path} ({:.1} MB)", text.len() as f64 / 1e6);
        #[cfg(feature = "spike-quick-xml")]
        report(
            "quick-xml spike Model (whole read)",
            text.len(),
            time(|| {
                threemf2::model::domain::spike_quick_read_model(&text)
                    .map(|_| 1)
                    .unwrap()
            }),
        );
        #[cfg(feature = "spike-quick-xml")]
        report(
            "quick-xml spike, fast lists",
            text.len(),
            time(|| {
                threemf2::model::domain::spike_quick_read_model_fast(&text)
                    .map(|_| 1)
                    .unwrap()
            }),
        );
        let zipped = package(&text);
        report(
            "package read, stored zip",
            text.len(),
            time(|| {
                threemf2::package::ThreemfPackage::from_reader(std::io::Cursor::new(&zipped), false)
                    .map(|_| 1)
                    .unwrap()
            }),
        );
        report("xmlparser", text.len(), time(|| xmlparser_tokens(&text)));
        report("quick-xml Reader", text.len(), time(|| quick_tokens(&text)));
        report(
            "quick-xml Reader, no dup check",
            text.len(),
            time(|| quick_tokens_unchecked(&text)),
        );
        report(
            "quick-xml NsReader, resolve only",
            text.len(),
            time(|| quick_ns_resolve(&text)),
        );
        report(
            "quick-xml NsReader + unescape",
            text.len(),
            time(|| quick_ns_tokens(&text)),
        );
        report(
            "instant-xml Model (whole read)",
            text.len(),
            time(|| instant_xml::from_str::<Model>(&text).map(|_| 1).unwrap()),
        );
    }

    let text = layer_xml(500, 200);
    println!(
        "synthetic toolpath layer ({:.1} MB)",
        text.len() as f64 / 1e6
    );
    report("xmlparser", text.len(), time(|| xmlparser_tokens(&text)));
    report("quick-xml Reader", text.len(), time(|| quick_tokens(&text)));
    report(
        "quick-xml NsReader + unescape",
        text.len(),
        time(|| quick_ns_tokens(&text)),
    );
    report(
        "instant-xml Layer (whole read)",
        text.len(),
        time(|| instant_xml::from_str::<Layer>(&text).map(|_| 1).unwrap()),
    );
}
