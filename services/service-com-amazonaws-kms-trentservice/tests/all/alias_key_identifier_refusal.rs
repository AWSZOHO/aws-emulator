// SPDX-License-Identifier: CC0-1.0

//! Which `KeyId` values can name an ALIAS, and how a lookup that found none is worded —
//! driven end-to-end over the wire through the shared [`super::harness`].
//!
//! # The rule
//!
//! A `KeyId` member carries `KeyIdType`, `@length(1, 2048)` with no pattern
//! (`smithy_query(query="shape",shape="KeyIdType")`), while an alias name is
//! `AliasNameType`, `@length(1, 256)` over `@pattern(^[a-zA-Z0-9:/_-]+$)`
//! (`smithy_query(query="shape",shape="AliasNameType")`). So a `KeyId` can carry an
//! `alias/…` value that no alias could ever be held under. Such a value names no resource
//! this endpoint could have, and there is no alias ARN to report it by, so the lookup is
//! refused as the invalid key identifier it is — `Invalid keyId '<the value>'`, the value
//! echoed exactly as the request sent it, however long — while an alias name an alias COULD
//! be held under is reported as the missing alias it is, by the alias ARN of this endpoint.
//!
//! A value outside the character class the front door holds a key identifier to
//! (`crate::service::published_character_classes`) reaches no lookup at all: it is refused as
//! a constraint violation before any handler runs, which is the last case below.
//!
//! The rows differ along what the rule generalises over: how long the name is (each bound of
//! the modelled length and one past it), which characters it is written with, which form the
//! identifier takes (a bare `alias/<name>` and an alias ARN), and which operation resolved
//! it — every operation whose `KeyId` documentation lists the alias forms beside the key
//! ones.

use serde_json::json;

use super::harness::{
    alias_arn, b64, call, create_alias, create_key, error_code, error_message, failure, ok, router,
    text, REGION,
};

/// `AliasNameType`'s modelled maximum, counted over the whole `alias/<name>` value
/// (`smithy_query(query="shape",shape="AliasNameType")`).
const MAX_ALIAS_NAME: usize = 256;

/// The prefix every alias name carries ("the alias name must begin with alias/ followed by a
/// name" — `smithy_query(query="doc",shape="CreateAliasRequest",member="AliasName")`).
const ALIAS_PREFIX: &str = "alias/";

/// The operations whose `KeyId` accepts an alias and reports what the lookup found ("to
/// specify a KMS key, use its key ID, key ARN, alias name, or alias ARN" —
/// `smithy_query(query="doc",shape="DescribeKeyRequest,EncryptRequest,EncapsulateRequest",member="KeyId")`).
/// Each is called with the members it needs beside the identifier.
fn resolvers(identifier: &str) -> Vec<(&'static str, serde_json::Value)> {
    vec![
        ("DescribeKey", json!({"KeyId": identifier})),
        (
            "Encrypt",
            json!({"KeyId": identifier, "Plaintext": b64(b"x")}),
        ),
        (
            "Encapsulate",
            json!({"KeyId": identifier, "EncapsulationAlgorithm": "ML_KEM"}),
        ),
    ]
}

/// An alias name of `length` characters, prefix included.
fn alias_of_length(length: usize) -> String {
    format!(
        "{ALIAS_PREFIX}{}",
        "edge".repeat(length).chars().take(length - ALIAS_PREFIX.len()).collect::<String>()
    )
}

