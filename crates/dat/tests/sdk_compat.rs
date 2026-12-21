//! Compatibility expectations come from U3 SDK revision
//! c8f74c43e229e0510f246b17c0650c050ae0d203, not the Rust implementation.
//! See docs/DAT.md for source test names, fixture extraction, and hashes.
//! This file contains adapted SDK test cases; see root LICENSE.txt and
//! THIRDPARTYNOTICES.txt for the applicable U3 SDK notices and terms.

use native_dat::{Dictionary, Value, parse, parse_report};

fn object<'a>(dictionary: &'a Dictionary, key: &str) -> &'a Dictionary {
    dictionary
        .get(key)
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("expected dictionary at {key}"))
}

#[test]
fn sdk_safe_v1_asset_cases_have_the_original_expected_values() {
    // DatParserTests.ParseSafeV1Asset: both actual verbatim TestCase strings.
    for contents in [
        include_str!("fixtures/sdk_safe_v1.dat"),
        include_str!("fixtures/sdk_safe_v1_comments.dat"),
    ] {
        let document = parse(contents).expect("SDK's safe v1 case should parse cleanly");
        assert_eq!(document.root.get_str("Type"), Some("Item"));
        assert_eq!(document.root.get_str("ID"), Some("342"));
        assert_eq!(
            document.root.get_str("GUID"),
            Some("4d362f61e4324509844feedd1a69ae19")
        );
        assert!(matches!(document.root.get("Flag1"), Some(Value::Flag)));
        assert_eq!(document.root.get_str("EnableSomething"), Some("true"));
        assert_eq!(document.root.len(), 5);
    }
}

#[test]
fn sdk_safe_v2_cases_keep_nested_structure_with_comments_and_commas() {
    // DatParserTests.ParseSafeV2Asset has exactly these same three variants.
    for contents in [
        include_str!("fixtures/sdk_safe_v2.asset"),
        include_str!("fixtures/sdk_safe_v2_comments.asset"),
        include_str!("fixtures/sdk_safe_v2_commas.asset"),
    ] {
        let document = parse(contents).expect("SDK's safe v2 case should parse cleanly");
        let metadata = object(&document.root, "Metadata");
        assert_eq!(
            metadata.get_str("GUID"),
            Some("4d362f61e4324509844feedd1a69ae19")
        );
        assert_eq!(metadata.get_str("Type"), Some("SDG.Unturned.ItemAsset"));
        let asset = object(&document.root, "Asset");
        assert_eq!(asset.get_str("Name"), Some("Bear+Dog"));
        let structure = object(asset, "Struct");
        assert_eq!(structure.get_str("X"), Some("1"));
        assert_eq!(structure.get_str("Y"), Some("2"));
        let array = asset.get("Array").and_then(Value::as_list).unwrap();
        assert_eq!(array.len(), 2);
        for (index, (a, b)) in [("3", "4"), ("5", "6")].into_iter().enumerate() {
            let entry = array[index].as_object().unwrap();
            assert_eq!(entry.get_str("A"), Some(a));
            assert_eq!(entry.get_str("B"), Some(b));
        }
    }
}

#[test]
fn sdk_flags_are_distinct_from_quoted_empty_strings() {
    // ParseFlag/ParseMultipleFlags plus DatParser.ReadDictionaryValue's null.
    let document = parse("Flag1\n\nFlag2\nEmpty \"\"\nValue text").unwrap();
    assert!(matches!(document.root.get("FLAG1"), Some(Value::Flag)));
    assert!(matches!(document.root.get("flag2"), Some(Value::Flag)));
    assert_eq!(document.root.get_str("Empty"), Some(""));
    assert_eq!(document.root.get_str("Value"), Some("text"));
    assert!(document.root.get("absent").is_none());
}

#[test]
fn sdk_unquoted_values_keep_spaces_comment_text_and_punctuation() {
    // ParseValueWithTrailingSpaces and IgnoreCommentsOnSameLineAsDictionaryValue.
    for (input, expected) in [
        ("key value  \n", "value  "),
        ("key value with spaces", "value with spaces"),
        ("key value // comment", "value // comment"),
        (
            "Flag // With mis-configured comment",
            "// With mis-configured comment",
        ),
        ("key value,", "value,"),
        ("key []", "[]"),
        ("key {}", "{}"),
        ("key { }", "{ }"),
        ("key [ ]", "[ ]"),
    ] {
        let key = if input.starts_with("Flag") {
            "Flag"
        } else {
            "key"
        };
        assert_eq!(
            parse(input).unwrap().root.get_str(key),
            Some(expected),
            "{input:?}"
        );
    }
}

#[test]
fn sdk_comments_follow_quoted_values_but_not_unquoted_list_values() {
    // IgnoreRootComments and IgnoreCommentsOnSameLineAs{Dictionary,List}Value.
    let document = parse(
        "// before\n\"key with space\" \"value\"//comment\nlist\n[\n\
         value // comment\n\"value\" // comment\n]\n// after",
    )
    .unwrap();
    assert_eq!(document.root.len(), 2);
    assert_eq!(document.root.get_str("key with space"), Some("value"));
    let list = document.root.get("list").and_then(Value::as_list).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].as_str(), Some("value // comment"));
    assert_eq!(list[1].as_str(), Some("value"));
}

