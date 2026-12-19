// SPDX-License-Identifier: CC0-1.0

//! WHICH values an `If-Match` header carries a VERSION TOKEN in, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: a conditional call READS a version token out of `If-Match` whenever the header is
//! written the way CloudFront writes an entity version token — the namespace letter every token
//! of that mint carries over a body of the identifier alphabet (decimal digits and uppercase
//! ASCII) — at EITHER of the widths CloudFront issues one at, 13 and 14 characters: the width
//! this emulator's own mint writes is one width CloudFront writes a token in rather than the
//! only one, so the width inside that set is nothing a header may be refused on. Such a header
//! therefore leaves the answer to the resource and then to the comparison — the resource
//! reported ABSENT when the identifier resolves to nothing, a failed PRECONDITION (HTTP 412)
//! when the token is not the version the record stands at, and the update when it is — while
//! only a value written in NO token form at all is "the If-Match version is missing or not
//! valid" (HTTP 400, `InvalidIfMatchVersion`), which states that no version of any resource
//! could have been written the way the header was.
//!
//! Which is what a caller needs the refusals to tell apart: an `ETag` read off CloudFront and
//! sent back for a resource that is gone has to be answered on the RESOURCE (404 — reconcile
//! and stop polling), not on the header (400 — "this header can never be a version"), or the
//! caller re-reads a version of something that no longer exists.
//!
//! The rows differ along what the rule generalises over: the width of the token's body (both
//! issued widths, and one character outside the set at each end), its composition (letters and
//! digits mixed, digits alone), its case, the entity-tag forms the header travels in (bare,
//! quoted, weak), and values of no token form at all (empty, a bare word, a separator, the `*`
//! HTTP uses for "any version") — crossed with the routes that share this one reading of the
//! header: an Anycast static IP list update and a public key delete, over two mints and two
//! methods.
//!
//! The wire harness is [`crate::distribution_lifecycle`]'s, the create and read
//! [`crate::anycast_ip_list_lifecycle`]'s and the update writer
//! [`crate::anycast_ip_list_update`]'s, reused rather than copied. WHEN the header is read
//! relative to the lookup is [`crate::if_match_form_precedes_the_lookup`]'s rule; this suite is
//! about WHICH values are read at all.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ANYCAST_IP_LIST_NOT_FOUND_MESSAGE, INVALID_IF_MATCH_VERSION_MESSAGE, IP_ADDRESS_TYPE_IPV4,
    IP_ADDRESS_TYPE_IPV6, PRECONDITION_FAILED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::anycast_ip_list_entity_identifier_resolution::stated;
use crate::anycast_ip_list_lifecycle::{create_anycast_ip_list, get_anycast_ip_list, Create};
use crate::anycast_ip_list_update::update_anycast_ip_list;
use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};

/// A token written at the width this service's own mint writes one at: the namespace letter
/// over a body of 13 characters of the identifier alphabet.
const MINT_WIDTH_TOKEN: &str = "E3D5RQSWXHGLZN";

/// A token written at the narrower width CloudFront equally issues one at: the namespace letter
/// over a body of 12 characters, 13 in all.
const NARROW_TOKEN: &str = "E2QWRUHAPOMQZ";

/// A value one character narrower than the narrowest width a token is issued at, so no version
/// of anything was ever written this way.
const TOO_NARROW: &str = "E2QWRUHAPOMQ";

/// An Anycast static IP list `Id` written in the namespace-labelled form this kind is minted
/// in that no create in this suite handed out, so the lookup resolves to nothing.
const NEVER_ISSUED_LIST_ID: &str = "ipl-5b2e9c7a1f3d4086";

/// A public key `Id` written under that kind's own namespace letter over a body of the issued
/// width that no create in this suite handed out — the second mint this suite drives the same
/// header reading through.
const NEVER_ISSUED_PUBLIC_KEY_ID: &str = "K2JCJMDEHXQW5F";

/// The name the one list that really exists is created under.
const LIVE_LIST_NAME: &str = "ifmatchtokenwidth";

