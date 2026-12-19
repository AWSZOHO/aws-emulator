// SPDX-License-Identifier: CC0-1.0

//! A JOSE header this service requires that is there holding nothing but blank space
//! names nothing, so it is reported as the MISSING header — the same answer an absent one
//! gets — and that holds for EVERY header the read requires, not only the key id.
//!
//! The distinction the two header refusals draw is what a caller acts on: "missing" says
//! the header names nothing, so put a value in it; "invalid" says it names something this
//! service cannot use, so correct the value. A projected-token volume that produced an
//! empty `alg` names no algorithm, exactly as one carrying no `alg` member names none, so
//! it is the first answer and not the second.
//!
//! The rows span what the rule generalises over: which required header is blank (`alg` and
//! `kid`, the two the read requires), and the forms blank space takes (the empty string,
//! ASCII spaces, other ASCII whitespace, and non-ASCII space characters, since the
//! blankness test is Unicode-aware). The contrast rows pin the other side of the rule — a
//! header that really does name something unusable stays the INVALID header — and both are
//! driven through `parse_service_account_token` and over the real request path.

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    encode_jwt_segment, parse_service_account_token, TokenMalformation, ALGORITHM_HEADER,
    KEY_ID_HEADER, TOKEN_SIGNING_ALGORITHM,
};

use crate::assume_role_for_pod_identity::{Harness, SEEDS};

/// The seeded cluster every request here addresses; which cluster it is cannot change any
/// of these answers, since a header that names nothing is refused before any state is read.
const CLUSTER: &str = SEEDS[0].cluster;

/// The headers the read requires: the algorithm the signature was produced with and the
/// key that produced it.
const REQUIRED_HEADERS: &[&str] = &[ALGORITHM_HEADER, KEY_ID_HEADER];

/// The ways a JSON string member can hold nothing but blank space. The non-ASCII rows are
/// space characters Unicode gives the white-space property, which is the property the
/// blankness test reads.
const BLANK_FORMS: &[(&str, &str)] = &[
    ("the empty string", ""),
    ("one space", " "),
    ("several spaces", "   "),
    ("a tab", "\t"),
    ("tabs, a carriage return and a newline", "\t\r\n"),
    ("a no-break space", "\u{a0}"),
    ("an ideographic space", "\u{3000}"),
];

/// A key id in the form a Kubernetes API server derives for every key it signs with: the
/// unpadded base64url of a 32-byte digest.
fn key_id(seed: u8) -> String {
    encode_jwt_segment([seed; 32])
}

/// A token whose JOSE header is `header`, with a well-formed claim set and signature, so
/// the only thing a refusal can be about is the header.
fn token_with_header(header: &serde_json::Value) -> String {
    format!(
        "{}.{}.{}",
        encode_jwt_segment(header.to_string()),
        encode_jwt_segment(
            r#"{"aud":["pods.eks.amazonaws.com"],"sub":"system:serviceaccount:default:my-sa"}"#
        ),
        encode_jwt_segment([11_u8; 32]),
    )
}

/// A header object carrying a value that names something for every required header, except
/// `name`, which carries `value`.
fn header_with(name: &str, value: &str) -> serde_json::Value {
    let mut header = serde_json::Map::new();
    header.insert(
        ALGORITHM_HEADER.to_string(),
        serde_json::json!(TOKEN_SIGNING_ALGORITHM),
    );
    header.insert(KEY_ID_HEADER.to_string(), serde_json::json!(key_id(9)));
    header.insert("typ".to_string(), serde_json::json!("JWT"));
    header.insert(name.to_string(), serde_json::json!(value));
    serde_json::Value::Object(header)
}

#[test]
fn every_required_header_holding_blank_space_is_the_missing_header() {
    for &name in REQUIRED_HEADERS {
        for (form, blank) in BLANK_FORMS {
            let token = token_with_header(&header_with(name, blank));
            let parsed = parse_service_account_token(&token);
            assert_eq!(
                parsed,
                Err(TokenMalformation::MissingHeader(name)),
                "case {name:?} holding {form:?}: a required header that names nothing is \
                 the missing header, got {parsed:?}"
            );
        }
    }
}

/// The other side of the rule: a required header that really NAMES something this service
/// cannot use is the invalid header, and blankness is only about naming nothing — a value
/// with blank space AROUND it still names something, so it is judged as the value it is.
#[test]
fn a_required_header_that_names_something_unusable_stays_the_invalid_header() {
    // A key id one character short of the width every key id in a JWKS has: it names a
    // value, and that value resolves to no key.
    let short_key_id = key_id(9)[1..].to_string();
    let rows: &[(&'static str, &str)] = &[
        (ALGORITHM_HEADER, "HS256"),
        (ALGORITHM_HEADER, "none"),
        // Surrounded by space, so it names a value — one that is not the algorithm.
        (ALGORITHM_HEADER, " RS256 "),
        (KEY_ID_HEADER, "my-signing-key"),
        (KEY_ID_HEADER, short_key_id.as_str()),
    ];
    for &(name, value) in rows {
        let parsed = parse_service_account_token(&token_with_header(&header_with(name, value)));
        assert_eq!(
            parsed,
            Err(TokenMalformation::InvalidHeader(name)),
            "case {name:?} holding {value:?}: a header naming something unusable is the \
             invalid header, got {parsed:?}"
        );
    }

    // And the control: every required header naming something usable parses.
    let expected_key_id = key_id(9);
    let parsed = parse_service_account_token(&token_with_header(&header_with(
        KEY_ID_HEADER,
        &expected_key_id,
    )));
    assert_eq!(
        parsed
            .as_ref()
            .map(|headers| (headers.algorithm.clone(), headers.key_id.clone())),
        Ok((TOKEN_SIGNING_ALGORITHM.to_string(), expected_key_id.clone())),
        "a header naming the algorithm and a key id must parse, got {parsed:?}"
    );
}

/// The same rule over the real request path: each blank required header is answered with
/// the modelled token refusal whose message names THAT header as missing.
#[tokio::test]
async fn a_blank_required_header_is_answered_as_the_missing_header() {
    let harness = Harness::seeded();
    for &name in REQUIRED_HEADERS {
        let expected_message =
            format!("The token included in the request has missing header - {name}.");
        for (form, blank) in BLANK_FORMS {
            let token = token_with_header(&header_with(name, blank));
            let (status, errortype, body) = harness
                .send(CLUSTER, serde_json::json!({ "token": token }))
                .await;
            let parsed: serde_json::Value =
                serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
            let shape = errortype.as_deref().unwrap_or("<no errortype header>");
            assert_eq!(
                (status, shape.split(':').next().unwrap_or(shape)),
                (400, "InvalidTokenException"),
                "case {name:?} holding {form:?}: expected the modelled token refusal, got \
                 {status} {errortype:?} {body}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(expected_message.as_str()),
                "case {name:?} holding {form:?}: the message must name {name:?} as the \
                 missing header, got {body}"
            );
            // `token` is @sensitive: no part of the presented value may come back.
            assert!(
                !body.contains(&token),
                "case {name:?} holding {form:?}: the token value reached the response {body}"
            );
        }
    }
}