#[test]
fn sdk_next_line_container_takes_precedence_over_same_line_value() {
    // ParseListOrDictionaryIgnoringValue documents this surprising SDK rule.
    for prefix in ["Key Value", "Key // comment", "\"Key\" Value"] {
        let list = parse(&format!("{prefix}\n[\n]")).unwrap();
        assert!(list.root.get("Key").unwrap().as_list().unwrap().is_empty());
        let dictionary = parse(&format!("{prefix}\n{{\n}}")).unwrap();
        assert!(object(&dictionary.root, "Key").is_empty());
    }
}

#[test]
fn sdk_lists_can_mix_scalars_dictionaries_and_other_lists() {
    // ParseListWithMixedTypes and ParseValueInGrandchildDictionary.
    let document = parse("list\n[\nvalue1\n{\nkey value\n}\n[\ninner\n]\nvalue2\n]").unwrap();
    let list = document.root.get("list").and_then(Value::as_list).unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].as_str(), Some("value1"));
    assert_eq!(list[1].as_object().unwrap().get_str("key"), Some("value"));
    assert_eq!(list[2].as_list().unwrap()[0].as_str(), Some("inner"));
    assert_eq!(list[3].as_str(), Some("value2"));
}

#[test]
fn sdk_valid_escapes_and_quoted_physical_newlines_have_known_values() {
    // ParseValidEscapeSequences, ParseQuotedValueWithEscapedQuotes,
    // ParseMultiLineString, and ParseEscapedNewLine.
    for (input, expected) in [
        ("key \\n", "\n"),
        ("key \\t", "\t"),
        (r"key \\", "\\"),
        ("key \"\\n\"", "\n"),
        ("key \"\\t\"", "\t"),
        ("key \"\\\\\"", "\\"),
        ("key \"\\\"\"", "\""),
        ("key \"line1\nline2\"", "line1\nline2"),
    ] {
        assert_eq!(
            parse(input).unwrap().root.get_str("key"),
            Some(expected),
            "{input:?}"
        );
    }
}

#[test]
fn sdk_bad_path_escapes_recover_original_text_and_report_diagnostics() {
    // DatParserErrorTests.InvalidEscapeSequence, quoted and unquoted cases.
    for input in [r"key path\of\asset", r#"key "path\of\asset""#] {
        let report = parse_report(input).expect("recoverable lexical error");
        assert!(!report.diagnostics.is_empty());
        assert_eq!(report.document.root.get_str("key"), Some(r"path\of\asset"));
        assert!(parse(input).is_err(), "strict API must surface SDK errors");
    }
}

#[test]
fn sdk_duplicate_keys_are_case_insensitive_and_last_value_wins_in_recovery() {
    // DatParserErrorTests.DuplicateKey + DatDictionary OrdinalIgnoreCase.
    for input in ["key value1\nkey value2", "Key value1\nkEY value2"] {
        let report = parse_report(input).unwrap();
        assert!(!report.diagnostics.is_empty());
        assert_eq!(report.document.root.len(), 1);
        assert_eq!(report.document.root.get_str("KEY"), Some("value2"));
        assert!(parse(input).is_err());
    }
}

#[test]
fn sdk_missing_container_terminators_preserve_recovered_contents() {
    // DictionaryWithoutClosingBrace and ListWithoutClosingBracket.
    let dictionary_input = "key1\n{\nkey2 value2";
    let report = parse_report(dictionary_input).unwrap();
    assert!(!report.diagnostics.is_empty());
    assert_eq!(
        object(&report.document.root, "key1").get_str("key2"),
        Some("value2")
    );
    assert!(parse(dictionary_input).is_err());
    let list_input = "key\n[\nvalue";
    let report = parse_report(list_input).unwrap();
    assert!(!report.diagnostics.is_empty());
    let list = report
        .document
        .root
        .get("key")
        .and_then(Value::as_list)
        .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].as_str(), Some("value"));
    assert!(parse(list_input).is_err());
}

#[test]
fn sdk_unclosed_quote_reports_opening_line_across_line_endings() {
    // DatParserErrorTests.LineNumberCounting, representative LF/CR/CRLF cases.
    for separator in ["\n", "\r", "\r\n"] {
        for preceding_lines in 0..=2 {
            let input = format!(
                "{}\"{separator}{separator}",
                separator.repeat(preceding_lines)
            );
            let report = parse_report(&input).unwrap();
            assert!(!report.diagnostics.is_empty());
            assert!(
                report
                    .diagnostics
                    .iter()
                    .any(|error| error.line == preceding_lines + 1),
                "missing opening line {} in {:?}",
                preceding_lines + 1,
                report.diagnostics
            );
            assert!(parse(&input).is_err());
        }
    }
}
