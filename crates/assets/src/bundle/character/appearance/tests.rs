use super::*;

#[test]
fn one_slot_one_submesh_is_the_only_authorized_mapping_profile() {
    assert!(source::profile(1, 1).is_ok());
    for (slots, subs) in [(0, 1), (2, 1), (1, 0), (1, 2), (32, 32)] {
        let e = source::profile(slots, subs).unwrap_err();
        assert!(matches!(e, AppearanceError::Unsupported(_)));
        assert!(e.to_string().contains("no material0/repeat-last"));
    }
}
#[test]
fn null_and_missing_remain_visible_while_wrong_class_and_ambiguity_have_no_association() {
    use identity::{ReferenceEvidence, ReferenceStatus as S};
    let mut r = ReferenceEvidence {
        raw: identity::RawPPtr {
            file_id: 0,
            path_id: 0,
        },
        status: S::AuthoredNull,
        target: None,
        observed_class: None,
        observed_bytes: None,
        diagnostic: None,
    };
    assert!(source::reference_allowed(&r).is_ok());
    for status in [S::UnresolvedReference, S::UnresolvedExternal] {
        r.status = status;
        assert!(source::reference_allowed(&r).is_ok());
        assert!(r.key().is_none());
    }
    for status in [
        S::WrongClass,
        S::AmbiguousReference,
        S::InvalidReference,
        S::UnsupportedContext,
    ] {
        r.status = status;
        assert!(matches!(
            source::reference_allowed(&r),
            Err(AppearanceError::Unsupported(_))
        ));
    }
}
#[test]
fn canonical_report_budget_includes_lf_and_publication_checks_source_before_import() {
    assert_eq!(fingerprint::canonical(&"x", 4).unwrap().bytes, 4);
    assert!(fingerprint::canonical(&"x", 3).is_err());
    let root = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let inside = root.path().join("blocked.json");
    let result = write_original_character_appearance(root.path(), scratch.path(), &inside);
    assert!(
        matches!(result,Err(AppearanceError::Invalid(s))if s.contains("outside the source root"))
    );
    assert!(!inside.exists());
    let existing = scratch.path().join("exists.json");
    std::fs::write(&existing, b"preserve").unwrap();
    let result = write_original_character_appearance(root.path(), scratch.path(), &existing);
    assert!(matches!(result,Err(AppearanceError::Invalid(s))if s.contains("already exists")));
    assert_eq!(std::fs::read(&existing).unwrap(), b"preserve");
}
#[test]
fn shader_and_texture_object_hashes_are_not_payload_admission() {
    use identity::IdentityReader;
    let bundle = fixtures::bundle(vec![(
        "resources.assets".to_string(),
        fixtures::scoped_file(
            &[(28, 901, vec![1, 2, 3, 4]), (48, 501, vec![8, 9, 10])],
            &[],
        ),
    )]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    let tex = r.resolve(0, fixtures::ptr(0, 901), 28).unwrap();
    let shader = r.resolve(0, fixtures::ptr(0, 501), 48).unwrap();
    assert_ne!(
        tex.identity().unwrap().object_sha256,
        shader.identity().unwrap().object_sha256
    );
    let calls = std::cell::Cell::new(0);
    for (class, key) in [(28, tex.key().unwrap()), (48, shader.key().unwrap())] {
        assert!(matches!(
            r.read(key, class, None, |_, _| {
                calls.set(1);
                Ok(())
            }),
            Err(AppearanceError::Unsupported(_))
        ));
    }
    assert_eq!(calls.get(), 0);
}
#[test]
fn second_public_material_semantic_failure_never_publishes_the_first() {
    let good = fixtures::MaterialSpec::default();
    let bad = fixtures::MaterialSpec {
        floats: vec![(b"Bad".to_vec(), f32::NAN)],
        ..good.clone()
    };
    let payloads = [fixtures::material(&good).0, fixtures::material(&bad).0];
    let bundle = fixtures::bundle(vec![(
        "resources.assets".to_string(),
        fixtures::scoped_file(
            &[(21, 1, payloads[0].clone()), (21, 2, payloads[1].clone())],
            &[],
        ),
    )]);
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let output = outside.path().join("no-partial.json");
    let callbacks = std::cell::Cell::new(0);
    let publications = std::cell::Cell::new(0);
    let result = with_complete_audit(
        || {
            let mut reader = identity::IdentityReader::new(&bundle)?;
            let mut budget = material::RetainBudget::default();
            let mut retained = Vec::new();
            for id in [1, 2] {
                let (_, raw) = reader.read((0, id), 21, None, |file, index| {
                    callbacks.set(callbacks.get() + 1);
                    unity_rs_core::material::read_material(file, index, material::reader_limits())
                        .map_err(|e| AppearanceError::Invalid(e.to_string()))
                })?;
                retained.push(material::retain_material(raw, &mut budget)?);
            }
            Ok(retained)
        },
        |complete| {
            publications.set(1);
            crate::source_io::save_json_new(&complete.len(), root.path(), &output, 1024)
                .map_err(AppearanceError::Invalid)
        },
    );
    assert!(matches!(result,Err(AppearanceError::Invalid(s))if s.contains("Nonfinite")));
    assert_eq!(callbacks.get(), 2);
    assert_eq!(publications.get(), 0);
    assert!(!output.exists());
}
