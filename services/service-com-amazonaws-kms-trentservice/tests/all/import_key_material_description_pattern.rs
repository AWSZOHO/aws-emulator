// SPDX-License-Identifier: CC0-1.0

//! How `ImportKeyMaterial` states the `@pattern` its `KeyMaterialDescription` is held to,
//! over the awsJson1_1 wire.
//!
//! The rule under test: a value outside a constraint the model declares is refused 400
//! `ValidationException` whose clause quotes the expression this service PUBLISHES for the
//! member's shape, and `KeyMaterialDescriptionType` — `@length(0, 256)` over
//! `@pattern(^[a-zA-Z0-9:/_\s.-]+$)`
//! (`smithy_query(query="shape",shape="KeyMaterialDescriptionType")`) — is published exactly
//! as the model writes it, the leading `^` and trailing `$` included. The message is the only
//! machine-readable statement of the rule, so a client that lifts the expression out of it
//! and re-applies it has to judge the same values this service judges: an expression quoted
//! without its pair would be sought ANYWHERE in a value and would accept every value holding
//! one admitted character.
//!
//! The rows differ along what the rule generalises over: which character outside the class
//! the value carries, where in the value it sits, and the bound the value sits at — the
//! shortest value the expression admits none of being the empty one, which the member's own
//! `@length` minimum of 0 does admit.

use serde_json::{json, Value};

use super::harness::{b64, call, create_key, error_code, error_message, one_violation, text, router, REGION};

/// The expression `KeyMaterialDescriptionType` declares, written here exactly as the model
/// writes it — which is what a clause about that member quotes
/// (`smithy_query(query="shape",shape="KeyMaterialDescriptionType")`).
const PUBLISHED_PATTERN: &str = r"^[a-zA-Z0-9:/_\s.-]+$";

/// The member path a clause about `KeyMaterialDescription` is stated at: the member name as
/// the wire spells it.
const MEMBER: &str = "keyMaterialDescription";

/// The refusal a description outside the expression earns, in full.
fn pattern_refusal(value: &str) -> String {
    one_violation(&format!(
        "Value '{value}' at '{MEMBER}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {PUBLISHED_PATTERN}"
    ))
}

/// One row: the case, the description the request carries, and whether the expression
/// admits it.
type Row = (&'static str, &'static str, bool);

/// The descriptions under test. Every admitted character of the class appears in an
/// accepted row — the letters, the digits, the colon, the solidus, the underscore, the
/// whitespace, the full stop and the hyphen — and each refused row carries one character
/// the class does not admit.
fn rows() -> Vec<Row> {
    vec![
        ("a number sign inside the value", "batch#7 material", false),
        ("a vertical bar between two words", "batch|7", false),
        ("a percent sign at the end", "batch 7 100%", false),
        ("a plus sign at the start", "+batch 7", false),
        (
            "a parenthesised note, every character of which is outside the class",
            "(imported)",
            false,
        ),
        (
            // The empty value: inside the member's `@length` minimum of 0, outside an
            // expression whose class is quantified `+`.
            "the empty value, which the length admits and the expression does not",
            "",
            false,
        ),
        (
            "every character class the expression admits",
            "Batch 7: imported/key_material-v1.2",
            true,
        ),
        (
            "a tab, which the expression's whitespace class covers",
            "batch\t7",
            true,
        ),
    ]
}

/// A key whose material is imported, and a request body `ImportKeyMaterial`'s required
/// members are all present in — so the only thing a row changes is the description.
async fn importing_request(
    router: &smithy_server_runtime::MultiServiceRouter,
    description: &str,
) -> Value {
    let metadata = create_key(
        router,
        &json!({"Origin": "EXTERNAL", "KeySpec": "SYMMETRIC_DEFAULT"}),
    )
    .await;
    let key_id = text("setup", &metadata, "KeyId");
    json!({
        "KeyId": key_id,
        "ImportToken": b64(b"an import token"),
        "EncryptedKeyMaterial": b64(b"wrapped key material"),
        "KeyMaterialDescription": description,
    })
}

/// A description outside the modelled expression is refused with the expression as the
/// model writes it, anchors included; one inside it is not refused over that member at all.
#[tokio::test]
async fn an_import_description_outside_its_pattern_quotes_the_expression_as_declared() {
    let router = router();

    for (case, description, admitted) in rows() {
        let request = importing_request(&router, description).await;
        let (status, payload) = call(&router, REGION, "ImportKeyMaterial", &request).await;
        let code = error_code(&payload);
        let message = error_message(&payload);
        if admitted {
            assert_ne!(
                code, "ValidationException",
                "case {case:?}: an admitted description must earn no constraint refusal, got \
                 {payload}"
            );
            assert!(
                !message.contains(MEMBER),
                "case {case:?}: no clause may name this member, got {message:?}"
            );
            continue;
        }

        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        let expected = pattern_refusal(description);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
