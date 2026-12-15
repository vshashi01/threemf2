use criterion::{Criterion, criterion_group, criterion_main};

use threemf2::model::domain::model::Model;
use threemf2::threemf_namespaces::{BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_NS, CORE_NS};

/// A synthetic model with one object: a mesh of `vertices` vertices and no triangles, and a beam
/// lattice with `beams` beams (with radii, and a cap on every other one) and `balls` balls.
fn lattice_xml(vertices: usize, beams: usize, balls: usize) -> String {
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter" xmlns="{CORE_NS}" xmlns:b="{BEAM_LATTICE_NS}" xmlns:b2="{BEAM_LATTICE_BALLS_NS}" requiredextensions="b"><resources><object id="1" type="model"><mesh><vertices>"#
    );
    for v in 0..vertices {
        xml.push_str(&format!(
            r#"<vertex x="{}" y="{}" z="{}"/>"#,
            v % 100,
            (v / 100) % 100,
            v / 10_000
        ));
    }
    xml.push_str(r#"</vertices><triangles/><b:beamlattice minlength="0.0001" radius="0.5" b2:ballradius="0.6"><b:beams>"#);
    for b in 0..beams {
        let (v1, v2) = (b % vertices, (b + 1) % vertices);
        match b % 2 {
            0 => xml.push_str(&format!(
                r#"<b:beam v1="{v1}" v2="{v2}" r1="0.25" r2="0.75"/>"#
            )),
            _ => xml.push_str(&format!(
                r#"<b:beam v1="{v1}" v2="{v2}" r1="1.5" cap1="hemisphere" cap2="butt"/>"#
            )),
        }
    }
    xml.push_str("</b:beams><b2:balls>");
    for b in 0..balls {
        xml.push_str(&format!(r#"<b2:ball vindex="{}" r="0.8"/>"#, b % vertices));
    }
    xml.push_str("</b2:balls></b:beamlattice></mesh></object></resources><build><item objectid=\"1\"/></build></model>");
    xml
}

pub fn read_beam_lattice(c: &mut Criterion) {
    let xml = lattice_xml(10_000, 100_000, 100_000);
    let model = instant_xml::from_str::<Model>(&xml).unwrap();
    assert!(model.resources.object.len() == 1);

    let mut c = c.benchmark_group("beam_lattice");
    c.sample_size(20);
    c.bench_function("read lattice (100k beams, 100k balls)", |b| {
        b.iter(|| instant_xml::from_str::<Model>(&xml).unwrap())
    });
}

criterion_group!(benches, read_beam_lattice);
criterion_main!(benches);