/// Every `If-Match` this service reads a version token out of: `(case, value)`.
///
/// The rows vary the width inside the issued set, the composition of the body, and the
/// entity-tag forms the value travels in on the wire (HTTP quotes an entity tag and may mark it
/// weak; CloudFront's own `ETag` header reports it bare), none of which changes what the value
/// NAMES.
fn readable_tokens() -> Vec<(&'static str, String)> {
    vec![
        (
            "the width this service mints a token at",
            MINT_WIDTH_TOKEN.to_string(),
        ),
        (
            "the narrower width CloudFront writes one at",
            NARROW_TOKEN.to_string(),
        ),
        (
            "the narrower width over a body of digits alone",
            "E0123456789AB".to_string(),
        ),
        (
            "a quoted entity tag at the narrower width",
            format!("\"{NARROW_TOKEN}\""),
        ),
        (
            "a weak entity tag at the narrower width",
            format!("W/\"{NARROW_TOKEN}\""),
        ),
    ]
}

/// Every `If-Match` that carries no version token at all: `(case, value)`.
///
/// A header this service strips before reading — the quotes of an entity tag, the
/// weak-comparison prefix — is stripped here too, so what is left is still no token: the rows
/// are the alphabet, the case, the separator and the widths OUTSIDE the issued set, one
/// character past each end of it.
fn unreadable_headers() -> Vec<(&'static str, String)> {
    vec![
        ("an empty header", String::new()),
        ("a bare word", "not-a-version".to_string()),
        (
            "a body one character narrower than the narrowest issued width",
            TOO_NARROW.to_string(),
        ),
        (
            "a body one character wider than the widest issued width",
            format!("{MINT_WIDTH_TOKEN}0"),
        ),
        (
            "the token alphabet in lower case",
            NARROW_TOKEN.to_lowercase(),
        ),
        (
            "a token carrying a separator",
            "E2QWRU-APOMQZ".to_string(),
        ),
        ("the any-version form", "*".to_string()),
        (
            "a quoted bare word",
            "\"not-a-version\"".to_string(),
        ),
    ]
}

/// `DELETE /2020-05-31/public-key/{Id}` under `if_match` — the second route this suite drives
/// the one header reading through.
async fn delete_public_key(router: &MultiServiceRouter, id: &str, if_match: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/public-key/{id}"),
        None,
        Some(if_match),
    )
    .await
}

/// Create the one list the comparison is asserted against and report `(Id, ETag)`.
async fn live_list(router: &MultiServiceRouter) -> (String, String) {
    let create = Create {
        case: "the list a readable token is compared against",
        name: LIVE_LIST_NAME.to_string(),
        ip_count: 3,
        ip_address_type: Some(IP_ADDRESS_TYPE_IPV4),
        ipam_cidr_configs: Vec::new(),
        tags: Vec::new(),
    };
    let answer = create_anycast_ip_list(router, &create.xml()).await;
    assert_eq!(
        answer.status, 202,
        "case {}: expected HTTP 202 from the create, got {} ({})",
        create.case, answer.status, answer.raw
    );
    (
        answer.root().text_at("Id").unwrap_or_default().to_string(),
        answer.header("etag").to_string(),
    )
}

/// RULE: a value written as a version token at EITHER issued width is read as one, so the
/// answer comes from the identifier — the resource reported absent under its own kind's
/// not-found code — rather than from the header.
#[tokio::test]
async fn a_token_of_either_issued_width_leaves_the_answer_to_the_resource() {
    let router = emulator();

    for (case, token) in readable_tokens() {
        let answer =
            update_anycast_ip_list(&router, NEVER_ISSUED_LIST_ID, Some(&token), None, None).await;
        assert_eq!(
            stated(&answer),
            (
                404,
                "EntityNotFound".to_string(),
                ANYCAST_IP_LIST_NOT_FOUND_MESSAGE.to_string()
            ),
            "case the Anycast static IP list update under {case} ({token:?}): expected the \
             absent list, got {:?} in {}",
            stated(&answer),
            answer.raw
        );

        let answer = delete_public_key(&router, NEVER_ISSUED_PUBLIC_KEY_ID, &token).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (404, "NoSuchPublicKey"),
            "case the public key delete under {case} ({token:?}): expected the absent public \
             key, got ({}, {:?}) in {}",
            answer.status,
            answer.error_code(),
            answer.raw
        );
    }
}

