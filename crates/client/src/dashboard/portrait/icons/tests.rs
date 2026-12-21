use super::*;
use crate::dashboard::Profile;

fn db() -> Catalog {
    let entry = serde_json::from_str(r#"{"definition":{"id":4222,"size":[2,1]},"name":"New fruit","icon":"fruit","rarity":"rare"}"#).unwrap();
    BTreeMap::from([(4222, entry)])
}

fn make() -> Manifest {
    Manifest {
        schema: 1,
        sha256: "af".repeat(32),
        pages: 1,
        count: 1575,
        blocks: 257,
        entries: vec![Entry {
            kind: 4222,
            name: "New fruit".into(),
            grid: [411, 1, 100, 50],
            hud: [1, 486, 50, 25],
            first: 0,
        }],
    }
}

#[test]
fn rejects_partial_or_misdirected_cards() {
    let cat = db();
    let ok = Sheet::validate(make(), &cat).unwrap();
    assert_eq!(ok.items[&4222].grid, [923, 1, 100, 50]);
    assert_eq!(ok.items[&4222].card.address, [0, 512, 519]);
    assert_eq!(ok.items[&4222].card.size, [500, 200]);
    let changes: [fn(&mut Manifest); 14] = [
        |m| m.schema = 2,
        |m| m.count -= 1,
        |m| m.sha256 = "".into(),
        |m| m.pages = 0,
        |m| m.pages = u32::MAX,
        |m| m.blocks = 65537,
        |m| m.entries[0].first = u32::MAX,
        |m| m.entries[0].grid[0] = 412,
        |m| m.entries[0].grid[0] = u32::MAX,
        |m| m.entries[0].hud[1] = 487,
        |m| m.entries[0].hud[2] = 25,
        |m| m.entries[0].name.push('x'),
        |m| m.entries[0].kind = 1,
        |m| m.entries.clear(),
    ];
    for change in changes {
        let mut bad = make();
        change(&mut bad);
        assert!(Sheet::validate(bad, &cat).is_err());
    }
}

#[test]
fn validates_each_address_before_modifying_the_existing_sheet() {
    let sheet = Sheet::validate(make(), &db()).unwrap();
    let mut right = vec![0; sheet.rows as usize * ROW];
    let last = sheet.directory as usize * ROW + 8 * sheet.count as usize;
    right[last - 1] = 1;
    right[last - 5] = 1;
    let mut left = vec![43; 550 * ROW];
    let old = left.clone();
    assert!(sheet.join(&mut left, &right).is_err());
    right[last - 5] = 0;
    assert!(sheet.join(&mut left, &right[..right.len() - 1]).is_err());
    assert_eq!(left, old);
    sheet.join(&mut left, &right).unwrap();
    assert_eq!(left.len(), 2 * ROW * 559);
    for (i, pair) in left.as_chunks::<{ 2 * ROW }>().0.iter().enumerate() {
        assert!(
            pair[..ROW]
                .iter()
                .all(|&b| b == if i < 550 { 43 } else { 0 })
        );
        assert_eq!(&pair[ROW..], &right[i * ROW..(i + 1) * ROW]);
    }
}

/// Check the local pack against the independent hashes of all original crops,
/// including partial tiles and repeated images with distinct catalog entries.
#[test]
#[ignore = "requires local NATIVE_ICON_PACK, NATIVE_ICON_SOURCE and NATIVE_INTERACTION_PROFILE"]
fn local_icon_bank() {
    use native_assets::source::sha256;
    use std::{fs, path::PathBuf};
    let dir = |name| PathBuf::from(std::env::var_os(name).unwrap());
    let path = dir("NATIVE_ICON_PACK").join("icons.json");
    let source = fs::read(dir("NATIVE_ICON_SOURCE").join("index.json")).unwrap();
    let source: serde_json::Value = serde_json::from_slice(&source).unwrap();
    let profile = dir("NATIVE_INTERACTION_PROFILE");
    for name in ["inventory", "normal"] {
        let bytes = fs::read(profile.join(format!("extended-{name}/inventory.json"))).unwrap();
        let data: Profile = serde_json::from_slice(&bytes).unwrap();
        let (_, catalog) = data.build().unwrap();
        let sheet = Sheet::load(
            &path,
            "e8a9527e9ac178c00b41dd862fc6a51de46da1604d3edacc5225f1c586923e36",
            &catalog,
        )
        .unwrap();
        assert_eq!(sheet.items.len(), 171);
        let mut image = fs::read(profile.join(name).join("dashboard.rgba")).unwrap();
        let original = image.clone();
        sheet.extend(&path, &mut image).unwrap();
        assert_eq!(image.len(), 22_409_216);
        let read = |x: u32, y: u32| {
            let at = (y as usize * 2 * ROW) + 4 * x as usize;
            &image[at..at + 4]
        };
        for (src, dst) in original
            .as_chunks::<ROW>()
            .0
            .iter()
            .zip(image.as_chunks::<{ 2 * ROW }>().0)
        {
            assert_eq!(src, &dst[..ROW]);
        }
        let mut raw = Vec::new();
        for (id, tiles) in &sheet.items {
            let expected = |role: &str| {
                source["regions"][format!("{role}_{id}")]["rgba_sha256"]
                    .as_str()
                    .unwrap()
            };
            for (role, [x, y, w, h]) in [("item", tiles.grid), ("hud", tiles.hud)] {
                raw.clear();
                for j in y..y + h {
                    for i in x..x + w {
                        raw.extend_from_slice(read(i, j))
                    }
                }
                assert_eq!(sha256(&raw), expected(role));
            }
            let Card {
                size: [w, h],
                address: [first, top, bank],
            } = tiles.card;
            raw.clear();
            for y in 0..h {
                for x in 0..w {
                    let n = first + (y / 8) * w.div_ceil(8) + x / 8;
                    let col = 512 + 2 * (n % 256);
                    let row = top + n / 256;
                    let tile = u32::from(u16::from_le_bytes([
                        read(col, row)[3],
                        read(col + 1, row)[3],
                    ]));
                    raw.extend_from_slice(read(
                        512 + 8 * (tile % 64) + x % 8,
                        bank + 8 * (tile / 64) + y % 8,
                    ));
                }
            }
            assert_eq!(sha256(&raw), expected("preview"));
        }
        println!("{name}: restored 513 icons with the legacy atlas intact");
    }
}
