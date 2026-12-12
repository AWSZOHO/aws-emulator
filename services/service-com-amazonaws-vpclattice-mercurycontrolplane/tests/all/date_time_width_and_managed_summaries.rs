// SPDX-License-Identifier: CC0-1.0

//! The WIDTH a `date-time` member of this control plane is serialized at, and the
//! `managed` member a service-network summary carries.
//!
//! Every case drives the emulator the way a client does — a restJson1 request through the
//! router that mounts the service — and reads the member out of the answered BODY, so
//! nothing here can pass on a value the test itself supplied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one row:
//!
//! 1. A timestamp member of this service is reported as an ISO-8601 / RFC 3339 UTC instant
//!    carrying exactly three fractional-second digits — `YYYY-MM-DDTHH:MM:SS.sssZ`,
//!    millisecond precision, an instant on the second included — and never at the
//!    resolution the host clock happens to have. Every timestamp member of this model
//!    targets `com.amazonaws.vpclattice#Timestamp`, which carries
//!    `@timestampFormat("date-time")` and whose member docs read "…in ISO-8601 format"
//!    (`smithy_query(query="shape",shape="Timestamp")`), and RFC 3339 leaves the
//!    fractional component's width to the writer, so the width is this service's own and
//!    is asserted on every read that reports an instant: the single-resource reads and the
//!    summaries a listing carries (no create of this service models a timestamp member).
//! 2. `ListServiceNetworks` reports `managed` on EVERY item, `false` for a service network
//!    created through `CreateServiceNetwork` — a network the account asked for itself is
//!    not one the service manages on its behalf. Asserted over networks created with
//!    different bodies, across page sizes, and after an update of another member.

use crate::listeners::{a_service, create_listener};
use crate::rules::{create_rule, fixed_response_rule};
use crate::vpclattice_service_slice::{as_label, Answer, Lattice};

/// How many characters a date-time at millisecond precision takes: `2026-12-11T03:51:14.432Z`.
const MILLISECOND_FORM_LENGTH: usize = 24;

/// Whether `text` is an RFC 3339 UTC instant carrying exactly three fractional-second
/// digits — the form rule 1 states.
///
/// The punctuation is the FIXED part of the template (the `-` separators, the `T`, the
/// `:`s, the `.` and the trailing `Z`); every other position is a digit of the instant,
/// which is state and never asserted here.
fn is_millisecond_date_time(text: &str) -> bool {
    if text.len() != MILLISECOND_FORM_LENGTH {
        return false;
    }
    text.bytes().enumerate().all(|(index, byte)| match index {
        4 | 7 => byte == b'-',
        10 => byte == b'T',
        13 | 16 => byte == b':',
        19 => byte == b'.',
        23 => byte == b'Z',
        _ => byte.is_ascii_digit(),
    })
}

/// Assert that `member` of `object` is reported in the form rule 1 states, and that the
/// text is one an SDK's date-time reader accepts.
fn assert_millisecond_date_time(case: &str, member: &str, object: &serde_json::Value) {
    let value = &object[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} is modelled @timestampFormat(\"date-time\"), so it must \
             be reported as a JSON string, got {value} in {object}"
        )
    });
    assert!(
        is_millisecond_date_time(text),
        "case {case:?}: expected {member} as YYYY-MM-DDTHH:MM:SS.sssZ, got {text:?} in {object}"
    );
    let parsed = ::aws_smithy_types::DateTime::from_str(
        text,
        ::aws_smithy_types::date_time::Format::DateTime,
    );
    assert!(
        parsed.is_ok(),
        "case {case:?}: {member} {text:?} must be a readable RFC 3339 date-time, got {parsed:?}"
    );
}

/// The `items` of a listing, which every list response of this service declares required.
fn items_of(case: &str, answer: &Answer) -> Vec<serde_json::Value> {
    answer.body["items"].as_array().cloned().unwrap_or_else(|| {
        panic!(
            "case {case:?}: the required member items is missing from {}",
            answer.body
        )
    })
}

