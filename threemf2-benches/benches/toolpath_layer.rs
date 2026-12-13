use criterion::{Criterion, criterion_group, criterion_main};

use threemf2::model::domain::toolpath_layer::Layer;
use threemf2::threemf_namespaces::TOOLPATH_NS;

/// A synthetic layer part: `segments` hatch segments of `lines` hatches each, followed by as many
/// loop segments of `lines` points each.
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

pub fn read_toolpath_layer(c: &mut Criterion) {
    let xml = layer_xml(500, 200);
    let mut c = c.benchmark_group("toolpath_layer");
    c.sample_size(20);
    c.bench_function("read layer (100k hatches, 100k points)", |b| {
        b.iter(|| Layer::from_xml(&xml).unwrap())
    });
    let (layer, _) = Layer::from_xml(&xml).unwrap();
    c.bench_function("write layer (100k hatches, 100k points)", |b| {
        b.iter(|| layer.to_xml().unwrap())
    });
}

criterion_group!(benches, read_toolpath_layer);
criterion_main!(benches);
