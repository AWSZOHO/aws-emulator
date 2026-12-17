// SPDX-License-Identifier: CC0-1.0

//! RULE: a hosted zone id is DECODED before any zone is looked up under it, so an id that
//! is no hosted zone identifier at all and an identifier that names no zone are two
//! different answers.
//!
//! `CreateReusableDelegationSet` models both (`smithy_query(query="operation",\
//! operation="CreateReusableDelegationSet")`): `InvalidArgument` (HTTP 400) for an id that
//! is not a well-formed Route 53 zone id — the INPUT has to be corrected — and
//! `HostedZoneNotFound` (HTTP 400) for a well-formed id that names nothing, where the zone
//! has to be created or the request abandoned. A client branching on the code takes a
//! different recovery for each, and conditional provisioning keyed on the not-found must
//! not fire for a request that was simply malformed.
//!
//! The rows span what makes an id undecodable: a payload wider than the identifier
//! encoding produces, a character outside the alphabet the ids are drawn from, the wrong
//! case, a missing leading `Z`, and an id with no payload at all — each sent both bare and
//! in the `/hostedzone/`-prefixed spelling a response hands back, since both name the same
//! zone. The other half of the rule is the table beside it: ids that DO decode, from the
//! shortest to the widest the encoding produces, are reported as the zone that was not
//! found, and the id of a zone the account holds is served.
//!
//! The harness comes from the sibling delegation-set and zone suites, so every request
//! goes through the same router and the same refusal wording as everywhere else.

use super::hosted_zone_records::{create_zone_ok, router};
use super::reusable_delegation_sets::{create_set, set_count};
use super::zone_refusal_messages::missing_zone_message;

/// The modelled error for an id that is no hosted zone identifier.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The modelled error for an identifier that names no zone of the account.
const HOSTED_ZONE_NOT_FOUND: &str = "HostedZoneNotFound";

/// The sentence this service refuses an undecodable id with, naming the bare id.
fn invalid_id_message(bare: &str) -> String {
    format!("\"{bare}\" is not a valid hosted zone id. is not a valid encrypted identifier")
}

#[tokio::test]
async fn an_id_that_is_no_hosted_zone_identifier_is_refused_as_an_invalid_argument() {
    let router = router();
    // (case, the bare id)
    let rows = [
        ("a payload four characters wider than the encoding produces", "Z0000000000000000NONE"),
        ("a payload one character wider than the encoding produces", "Z00000000000000000"),
        ("a character outside the alphabet the ids are drawn from", "Z1D633PJN98FT-"),
        ("an identifier in the wrong case", "z1d633pjn98ft9"),
        ("an identifier under another letter", "Q1D633PJN98FT9"),
        ("an identifier with no payload at all", "Z"),
    ];

    for (index, (case, bare)) in rows.iter().enumerate() {
        // `ResourceId` is `@length 0..32`, so the `/hostedzone/`-prefixed spelling is sent
        // for an id short enough to stay inside that field bound — the prefix is twelve
        // characters of it.
        let spellings: Vec<(&str, String)> = match bare.len() + "/hostedzone/".len() <= 32 {
            true => vec![
                ("the bare id", (*bare).to_string()),
                ("the /hostedzone/-prefixed id", format!("/hostedzone/{bare}")),
            ],
            false => vec![("the bare id", (*bare).to_string())],
        };
        for (spelling, requested) in spellings {
            let case = format!("{case} as {spelling}");
            let reply = create_set(
                &router,
                &format!("ref-invalid-{index}-{spelling}"),
                Some(&requested),
            )
            .await;
            assert_eq!(
                (reply.status, reply.error_code()),
                (400, INVALID_ARGUMENT),
                "case {case:?}: expected 400 {INVALID_ARGUMENT}, got {} with body {}",
                reply.status,
                reply.body
            );
            let expected = invalid_id_message(bare);
            let message = reply.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // Nothing was created along the way: every row above was refused.
    let count = set_count(&router).await;
    assert_eq!(
        count, "0",
        "case \"after the refusals\": a refused create must persist nothing, got Count {count:?}"
    );
}

#[tokio::test]
async fn an_identifier_that_names_no_zone_is_reported_as_the_zone_not_being_found() {
    // The other half of the rule: an id the service CAN decode is looked up, and the
    // lookup reports the zone it did not find — in the one sentence this service reports
    // a missing zone with. The rows span the width of the payload, from one character to
    // the widest the encoding produces.
    let router = router();
    let rows = [
        ("the shortest identifier", "ZQ"),
        ("an identifier of the minted width", "Z1D633PJN98FT9"),
        ("an identifier at the widest payload", "Z0000000000000000"),
        ("an identifier of letters only", "ZNOSUCHZONE"),
    ];

    for (index, (case, bare)) in rows.iter().enumerate() {
        let reply = create_set(&router, &format!("ref-missing-{index}"), Some(bare)).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, HOSTED_ZONE_NOT_FOUND),
            "case {case:?}: expected 400 {HOSTED_ZONE_NOT_FOUND}, got {} with body {}",
            reply.status,
            reply.body
        );
        let expected = missing_zone_message(bare);
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_identifier_of_a_zone_the_account_holds_is_served() {
    // The control that bounds both tables: the id of a zone that EXISTS is neither
    // refused as malformed nor reported as missing — it marks that zone's delegation set
    // reusable, which is what the operation is for.
    let router = router();
    let zone = create_zone_ok(&router, "delegation-id.example.com", "ref-delegation-id").await;
    let reply = create_set(&router, "ref-delegation-id-set", Some(&zone)).await;
    assert_eq!(
        reply.status, 201,
        "case \"a zone the account holds\": expected 201, got {} with body {}",
        reply.status, reply.body
    );
    let count = set_count(&router).await;
    assert_eq!(
        count, "1",
        "case \"a zone the account holds\": the set must be held, got Count {count:?}"
    );
}