/// A `KeyId` naming an alias no alias could be held under is refused as an invalid key
/// identifier, with the value echoed in full; one naming an alias that COULD exist is
/// refused as the missing alias.
#[tokio::test]
async fn an_alias_identifier_is_refused_by_what_an_alias_can_be_named() {
    let router = router();

    // (case, the identifier, the sentence it is refused with)
    let longest = alias_of_length(MAX_ALIAS_NAME);
    let past_the_longest = alias_of_length(MAX_ALIAS_NAME + 1);
    let far_past = alias_of_length(2048);
    let spaced = format!("{ALIAS_PREFIX}two words");
    let dotted = format!("{ALIAS_PREFIX}dotted.name");
    let accented = format!("{ALIAS_PREFIX}caf\u{e9}");
    let rows: Vec<(String, String, String)> = vec![
        (
            "a name no alias is held under".to_string(),
            format!("{ALIAS_PREFIX}absent"),
            format!("Alias {} is not found.", alias_arn(REGION, "alias/absent")),
        ),
        (
            format!("a name at the modelled maximum of {MAX_ALIAS_NAME}"),
            longest.clone(),
            format!("Alias {} is not found.", alias_arn(REGION, &longest)),
        ),
        (
            "one character past the modelled maximum".to_string(),
            past_the_longest.clone(),
            format!("Invalid keyId '{past_the_longest}'"),
        ),
        (
            "a name as long as a KeyId may be".to_string(),
            far_past.clone(),
            format!("Invalid keyId '{far_past}'"),
        ),
        (
            "a name carrying a space, which the pattern excludes".to_string(),
            spaced.clone(),
            format!("Invalid keyId '{spaced}'"),
        ),
        (
            "a name carrying a dot, which the pattern excludes".to_string(),
            dotted.clone(),
            format!("Invalid keyId '{dotted}'"),
        ),
        (
            "an alias ARN whose name no alias could carry".to_string(),
            alias_arn(REGION, &past_the_longest),
            format!("Invalid keyId '{}'", alias_arn(REGION, &past_the_longest)),
        ),
        (
            "an alias ARN whose name an alias could carry".to_string(),
            alias_arn(REGION, &format!("{ALIAS_PREFIX}absent")),
            format!(
                "Alias {} is not found.",
                alias_arn(REGION, &format!("{ALIAS_PREFIX}absent"))
            ),
        ),
    ];

    for (case, identifier, expected) in rows {
        for (operation, request) in resolvers(&identifier) {
            let case = format!("{case}, resolved by {operation}");
            let (status, payload) = call(&router, REGION, operation, &request).await;
            assert_eq!(
                (status, error_code(&payload).as_str()),
                (400, "NotFoundException"),
                "case {case}: expected HTTP 400 NotFoundException, got {status} with {payload}"
            );
            assert_eq!(
                error_message(&payload),
                expected,
                "case {case}: expected {expected:?}, got {payload}"
            );
        }
    }

    // An identifier carrying a character outside ASCII is refused by the class the front
    // door holds a key identifier to, before any lookup: a constraint refusal naming the
    // member, not a report about what the value names.
    let refused_by_the_class = format!(
        "1 validation error detected: Value '{accented}' at 'keyId' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: ^\\p{{ASCII}}+$"
    );
    for (operation, request) in resolvers(&accented) {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case a name carrying an accent, resolved by {operation}: expected the class's own \
             refusal, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            refused_by_the_class,
            "case a name carrying an accent, resolved by {operation}: expected \
             {refused_by_the_class:?}, got {payload}"
        );
    }
}

/// The refusal is about what the VALUE can name and not about the operation: an alias a
/// caller really created resolves to its key through every one of the same operations, and
/// the identifier that is refused is still refused beside it.
#[tokio::test]
async fn an_alias_that_exists_still_resolves() {
    let router = router();
    let key_id = text(
        "setup",
        &create_key(&router, &json!({"Description": "aliased"})).await,
        "KeyId",
    );
    let alias = format!("{ALIAS_PREFIX}resolves");
    create_alias(&router, "setup", &alias, &key_id).await;

    let described = ok(&router, "DescribeKey", &json!({"KeyId": alias})).await;
    assert_eq!(
        described["KeyMetadata"]["KeyId"],
        json!(key_id),
        "case an alias that exists: expected the key it targets, got {described}"
    );

    // And the over-long identifier is refused at the same endpoint, so the row above is
    // not a key the endpoint simply could not reach.
    let over_long = alias_of_length(MAX_ALIAS_NAME + 1);
    let (status, code) = failure(&router, "DescribeKey", &json!({"KeyId": over_long})).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "NotFoundException"),
        "case the over-long identifier beside it: expected HTTP 400 NotFoundException, got \
         {status} {code}"
    );
}
