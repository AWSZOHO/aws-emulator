// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the EDGES of a caller-supplied API key value.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. [`Gateway`] and friends are this crate's one wire-test
//! harness, reused from the sibling `api_key_lifecycle` and `api_key_import` suites.
//!
//! The RULE under test, asserted over a SET of inputs rather than one recorded call: a key
//! value is what a client presents verbatim in `x-api-key`, so one that OPENS or CLOSES with
//! a space is refused by `CreateApiKey` with the modelled 400 `BadRequestException` stating
//! [`PADDING_SPACE`], while a value carrying a space anywhere inside it is accepted and
//! stored verbatim, and so is the value at each end of the published length range.
//!
//! The rows differ along WHERE the space sits (leading, trailing, both, inside, none) and
//! along the value's LENGTH (at each published bound). The second test pins the one other
//! way a caller-supplied value reaches this service, a row of an `ImportApiKeys` payload:
//! every cell of that payload is read with its surrounding whitespace trimmed off, so a
//! padded cell imports the value INSIDE it rather than a key no client could present.

use serde_json::{json, Value};

use crate::api_key_import::import;
use crate::rest_api_lifecycle::{assert_failure, page_items, Answer, Gateway};

/// AWS's sentence for a caller-supplied value that opens or closes with a space: entirely
/// fixed text, with nothing of the request in it — the value is a secret and is never quoted
/// back. Written out here rather than imported from the handler's own constant ON PURPOSE,
/// as the sibling value-range suites do: a refusal test that reads the sentence from the
/// code it is testing cannot fail.
const PADDING_SPACE: &str = "Invalid API Key value specified. Must not have leading or trailing space.";

/// The error code every refusal in this suite carries.
const BAD_REQUEST: &str = "BadRequestException";

/// AWS's published length range for a caller-supplied API key value, as the sibling
/// `api_key_lifecycle` suite documents it.
const MIN_VALUE_CHARS: usize = 20;

/// The upper end of that range; see [`MIN_VALUE_CHARS`].
const MAX_VALUE_CHARS: usize = 128;

/// `CreateApiKey` with `value` as the supplied key value.
async fn create_with_value(gateway: &Gateway, value: &str) -> Answer {
    gateway
        .call("POST", "/apikeys", Some(json!({ "value": value })))
        .await
}

/// Every key value the account holds, as `GetApiKeys` reports them.
async fn stored_values(gateway: &Gateway, case: &str) -> Vec<String> {
    let answer = gateway
        .call("GET", "/apikeys?includeValues=true", None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetApiKeys to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    page_items(&answer.body, case)
        .iter()
        .map(|item| item["value"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn a_key_value_may_not_open_or_close_with_a_space() {
    let gateway = Gateway::new();

    // Rows differ along WHERE the space sits and how long the value is: a padding space at
    // each end and at both, a space inside the value, no space at all, and each published
    // length bound carrying a trailing space. `true` is the accepted row.
    let inner = format!("{}a b{}", "i".repeat(8), "i".repeat(9));
    let at_the_lower_bound = format!("{} ", "l".repeat(MIN_VALUE_CHARS - 1));
    let at_the_upper_bound = format!("{} ", "u".repeat(MAX_VALUE_CHARS - 1));
    let rows: Vec<(&str, String, bool)> = vec![
        ("no space at all", "n".repeat(MIN_VALUE_CHARS), true),
        ("a space inside the value", inner.clone(), true),
        (
            "a leading space",
            format!(" {}", "a".repeat(MIN_VALUE_CHARS - 1)),
            false,
        ),
        (
            "a trailing space",
            format!("{} ", "b".repeat(MIN_VALUE_CHARS - 1)),
            false,
        ),
        (
            "a space at both ends",
            format!(" {} ", "c".repeat(MIN_VALUE_CHARS - 2)),
            false,
        ),
        (
            "a trailing space at the lower length bound",
            at_the_lower_bound.clone(),
            false,
        ),
        (
            "a trailing space at the upper length bound",
            at_the_upper_bound.clone(),
            false,
        ),
    ];

    for (case, value, accepted) in &rows {
        let answer = create_with_value(&gateway, value).await;
        if *accepted {
            assert_eq!(
                answer.status, 201,
                "case {case:?}: expected 201, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body["value"].as_str(),
                Some(value.as_str()),
                "case {case:?}: expected the supplied value back verbatim, got {:?}",
                answer.body["value"]
            );
            continue;
        }
        assert_failure(&answer, 400, BAD_REQUEST, case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(PADDING_SPACE),
            "case {case:?}: expected the padding-space sentence, got {:?}",
            answer.body
        );
    }

    // No refused value was stored: the refusal happens before the key is written.
    let stored = stored_values(&gateway, "after the refusals").await;
    for (case, value, accepted) in &rows {
        assert_eq!(
            stored.contains(value),
            *accepted,
            "case {case:?}: expected stored={accepted}, got {stored:?}"
        );
    }

    // A value at the upper length bound WITHOUT a padding space is accepted, so the refusals
    // above are the space and not the length.
    let longest = "z".repeat(MAX_VALUE_CHARS);
    let answer = create_with_value(&gateway, &longest).await;
    assert_eq!(
        answer.status, 201,
        "case a value at the upper length bound: expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["value"].as_str(),
        Some(longest.as_str()),
        "case a value at the upper length bound: expected the supplied value back"
    );
}

#[tokio::test]
async fn an_imported_rows_value_is_read_without_the_whitespace_around_it() {
    let gateway = Gateway::new();

    // The one other way a caller-supplied value reaches this service. Every cell of an API
    // key file is read with its surrounding whitespace trimmed off, so the padded cell
    // imports the value inside it — which is a value a client can present — and the row
    // beside it in the same payload is committed as it stands.
    let carried = "q".repeat(MIN_VALUE_CHARS);
    let padded = "p".repeat(MIN_VALUE_CHARS);
    let document = format!("key,name\n{carried},carried\n\" {padded} \",padded\n");
    let answer = import(&gateway, &document, true).await;
    assert_eq!(
        answer.status, 201,
        "case a payload whose cell is padded: expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    let warnings: Vec<String> = match &answer.body["warnings"] {
        Value::Array(warnings) => warnings
            .iter()
            .map(|warning| warning.as_str().unwrap_or_default().to_owned())
            .collect(),
        _ => Vec::new(),
    };
    assert!(
        warnings.is_empty(),
        "case a payload whose cell is padded: expected no warning, got {warnings:?}"
    );

    let stored = stored_values(&gateway, "the imported payload").await;
    for value in [&carried, &padded] {
        assert!(
            stored.contains(value),
            "case the row carrying {value:?}: expected it to be committed, got {stored:?}"
        );
    }
    assert!(
        !stored.iter().any(|value| value.ends_with(' ') || value.starts_with(' ')),
        "case the imported payload: expected no stored value to carry a padding space, got \
         {stored:?}"
    );
    assert_eq!(
        answer.body["ids"].as_array().map(Vec::len),
        Some(2),
        "case the imported payload: expected one id per row, got {:?}",
        answer.body["ids"]
    );
}
