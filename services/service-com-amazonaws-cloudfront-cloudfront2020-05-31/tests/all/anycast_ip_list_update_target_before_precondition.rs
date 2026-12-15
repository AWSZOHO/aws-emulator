// SPDX-License-Identifier: CC0-1.0

//! WHEN `UpdateAnycastIpList` reads its `If-Match` header, relative to the list the path
//! addresses, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: `UpdateAnycastIpList` resolves its TARGET before it judges the PRECONDITION and
//! before it reads the body — a precondition states which version the addressed list stands at,
//! and a list that does not exist stands at none — so an `Id` written in a form an identifier of
//! this kind could have been issued in that no stored list answers to is the list reported
//! ABSENT (HTTP 404, `EntityNotFound`, this resource's fixed not-found sentence) under every
//! header that CAN name a version and every body the update can submit. What comes AHEAD of the
//! lookup is the FORM of the header, which is a fact of the request alone: no version of any
//! list could make a value that is no version token valid, so such a header is "the If-Match
//! version is missing or not valid" (HTTP 400, `InvalidIfMatchVersion`) whatever the store holds
//! for that identifier. For a list that EXISTS the same two answers hold and the comparison
//! follows: a well-formed token that is not the stored one is a failed precondition (HTTP 412),
//! and the stored one lands the update.
//!
//! Which is what a caller needs the refusals to tell apart: a 404 says "this list is gone,
//! reconcile and stop polling", while the 400 says "this header can never be a version — send
//! the ETag you read".
//!
//! The rows differ along what the rule generalises over: the identifier (the namespace-labelled
//! form this kind is minted in, a label of another width, and the entity-identifier alphabet at
//! two widths — none of them ever issued), crossed with every shape an `If-Match` takes on the
//! wire (empty, a bare word, the token alphabet in lower case, a token too short, one too long,
//! a quoted and a weak value, the `*` HTTP uses for "any version", a value carrying a separator,
//! a well-formed token this service never minted, and the CURRENT token of a list that really
//! exists), crossed with the bodies the update can submit (an address type it could apply, no
//! members at all, and an IPAM CIDR range nothing can parse).
//!
//! The wire harness is [`crate::distribution_lifecycle`]'s, the create and read
//! [`crate::anycast_ip_list_lifecycle`]'s and the update writer
//! [`crate::anycast_ip_list_update`]'s, reused rather than copied. The ordering the two routes
//! beside this one keep is [`crate::if_match_form_precedes_the_lookup`].

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ANYCAST_IP_LIST_NOT_FOUND_MESSAGE, INVALID_IF_MATCH_VERSION_MESSAGE, IP_ADDRESS_TYPE_IPV4,
    IP_ADDRESS_TYPE_IPV6, PRECONDITION_FAILED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::anycast_ip_list_entity_identifier_resolution::stated;
use crate::anycast_ip_list_lifecycle::{create_anycast_ip_list, get_anycast_ip_list, Create};
use crate::anycast_ip_list_update::update_anycast_ip_list;
use crate::distribution_lifecycle::emulator;

/// The name the one list that really exists is created under, so a refusal below can never be
/// the store simply being empty.
const LIVE_LIST_NAME: &str = "targetbeforeprecondition";

/// A version token of the shape this service writes one in (`E` followed by 13 characters of
/// the identifier alphabet) that no list was ever issued.
const UNHELD_VERSION_TOKEN: &str = "E1PDK09ESLDGHD";

/// An IPAM CIDR configuration no update could apply: no octet of an IPv4 address reaches 300,
/// so a row submitting it would be refused on its BODY if the body were read before the lookup.
const UNPARSEABLE_RANGE: [(&str, &str); 1] = [(
    "300.1.1.0/24",
    "arn:aws:ec2::000000000000:ipam-pool/ipam-pool-unparseable",
)];

/// Identifiers this route CAN read that no create in this suite handed out: `(case, value)`.
///
/// `UpdateAnycastIpList$Id` is a plain `string` `@httpLabel` the model constrains no further
/// (`smithy_query(query="operation",operation="UpdateAnycastIpList")` — no `@pattern`, no
/// `@length`), so the rows vary the two things that leaves open, the label and the width.
fn never_issued_ids() -> [(&'static str, &'static str); 4] {
    [
        (
            "the namespace-labelled form this kind is minted in",
            "ipl-7f3c1a9b2d4e6f80",
        ),
        (
            "a namespace label over a body of another width",
            "ipl-0123456789ab",
        ),
        (
            "the entity-identifier alphabet, letters and digits mixed",
            "IAL1A2B3C4D5E6",
        ),
        ("the entity-identifier alphabet, one digit wide", "7"),
    ]
}

/// Every shape an `If-Match` takes on the wire, with what each is for a list that EXISTS:
/// `(case, value, status, code, message)`.
///
/// The first nine carry no version token at all — a header this service strips before reading
/// (a quoted entity tag, the weak-comparison prefix) is stripped here too, so what is left is
/// still no token — the tenth is a well-formed token nothing holds, and the eleventh is filled
/// in by the caller with the current token of the list under test.
fn if_match_forms(current: &str) -> Vec<(&'static str, String, u16, &'static str, &'static str)> {
    let mut rows: Vec<(&'static str, String, u16, &'static str, &'static str)> = [
        ("an empty header", String::new()),
        ("a bare word", "not-a-version".to_string()),
        (
            "the token alphabet in lower case",
            UNHELD_VERSION_TOKEN.to_lowercase(),
        ),
        ("a token too short", "E123".to_string()),
        (
            "a token one character too long",
            format!("{UNHELD_VERSION_TOKEN}0"),
        ),
        ("a quoted bare word", "\"not-a-version\"".to_string()),
        ("a weak bare word", "W/\"not-a-version\"".to_string()),
        ("the any-version form", "*".to_string()),
        (
            "a token carrying a separator",
            "E1PDK0-9ESLDGHD".to_string(),
        ),
    ]
    .into_iter()
    .map(|(case, value)| {
        (
            case,
            value,
            400,
            "InvalidIfMatchVersion",
            INVALID_IF_MATCH_VERSION_MESSAGE,
        )
    })
    .collect();
    rows.push((
        "a well-formed token never minted",
        UNHELD_VERSION_TOKEN.to_string(),
        412,
        "PreconditionFailed",
        PRECONDITION_FAILED_MESSAGE,
    ));
    rows.push((
        "the current token of the list that exists",
        current.to_string(),
        200,
        "",
        "",
    ));
    rows
}

