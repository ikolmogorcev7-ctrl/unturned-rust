//! Optional capture-independent checks against the local catalogue and
//! measured TMP quad corners. No catalogue strings or image data in Git.
use super::*;
use native_engine::life::WaterKind;
use serde_json::Value;
use std::path::PathBuf;

fn load(variable: &str) -> Value {
    let path = PathBuf::from(std::env::var_os(variable).expect(variable));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn visible(packets: &[[u32; 32]]) -> impl Iterator<Item = &[u32; 32]> {
    packets.iter().filter(|p| p[7] == 1f32.to_bits())
}

fn check_marks(canvas: &Canvas<'_>, row: &Value, key: &str) -> usize {
    let Some(marks) = row["marks"].as_array() else {
        return 0;
    };
    for mark in marks {
        let v = &mark[1];
        let c = char::from_u32(v["cp"].as_u64().unwrap() as u32).unwrap();
        let uv = sprite(canvas.size, [0.; 4], canvas.font.get(c).region, WHITE, 0.);
        let expected: [f32; 4] = serde_json::from_value(v["quad"].clone()).unwrap();
        let found = visible(canvas.list)
            .filter(|p| p[12..16] == uv[12..16])
            .any(|p| {
                let [x, y, w, h] = std::array::from_fn(|i| f32::from_bits(p[i]));
                let dx = f32::from_bits(p[17]);
                let actual = [x, y, x + w + dx, y + h];
                v["italic"].as_bool().unwrap() == (dx != 0.)
                    && actual
                        .into_iter()
                        .zip(expected)
                        .all(|(a, b)| (a - b).abs() < 0.001)
            });
        assert!(found, "{key}: {c:?}, expected {expected:?}");
    }
    marks.len()
}

fn instance(mut item: Item, kind: DefinitionId, variant: &str) -> Item {
    item.kind = kind;
    item.quality = variant.parse().unwrap_or(100);
    item.water = match variant {
        "CLEAN" => WaterKind::Clean,
        "DIRTY" => WaterKind::Dirty,
        "SALTY" => WaterKind::Salty,
        _ => WaterKind::Empty,
    };
    item
}

fn plain(lines: &Value) -> String {
    let mut tag = false;
    lines
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|line| line.as_str().unwrap().chars())
        .filter(|&ch| match ch {
            '<' => {
                tag = true;
                false
            }
            '>' => {
                tag = false;
                false
            }
            _ => !tag && ch != ' ',
        })
        .collect()
}

#[test]
#[ignore = "local card profile, reference catalogue and font samples"]
fn local_card_typography() {
    let path = PathBuf::from(std::env::var_os("NATIVE_CARD_ROOT").unwrap());
    let (d, _, menu) = crate::dashboard::tests::local::load_with_menu(
        path.join("inventory/inventory.json").to_str().unwrap(),
        42,
    );
    let (panel, font) = d.active.as_deref().unwrap();
    let mut list = Vec::new();
    let mut canvas = Canvas {
        list: &mut list,
        art: None,
        theme: menu.theme().unwrap(),
        font,
        size: [1440., 810.],
        s: 1.,
    };
    let mut lookup = std::collections::BTreeMap::new();
    for c in ('!'..='~').chain(['è']) {
        let packet = sprite(canvas.size, [0.; 4], font.get(c).region, WHITE, 0.);
        lookup.insert(packet[12..16].to_vec(), c);
    }
    let references = load("NATIVE_CARD_SOURCE");
    let mut mismatches = Vec::new();
    let mut counts = [0usize; 2];
    let mut scrolled = 0;
    for (id, card) in references["by_id"].as_object().unwrap() {
        let kind = id.parse().unwrap();
        let entry = &panel.catalog[&kind];
        counts[0] += 1;
        for (variant, fields) in card["variants"].as_object().unwrap() {
            counts[1] += 1;
            let item = instance(panel.state.items()[0], kind, variant);
            canvas.list.clear();
            let height = canvas.description(rect(0., 0., 250., 150.), entry, item);
            if height > 150. {
                scrolled += 1;
                canvas.list.clear();
                canvas.description(rect(0., 0., 220., 150.), entry, item);
            }
            let actual: String = visible(canvas.list).map(|p| lookup[&p[12..16]]).collect();
            let expected = plain(&fields["lines"]);
            if actual != expected {
                let at = actual
                    .chars()
                    .zip(expected.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                mismatches.push((kind, variant, at));
            }
        }
    }
    eprintln!(
        "{} definitions, {} states, {scrolled} scrolling, {} differences",
        counts[0],
        counts[1],
        mismatches.len()
    );
    assert_eq!(counts, [171, 678]);
    assert!(
        mismatches.is_empty(),
        "{:?}",
        &mismatches[..mismatches.len().min(20)]
    );
    assert_eq!(scrolled, 134);
    let mut marks = 0;
    let samples = load("NATIVE_CARD_SAMPLES");
    for (key, sample) in samples.as_object().unwrap() {
        let kind = sample["id"].as_u64().unwrap() as DefinitionId;
        let item = instance(
            panel.state.items()[0],
            kind,
            sample["key"].as_str().unwrap(),
        );
        let entry = &panel.catalog[&kind];
        let s = sample["scale"].as_f64().unwrap() as f32;
        canvas.s = s;
        canvas.list.clear();
        let [w, h] = entry.definition.size;
        let preview = if w > h {
            rect(10. * s, 10. * s, 510. * s, 210. * s)
        } else {
            rect(10. * s, 10. * s, 210. * s, 310. * s)
        };
        canvas.heading(preview, entry, Some("[3-9]"));
        for row in sample["title"].as_array().unwrap() {
            marks += check_marks(&canvas, row, key);
        }
        marks += check_marks(&canvas, &sample["hint"], key);
        let [x, y, w, h]: [f32; 4] = serde_json::from_value(sample["mask"].clone()).unwrap();
        for (scroll, rows) in sample["description"].as_object().unwrap() {
            canvas.list.clear();
            canvas.description(rect(x, y, w, h), entry, item);
            crate::gesture_menu::paint::translate_y(
                canvas.list,
                -scroll.parse::<f32>().unwrap() * s,
            );
            for row in rows.as_array().unwrap() {
                marks += check_marks(&canvas, row, key);
            }
        }
    }
    assert_eq!(samples.as_object().unwrap().len(), 16);
    eprintln!("Checked {marks} packed glyph quads");
    assert!(marks > 200);
}