/// Rule 1, over every read of this service that reports an instant: a create's own answer,
/// the single-resource reads, and the summaries a listing carries. The rows differ along
/// which shape reports the instant, which member carries it, and whether the instant is
/// read out of a response's root or out of a list item.
#[tokio::test]
async fn every_reported_instant_carries_exactly_three_fractional_digits() {
    let lattice = Lattice::new();

    let network = lattice
        .create_service_network(serde_json::json!({ "name": "width-net" }))
        .await;
    assert_eq!(
        network.status, 201,
        "fixture service network: expected 201, got {} / {}",
        network.status, network.body
    );
    let network_id = network.str_field("id");
    let network_arn = network.str_field("arn");

    let (service_id, service_arn) = a_service(&lattice, "width-svc").await;
    let association = lattice.associate(&service_id, &network_id).await;
    assert_eq!(
        association.status, 200,
        "fixture association: expected 200, got {} / {}",
        association.status, association.body
    );
    let association_id = association.str_field("id");

    let listener = create_listener(
        &lattice,
        &service_id,
        serde_json::json!({
            "name": "width-listener",
            "protocol": "HTTP",
            "defaultAction": { "fixedResponse": { "statusCode": 404 } },
        }),
    )
    .await;
    assert_eq!(
        listener.status, 201,
        "fixture listener: expected 201, got {} / {}",
        listener.status, listener.body
    );
    let listener_id = listener.str_field("id");

    let rule = create_rule(
        &lattice,
        &service_id,
        &listener_id,
        fixed_response_rule("width-rule", 10),
    )
    .await;
    assert_eq!(
        rule.status, 201,
        "fixture rule: expected 201, got {} / {}",
        rule.status, rule.body
    );
    let rule_id = rule.str_field("id");

    // (case, path, the timestamp members that read's shape declares)
    let reads: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "GetServiceNetwork by the bare id",
            format!("/servicenetworks/{network_id}"),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "GetServiceNetwork by the ARN",
            format!("/servicenetworks/{}", as_label(&network_arn)),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "GetService by the bare id",
            format!("/services/{service_id}"),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "GetService by the ARN",
            format!("/services/{}", as_label(&service_arn)),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "GetServiceNetworkServiceAssociation",
            format!("/servicenetworkserviceassociations/{association_id}"),
            vec!["createdAt"],
        ),
        (
            "GetListener",
            format!("/services/{service_id}/listeners/{listener_id}"),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "GetRule",
            format!("/services/{service_id}/listeners/{listener_id}/rules/{rule_id}"),
            vec!["createdAt", "lastUpdatedAt"],
        ),
    ];

    for (case, path, members) in reads {
        let read = lattice.call("GET", &path, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200, got {} / {}",
            read.status, read.body
        );
        for member in members {
            assert_millisecond_date_time(case, member, &read.body);
        }
    }

    // The same rule inside a listing: a summary's instants are serialized by the same
    // seam, so every item of every listing that carries one is asserted too. (`ListListeners`
    // is still a 501, so it reports nothing to assert on.)
    let listings: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "ListServiceNetworks",
            "/servicenetworks".to_string(),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "ListServices",
            "/services".to_string(),
            vec!["createdAt", "lastUpdatedAt"],
        ),
        (
            "ListServiceNetworkServiceAssociations",
            format!("/servicenetworkserviceassociations?serviceNetworkIdentifier={network_id}"),
            vec!["createdAt"],
        ),
        (
            "ListRules",
            format!("/services/{service_id}/listeners/{listener_id}/rules"),
            vec!["createdAt", "lastUpdatedAt"],
        ),
    ];

    for (case, path, members) in listings {
        let listed = lattice.call("GET", &path, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200, got {} / {}",
            listed.status, listed.body
        );
        let items = items_of(case, &listed);
        assert!(
            !items.is_empty(),
            "case {case:?}: the created resources must be listed, got {}",
            listed.body
        );
        for item in &items {
            for member in &members {
                assert_millisecond_date_time(case, member, item);
            }
        }
    }
}

/// Rule 2, over a table of service networks created with different bodies, read back at
/// several page sizes: `managed` is present on every summary and is `false` for a network
/// the caller created, whatever else the create asked for and however the listing is paged.
#[tokio::test]
async fn every_listed_service_network_reports_managed_false_for_a_network_the_caller_created() {
    let lattice = Lattice::new();

    // (case, create body) — the rows differ along what else the create named, which is
    // what the rule generalises over: nothing about `managed` depends on it.
    let cases: Vec<(&str, serde_json::Value)> = vec![
        ("the name alone", serde_json::json!({ "name": "managed-plain" })),
        (
            "an AWS_IAM network with sharing enabled",
            serde_json::json!({
                "name": "managed-iam-shared",
                "authType": "AWS_IAM",
                "sharingConfig": { "enabled": true },
            }),
        ),
        (
            "a NONE network with sharing disabled and tags",
            serde_json::json!({
                "name": "managed-none-unshared",
                "authType": "NONE",
                "sharingConfig": { "enabled": false },
                "tags": { "team": "platform" },
            }),
        ),
        (
            "a network created under a clientToken",
            serde_json::json!({ "name": "managed-token", "clientToken": "managed-token-1" }),
        ),
    ];

    let mut created: Vec<(&str, String)> = Vec::new();
    for (case, body) in cases {
        let answer = lattice.create_service_network(body).await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected 201, got {} / {}",
            answer.status, answer.body
        );
        created.push((case, answer.str_field("id")));
    }

    // An update of another member must not disturb the stored flag either.
    let updated = lattice
        .call(
            "PATCH",
            &format!("/servicenetworks/{}", created[0].1),
            Some(serde_json::json!({ "authType": "AWS_IAM" })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "the fixture update expected 200, got {} / {}",
        updated.status, updated.body
    );

    // Every page size from one item per page up to more than were created, plus the
    // service's own default page when the request names none.
    for page_size in [None, Some(1), Some(2), Some(100)] {
        let case = format!("maxResults={page_size:?}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One page per persisted network is the worst case; the bound turns a broken token
        // round-trip into a failure instead of a hang.
        for _ in 0..16 {
            let mut query: Vec<String> = Vec::new();
            if let Some(max) = page_size {
                query.push(format!("maxResults={max}"));
            }
            if let Some(next) = &token {
                query.push(format!("nextToken={next}"));
            }
            let path = if query.is_empty() {
                "/servicenetworks".to_string()
            } else {
                format!("/servicenetworks?{}", query.join("&"))
            };
            let listed = lattice.call("GET", &path, None).await;
            assert_eq!(
                listed.status, 200,
                "case {case:?}: expected 200, got {} / {}",
                listed.status, listed.body
            );
            for item in items_of(&case, &listed) {
                let id = item["id"].as_str().unwrap_or_default().to_string();
                assert_eq!(
                    item["managed"].as_bool(),
                    Some(false),
                    "case {case:?}: expected managed=false on the summary of {id:?}, got {item}"
                );
                seen.push(id);
            }
            match listed.body["nextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        for (row, id) in &created {
            assert!(
                seen.contains(id),
                "case {case:?}: the network created for {row:?} ({id}) must be listed, got \
                 {seen:?}"
            );
        }
    }
}
