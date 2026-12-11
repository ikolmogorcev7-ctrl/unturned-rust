//! Hash protocol tests over bounded public readers, not decoder/layout admission.
use super::*;
use crate::bundle::character::appearance::fixtures as f;

struct Fixture {
    graph: String,
    pair: String,
    bindings: Vec<RendererMaterialSlots>,
    materials: Vec<AppearanceMaterial>,
    textures: Vec<ObjectEvidence>,
    shaders: Vec<ObjectEvidence>,
}
impl Fixture {
    fn new() -> Self {
        Self::from_spec(f::MaterialSpec::default(), false)
    }
    fn from_spec(mut spec: f::MaterialSpec, different_context: bool) -> Self {
        // Preserve an extra alias occurrence without another texture payload.
        spec.textures.push(spec.textures[0].clone());
        let mut local = f::scoped_file(
            &[
                (137, 137, f::renderer(&f::RendererSpec::default())),
                (
                    137,
                    138,
                    f::renderer(&f::RendererSpec {
                        mesh: f::ptr(0, 51),
                        ..Default::default()
                    }),
                ),
                (43, 50, vec![0x43, 0]),
                (43, 51, vec![0x43, 1]),
                (21, 21, f::material(&spec).0),
                (28, 901, vec![0x28, 9]),
                (48, 501, vec![0x48, 5]),
            ],
            &["globalgamemanagers.assets"],
        );
        if different_context {
            // Metadata only: same native object bytes, another explicit type hash.
            // This remains public-reader SavedPrefixOnly, never original proof.
            local
                .types
                .iter_mut()
                .find(|t| t.class_id == 21)
                .unwrap()
                .old_type_hash = Some([0xa5; 16]);
        }
        let external = f::file(28, -901, &[0x28, 7]);
        Self::from_bundle(f::bundle(vec![
            ("resources.assets".into(), local),
            ("globalgamemanagers.assets".into(), external),
        ]))
    }
    fn from_bundle(bundle: BundleReader) -> Self {
        let mut reader = IdentityReader::new(&bundle).unwrap();
        let material_reference = reader.resolve(0, f::ptr(0, 21), 21).unwrap();
        let (evidence, decoded) = reader
            .read(
                material_reference.key().unwrap(),
                21,
                material_reference.identity(),
                |file, index| {
                    unity_rs_core::material::read_material(file, index, material::reader_limits())
                        .map_err(|e| AppearanceError::Invalid(e.to_string()))
                },
            )
            .unwrap();
        let payload =
            material::retain_material(decoded, &mut material::RetainBudget::default()).unwrap();
        let shader = reader.resolve(0, payload.shader(), 48).unwrap();
        let shaders = vec![shader.target.as_ref().unwrap().clone()];
        let mut textures = Vec::new();
        let mut references = Vec::new();
        for environment in payload.texture_environments() {
            let reference = reader
                .resolve(0, environment.value().texture(), 28)
                .unwrap();
            if let Some(target) = &reference.target {
                if !textures.iter().any(|e: &ObjectEvidence| e == target) {
                    textures.push(target.clone());
                }
            }
            references.push(reference);
        }
        let graph = "1".repeat(64);
        let pair = "2".repeat(64);
        let bindings = (0..2)
            .map(|i| RendererMaterialSlots {
                renderer: reader
                    .object((0, 137 + i), 137, None)
                    .unwrap()
                    .identity()
                    .clone(),
                mesh: reader
                    .object((0, 50 + i), 43, None)
                    .unwrap()
                    .identity()
                    .clone(),
                graph: graph.clone(),
                geometry_payload: format!("{:064x}", i + 3),
                submesh_ordinal: 0,
                slot_ordinal: 0,
                reference: material_reference.clone(),
                material: Some(0),
                prefix_bytes: 0,
                trailing_bytes: 40,
                batching: AuthoredBatching {
                    first_sub_mesh: 0,
                    sub_mesh_count: 0,
                    root: identity::RawPPtr {
                        file_id: 0,
                        path_id: 0,
                    },
                },
            })
            .collect();
        Self {
            graph,
            pair,
            bindings,
            textures,
            shaders,
            materials: vec![AppearanceMaterial {
                evidence,
                payload,
                shader,
                textures: references,
            }],
        }
    }
    fn fingerprint(&self) -> String {
        fingerprint::appearance(
            &self.graph,
            &self.pair,
            &self.bindings,
            &self.materials,
            &self.textures,
            &self.shaders,
        )
    }
}