/// One body the update can submit: `(case, IpAddressType, IpamCidrConfigs)`.
type Body = (
    &'static str,
    Option<&'static str>,
    Option<&'static [(&'static str, &'static str)]>,
);

/// Every body the update can submit.
fn bodies() -> [Body; 3] {
    [
        (
            "an address type it could apply",
            Some(IP_ADDRESS_TYPE_IPV6),
            None,
        ),
        ("no members at all", None, None),
        (
            "an IPAM CIDR range nothing can parse",
            None,
            Some(&UNPARSEABLE_RANGE[..]),
        ),
    ]
}

/// Create the one list every case is asserted beside and report `(Id, ETag)`.
async fn live_list(router: &MultiServiceRouter) -> (String, String) {
    let create = Create {
        case: "the list the ordering is asserted around",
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

/// RULE: an identifier this route can read that no list answers to is the ABSENT list under
/// every header that CAN name a version and whatever the body submits — the target is resolved
/// before the precondition and before the body is read — while a header that is no version
/// token at all is refused on the header itself, ahead of the lookup.
#[tokio::test]
async fn an_identifier_no_list_answers_to_is_absent_under_every_readable_if_match() {
    let router = emulator();
    let (live_id, live_etag) = live_list(&router).await;
    let absent = (
        404,
        "EntityNotFound".to_string(),
        ANYCAST_IP_LIST_NOT_FOUND_MESSAGE.to_string(),
    );
    let unreadable_header = (
        400,
        "InvalidIfMatchVersion".to_string(),
        INVALID_IF_MATCH_VERSION_MESSAGE.to_string(),
    );

    for (id_case, id) in never_issued_ids() {
        for (header_case, if_match, header_status, ..) in if_match_forms(&live_etag) {
            // A header the service can read no version out of is answered on the header; every
            // other form leaves the answer to the identifier, which no list answers to.
            let expected = if header_status == 400 {
                unreadable_header.clone()
            } else {
                absent.clone()
            };
            for (body_case, ip_address_type, ipam_cidr_configs) in bodies() {
                let answer = update_anycast_ip_list(
                    &router,
                    id,
                    Some(&if_match),
                    ip_address_type,
                    ipam_cidr_configs,
                )
                .await;
                assert_eq!(
                    stated(&answer),
                    expected,
                    "case {id_case} ({id:?}) under {header_case} with {body_case}: expected \
                     {expected:?}, got {:?} in {}",
                    stated(&answer),
                    answer.raw
                );
            }
        }
    }

    // None of those calls touched the list that does exist: it stands at the version its
    // create minted, under the address type that create submitted.
    let read = get_anycast_ip_list(&router, &live_id).await;
    assert_eq!(
        read.status, 200,
        "case the live list: expected HTTP 200, got {} ({})",
        read.status, read.raw
    );
    assert_eq!(
        read.header("etag"),
        live_etag,
        "case the live list: a refused call must spend no version token, got {}",
        read.raw
    );
    assert_eq!(
        read.root().text_at("IpAddressType"),
        Some(IP_ADDRESS_TYPE_IPV4),
        "case the live list: it must still run under the type it was created with, got {}",
        read.raw
    );
}

/// RULE, the other half: for a list that EXISTS the header is judged — a value that is no
/// version token at all is "missing or not valid", a well-formed token that is not the stored
/// one is a failed precondition, and the stored one lands the update, which the read reports.
#[tokio::test]
async fn the_header_is_judged_for_a_list_that_exists() {
    let router = emulator();
    let (id, etag) = live_list(&router).await;

    for (case, if_match, status, code, message) in if_match_forms(&etag) {
        if status == 200 {
            // The row that lands is asserted last, after the refusals it must survive.
            continue;
        }
        let answer =
            update_anycast_ip_list(&router, &id, Some(&if_match), Some(IP_ADDRESS_TYPE_IPV6), None)
                .await;
        assert_eq!(
            stated(&answer),
            (status, code.to_string(), message.to_string()),
            "case {case} ({if_match:?}): expected ({status}, {code:?}, {message:?}), got {:?} \
             in {}",
            stated(&answer),
            answer.raw
        );
    }

    // Every refusal above left the record alone: the type it was created with, at the version
    // the create minted.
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

    // And the stored token lands the update, which the read reports from the record it wrote.
    let landed =
        update_anycast_ip_list(&router, &id, Some(&etag), Some(IP_ADDRESS_TYPE_IPV6), None).await;
    assert_eq!(
        landed.status, 200,
        "case the current token: expected HTTP 200, got {} ({})",
        landed.status, landed.raw
    );
    let read = get_anycast_ip_list(&router, &id).await;
    assert_eq!(
        read.root().text_at("IpAddressType"),
        Some(IP_ADDRESS_TYPE_IPV6),
        "case the current token: expected the type the update submitted, got {}",
        read.raw
    );
    assert_ne!(
        read.header("etag"),
        etag,
        "case the current token: the update that landed must mint a fresh version, got {}",
        read.raw
    );
}