/// RULE, the other side: a value written in no token form at all — outside the alphabet, in the
/// wrong case, around a separator, or at a width no token is issued at — is the version that is
/// "missing or not valid", on every route that reads the header.
#[tokio::test]
async fn a_value_of_no_token_form_is_the_missing_or_invalid_version() {
    let router = emulator();
    let expected = (
        400,
        "InvalidIfMatchVersion".to_string(),
        INVALID_IF_MATCH_VERSION_MESSAGE.to_string(),
    );

    for (case, header) in unreadable_headers() {
        let answer =
            update_anycast_ip_list(&router, NEVER_ISSUED_LIST_ID, Some(&header), None, None).await;
        assert_eq!(
            stated(&answer),
            expected,
            "case the Anycast static IP list update under {case} ({header:?}): expected \
             {expected:?}, got {:?} in {}",
            stated(&answer),
            answer.raw
        );

        let answer = delete_public_key(&router, NEVER_ISSUED_PUBLIC_KEY_ID, &header).await;
        assert_eq!(
            stated(&answer),
            expected,
            "case the public key delete under {case} ({header:?}): expected {expected:?}, got \
             {:?} in {}",
            stated(&answer),
            answer.raw
        );
    }
}

/// RULE, for a resource that EXISTS: a token of either issued width reaches the COMPARISON
/// against the version the record stands at — a failed precondition while it is not that
/// version, and the update once it is, which the read reports from the record it wrote.
#[tokio::test]
async fn for_a_list_that_exists_a_readable_token_reaches_the_comparison() {
    let router = emulator();
    let (id, etag) = live_list(&router).await;

    for (case, token) in readable_tokens() {
        assert_ne!(
            token, etag,
            "case {case}: the row must not be the current version, or it would land the update"
        );
        let answer =
            update_anycast_ip_list(&router, &id, Some(&token), Some(IP_ADDRESS_TYPE_IPV6), None)
                .await;
        assert_eq!(
            stated(&answer),
            (
                412,
                "PreconditionFailed".to_string(),
                PRECONDITION_FAILED_MESSAGE.to_string()
            ),
            "case {case} ({token:?}) against the list that exists: expected the failed \
             precondition, got {:?} in {}",
            stated(&answer),
            answer.raw
        );
    }

    // Every refusal above left the record alone: the type it was created with, at the version
    // its create minted.
    let read = get_anycast_ip_list(&router, &id).await;
    assert_eq!(
        read.root().text_at("IpAddressType"),
        Some(IP_ADDRESS_TYPE_IPV4),
        "case after the refusals: the list must still run under the type it was created with, \
         got {}",
        read.raw
    );
    assert_eq!(
        read.header("etag"),
        etag,
        "case after the refusals: a refused update must spend no version token, got {}",
        read.raw
    );

    // And the version the record DOES stand at lands the update, which the read reports back.
    let landed =
        update_anycast_ip_list(&router, &id, Some(&etag), Some(IP_ADDRESS_TYPE_IPV6), None).await;
    assert_eq!(
        landed.status, 200,
        "case the current version: expected HTTP 200, got {} ({})",
        landed.status, landed.raw
    );
    let read = get_anycast_ip_list(&router, &id).await;
    assert_eq!(
        read.root().text_at("IpAddressType"),
        Some(IP_ADDRESS_TYPE_IPV6),
        "case the current version: expected the type the update submitted, got {}",
        read.raw
    );
    assert_ne!(
        read.header("etag"),
        etag,
        "case the current version: the update that landed must mint a fresh version, got {}",
        read.raw
    );
}
