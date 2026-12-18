use super::super::fixtures::{Node, Spec as TextureSpec, fixture};
use super::*;
use std::cell::Cell;

#[test]
fn missing_duplicate_and_wrong_kind_width_refuse_before_dynamic_reader() {
    let changes: [fn(&mut super::super::fixtures::Fixture); 7] = [
        |f| f.node_mut("m_Width").name = "NotWidth".into(),
        |f| f.node_mut("m_Height").name = "m_Width".into(),
        |f| f.node_mut("m_Width").size = 8,
        |f| f.node_mut("m_CompleteImageSize").ty = "int".into(),
        |f| f.node_mut("m_IsReadable").size = 4,
        |f| f.node_mut("m_TextureSettings").size = 20,
        |f| f.node_mut("m_StreamData").size = 16,
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut input = fixture(&TextureSpec::default());
        change(&mut input);
        let file = input.file();
        let calls = Cell::new(0);
        assert!(
            read_with_hook(&file, 0, || calls.set(calls.get() + 1)).is_err(),
            "case{i}"
        );
        assert_eq!(
            calls.get(),
            0,
            "Schema gate must precede public dynamic reader"
        );
    }
}

#[test]
fn selected_embedded_node_cap_accepts512_and_refuses513_before_dynamic() {
    let mut input = fixture(&TextureSpec::default());
    while input.nodes.len() < 512 {
        input.nodes.push(Node::new(
            "int",
            &format!("extra{}", input.nodes.len()),
            1,
            4,
        ));
        input.payload.extend_from_slice(&0_i32.to_le_bytes());
    }
    let calls = Cell::new(0);
    read_with_hook(&input.file(), 0, || calls.set(calls.get() + 1)).unwrap();
    assert_eq!(calls.get(), 1);
    input.nodes.push(Node::new("int", "tooMany", 1, 4));
    input.payload.extend_from_slice(&0_i32.to_le_bytes());
    let calls = Cell::new(0);
    assert!(
        read_with_hook(&input.file(), 0, || calls.set(calls.get() + 1))
            .unwrap_err()
            .contains("node cap512")
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn embedded_name_footprint_exact32k_and_plus_one_are_before_dynamic_gates() {
    let mut input = fixture(&TextureSpec::default());
    let baseline = input.file();
    let tree = baseline.types[0].type_tree.as_ref().unwrap();
    let resolved = tree
        .nodes
        .iter()
        .map(|n| n.type_name.len() + n.field_name.len())
        .sum::<usize>();
    input.extra_tree_string_bytes = RETAINED - resolved - tree.string_buffer.len();
    let calls = Cell::new(0);
    read_with_hook(&input.file(), 0, || calls.set(calls.get() + 1)).unwrap();
    assert_eq!(calls.get(), 1);
    input.extra_tree_string_bytes += 1;
    let calls = Cell::new(0);
    assert!(
        read_with_hook(&input.file(), 0, || calls.set(calls.get() + 1))
            .unwrap_err()
            .contains("names exceed32KiB")
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn object_class_size_embedded_presence_and_depth_guard_before_dynamic() {
    for mode in 0..4 {
        let mut input = fixture(&TextureSpec::default());
        match mode {
            0 => input.payload.resize(OBJECT as usize + 1, 0),
            1 => input.class_id = 21,
            2 => input.embedded_tree = false,
            _ => {
                for level in 1..33 {
                    input
                        .nodes
                        .push(Node::new("Nested", &format!("depth{level}"), level, -1));
                }
                input.nodes.push(Node::new("UInt8", "leaf", 33, 1));
                input.payload.push(0);
            }
        }
        let calls = Cell::new(0);
        assert!(read_with_hook(&input.file(), 0, || calls.set(calls.get() + 1)).is_err());
        assert_eq!(calls.get(), 0);
    }
}

#[test]
fn retained_records_are_ordered_typed_owned_and_optional_absence_is_not_default() {
    let mut input = fixture(&TextureSpec {
        mip_bias_bits: 0x8000_0000,
        ..TextureSpec::default()
    });
    let raw = read(&input.file(), 0).unwrap();
    assert_eq!(raw.integer("m_Width").unwrap(), 2);
    assert_eq!(raw.unsigned("m_CompleteImageSize").unwrap(), 16);
    assert!(raw.integer("m_CompleteImageSize").is_err());
    assert!(raw.unsigned("m_Width").is_err());
    assert!(raw.has("m_IsAlphaChannelOptional"));
    assert!(!raw.has("m_AlphaIsTransparency"));
    assert!(raw.integer("missing").is_err());
    let bias = raw
        .fields
        .iter()
        .find(|f| f.path == "m_TextureSettings/m_MipBias")
        .unwrap();
    assert!(matches!(bias.value, Some(Scalar::Float32Bits(0x8000_0000))));
    let paths = raw
        .fields
        .iter()
        .filter(|f| f.present)
        .map(|f| f.path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        &paths[..4],
        &[
            "m_Name",
            "m_ForcedFallbackFormat",
            "m_DownscaleFallback",
            "m_IsAlphaChannelOptional"
        ]
    );
    let previous = raw.image.sha256.clone();
    input.payload.fill(0xff);
    drop(input);
    assert_eq!(raw.image.sha256, previous);
    assert_eq!(raw.integer("m_Width").unwrap(), 2);
    let json = serde_json::to_string(&raw).unwrap();
    assert!(!json.contains("synthetic texture payload"));
    assert!(json.len() < RETAINED);
}