#[test]
fn appearance_fingerprint_separates_raw_refs_status_presence_identity_context_and_generations() {
    let original = Fixture::new();
    let expected = original.fingerprint();
    let changes: [fn(&mut Fixture); 17] = [
        |f| f.graph = "f".repeat(64),
        |f| f.pair = "f".repeat(64),
        |f| f.bindings[0].graph = "f".repeat(64),
        |f| f.bindings[0].geometry_payload = "f".repeat(64),
        |f| f.bindings[0].renderer.object_sha256 = "f".repeat(64),
        |f| f.bindings[0].mesh.serialized_file = "globalgamemanagers.assets".into(),
        |f| f.bindings[0].mesh.object_bytes += 1,
        |f| f.bindings[0].reference.raw.file_id = 1,
        |f| f.bindings[0].reference.raw.path_id = -21,
        |f| f.bindings[0].reference.status = ReferenceStatus::UnresolvedReference,
        |f| f.bindings[0].reference.diagnostic = Some(String::new()),
        |f| f.bindings[0].reference.target = None,
        |f| f.bindings[0].material = None,
        |f| f.bindings[0].slot_ordinal = 1,
        |f| f.bindings[0].submesh_ordinal = 1,
        |f| f.materials[0].textures[1].status = ReferenceStatus::UnresolvedExternal,
        |f| f.materials[0].shader.raw.path_id = -501,
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut changed = Fixture::new();
        change(&mut changed);
        assert_ne!(
            expected,
            changed.fingerprint(),
            "mutation {i}: raw values withheld"
        );
    }
    let context = Fixture::from_spec(f::MaterialSpec::default(), true);
    assert_eq!(
        original.materials[0].evidence.identity(),
        context.materials[0].evidence.identity()
    );
    assert_ne!(
        original.materials[0].evidence.context(),
        context.materials[0].evidence.context()
    );
    assert_ne!(expected, context.fingerprint());
    assert_eq!(expected, original.fingerprint());
}

#[test]
fn appearance_fingerprint_keeps_authored_slot_property_and_reference_occurrence_order() {
    let original = Fixture::new();
    let expected = original.fingerprint();
    let mut reordered = Fixture::new();
    reordered.bindings.reverse();
    assert_ne!(expected, reordered.fingerprint());
    let mut reordered = Fixture::new();
    reordered.materials[0].textures.swap(0, 2);
    assert_ne!(expected, reordered.fingerprint());
    let mut spec = f::MaterialSpec::default();
    spec.floats.swap(0, 1);
    assert_ne!(expected, Fixture::from_spec(spec, false).fingerprint());
    let mut spec = f::MaterialSpec::default();
    spec.textures[0].offset[0] = 0.;
    assert_ne!(expected, Fixture::from_spec(spec, false).fingerprint());
    let mut spec = f::MaterialSpec::default();
    spec.integers[0].1 = i32::MAX;
    assert_ne!(expected, Fixture::from_spec(spec, false).fingerprint());
}

#[test]
fn appearance_aliases_keep_every_occurrence_and_one_immutable_payload_without_source_lifetime() {
    let captured = Fixture::new(); // Reader/Bundle/Region dropped by constructor.
    let expected = captured.fingerprint();
    assert_eq!(captured.bindings.len(), 2);
    assert_eq!(captured.materials.len(), 1);
    assert!(captured.bindings.iter().all(|b| b.material == Some(0)));
    assert_eq!(captured.materials[0].textures.len(), 4);
    assert_eq!(captured.textures.len(), 2);
    assert_eq!(
        captured.materials[0].textures[0].target,
        captured.materials[0].textures[3].target
    );
    assert_eq!(
        captured.materials[0].textures[1].status,
        ReferenceStatus::AuthoredNull
    );
    let mut changed = Fixture::new();
    changed.materials[0].textures.pop();
    assert_ne!(expected, changed.fingerprint());
    assert_eq!(
        captured.materials[0].payload.texture_environments()[0]
            .value()
            .offset_bits()[0],
        (-0_f32).to_bits()
    );
    assert_eq!(expected, captured.fingerprint());
}
