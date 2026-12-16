// SPDX-License-Identifier: CC0-1.0

//! Which CHARACTERS an export's `s3KeyPrefix` may carry.
//!
//! RULE: a start is refused on the characters of its `s3KeyPrefix` exactly when the prefix
//! carries a character of the class the refusal names — an ASCII control character, one of
//! `U+0000..=U+001F` or `U+007F`, the ASCII ranges Amazon S3's key-naming guidance names as
//! the ones to avoid in a key — and every other character an object key carries, non-ASCII
//! ones included, is admitted and is stored verbatim. So the `message` a refusal hands the
//! caller always names a clause the submitted value really missed.
//!
//! `S3KeyPrefix` is modelled `@length(1, 850)` with no `@pattern` (source:
//! `smithy_query(query="shape",shape="S3KeyPrefix")`), so the centralized constraint walk
//! admits any text and this rule is the handler's own.
//!
//! The rows differ along what the rule generalises over: WHICH character class the prefix
//! carries. They sit on each published bound of the ASCII control range (`U+0000`,
//! `U+001F`, `U+007F`) and one past each of them (`U+0020`, `U+007E`, `U+0080`), and span
//! the non-ASCII classes a key does carry — the C1 control block the ASCII range excludes,
//! a format character, letters outside ASCII, and an astral symbol.
//!
//! Every case drives the real wire path: the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers.

use serde_json::json;

use crate::domain_export_lifecycle::{
    call, emulator_with_domains, error_code, member, ok_call, summary_arns,
};

/// The domain every start below exports; declared by the test, as no modelled operation
/// of this service creates one.
const DOMAIN: &str = "prefix-characters";

/// A bucket name the modelled `S3BucketName` pattern admits, so no row is refused on it.
const BUCKET: &str = "prefix-characters-bucket";

/// The sentence this service hands a caller whose `s3KeyPrefix` it refused, rendered here
/// rather than taken from the crate under test.
const REFUSAL: &str = "Found invalid value for parameter S3KeyPrefix. S3KeyPrefix must be a \
                       relative object-key prefix: free of ASCII control characters, which \
                       an object key cannot carry, and of a leading '/' or a '.' or '..' \
                       path element, each of which would compose a key outside the prefix \
                       the export was asked for";

/// One row: the case, and the `s3KeyPrefix` it starts an export with.
type Row = (&'static str, String);

/// The rows, each naming the character class its prefix carries.
fn rows() -> Vec<Row> {
    vec![
        // The ASCII control range's published bounds, and the character just past each.
        ("the first ASCII control, NUL", with_character('\u{0}')),
        ("an ASCII control inside the range", with_character('\u{1}')),
        ("the last C0 ASCII control", with_character('\u{1f}')),
        ("the character just past the C0 range, a space", with_character('\u{20}')),
        ("the character just before DEL, a tilde", with_character('\u{7e}')),
        ("DEL, the last ASCII control", with_character('\u{7f}')),
        // The C1 control block: Unicode control characters that are not ASCII ones, the
        // first of which is also the character just past DEL. The block's own bounds, and
        // an instance in between.
        ("the first C1 control, just past DEL", with_character('\u{80}')),
        ("a C1 control, NEL", with_character('\u{85}')),
        ("the last C1 control", with_character('\u{9f}')),
        // Other non-ASCII classes an object key carries.
        ("a non-ASCII format character", with_character('\u{200b}')),
        ("non-ASCII letters", "exportés/".to_string()),
        ("a script outside ASCII", "日本語/exports/".to_string()),
        ("an astral symbol", with_character('\u{1f600}')),
        // And plain text, so the table says what an untouched prefix does.
        ("plain ASCII text", "exports/2026/".to_string()),
        // A non-ASCII control beside a clause the prefix really does miss: refused on that
        // clause, not on the character.
        (
            "a C1 control under a leading separator",
            format!("/{}", with_character('\u{85}')),
        ),
    ]
}

/// A nested prefix carrying `character` and nothing else unusual: no leading separator and
/// no `.` or `..` path element, so the character class is the only clause in question.
fn with_character(character: char) -> String {
    format!("exports/held{character}here/")
}

/// The clauses of [`REFUSAL`] the prefix really misses — the requirement states three, and
/// a refusal is owed exactly when `s3_key_prefix` misses at least one.
fn clauses_missed(s3_key_prefix: &str) -> Vec<&'static str> {
    let mut missed = Vec::new();
    if s3_key_prefix
        .chars()
        .any(|character| character.is_ascii_control())
    {
        missed.push("free of ASCII control characters");
    }
    if s3_key_prefix.starts_with('/') {
        missed.push("free of a leading '/'");
    }
    if s3_key_prefix
        .split('/')
        .any(|element| element == "." || element == "..")
    {
        missed.push("free of a '.' or '..' path element");
    }
    missed
}

#[tokio::test]
async fn a_key_prefix_is_refused_only_for_a_character_class_the_refusal_names() {
    let router = emulator_with_domains(&[DOMAIN]);

    for (case, prefix) in rows() {
        let missed = clauses_missed(&prefix);
        let request = json!({
            "domainName": DOMAIN,
            "s3Bucket": BUCKET,
            "s3KeyPrefix": prefix,
        });

        if missed.is_empty() {
            // Nothing the requirement states is missing, so the start is served and the
            // prefix reaches the store exactly as it was sent.
            let started = ok_call(&router, "StartDomainExport", &request).await;
            let arn = member(&started, "exportArn").unwrap_or_else(|| {
                panic!("case {case:?}: the start must mint an exportArn, got {started:?}")
            });
            let fetched = ok_call(&router, "GetExport", &json!({ "exportArn": arn })).await;
            assert_eq!(
                member(&fetched, "s3KeyPrefix").as_deref(),
                Some(prefix.as_str()),
                "case {case:?}: the stored prefix must be the one the start named, got {fetched:?}"
            );
            continue;
        }

        // A clause really is missed, so the refusal is owed — and states that very
        // requirement, with nothing the caller sent echoed into it.
        let (status, body) = call(&router, "StartDomainExport", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: missing {missed:?}, so expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: expected InvalidParameterValueException, got {body:?}"
        );
        let stated = member(&body, "message").unwrap_or_else(|| {
            panic!("case {case:?}: the refusal requires a message, got {body:?}")
        });
        assert_eq!(
            stated,
            format!("{REFUSAL}."),
            "case {case:?}: expected the stated requirement, got {stated:?}"
        );
        assert!(
            !stated.contains(prefix.as_str()),
            "case {case:?}: the refusal must not echo the submitted prefix, got {stated:?}"
        );
    }

    // Only the admitted rows reached the store: a refused start mints and writes nothing.
    let admitted: Vec<&str> = rows()
        .iter()
        .filter(|(_, prefix)| clauses_missed(prefix).is_empty())
        .map(|(case, _)| *case)
        .collect();
    let listed = ok_call(&router, "ListExports", &json!({ "domainName": DOMAIN })).await;
    assert_eq!(
        summary_arns(&listed).len(),
        admitted.len(),
        "case after every row: only the admitted prefixes {admitted:?} may have stored a \
         record, got {listed:?}"
    );
}
