// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE statement of "which records does the region this request was
//! addressed to reach?", driven through both kinds of operation that ask it.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour, and the
//! region a request carries is the one its SigV4 credential scope names, exactly as a client
//! addressing a regional endpoint would.
//!
//! The rule under test: a resource of this service is REGIONAL and carries its region as a
//! segment of the ARN it was minted under, so whether a request reaches a record is decided
//! by comparing that segment with the region the request was signed for, read and normalised
//! in ONE place — whether the operation names the record by its ARN (`GetHypervisor`, through
//! the shared identifier gate) or by a member that is not an ARN at all
//! (`TestHypervisorConfiguration`, whose hypervisor is named by `Host`). Neither kind of
//! operation may answer a record the other kind would not.
//!
//! The table spans the class the rule generalises over: the regions a request can be
//! addressed to crossed with the regions that hold records — a region holding its own
//! records, one on another continent, the region an unnormalisable scope falls back to, and
//! two scopes that are not ARN segments at all (one spelled with a character no segment may
//! carry, one past the length a segment may have), which therefore reach the records of that
//! fallback region and of no other.
//!
//! What each operation ANSWERS when a record is out of reach is pinned per operation by
//! `region_scope_is_an_arn_validation_fault` and `regional_single_resource_scope`; this suite
//! pins that the two kinds of operation make the SAME reachability decision, from the same
//! normalisation, for every region in the table.

use std::collections::BTreeMap;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{DEFAULT_REGION, MAX_ARN_REGION_LENGTH};

use crate::gateway_lifecycle::{
    build_engine, build_router, call_in_region, create_body, gateway_count, hypervisor_count,
    issued_activation_key_for, REGION,
};


/// The region the sibling suites sign for, holding records of its own.
const OWNER: &str = REGION;

/// A region on another continent, holding records of its own, so an out-of-reach row is
/// never about a region that holds nothing.
const NEIGHBOUR: &str = "eu-central-1";

/// The region a credential scope that cannot be an ARN segment falls back to — also seeded,
/// so the rows that fall back to it are rows about records that really exist.
const FALLBACK: &str = DEFAULT_REGION;

/// Every region this suite seeds a gateway and a hypervisor in.
const SEEDED_REGIONS: [&str; 3] = [OWNER, NEIGHBOUR, FALLBACK];

/// The sentence this service states for an ARN whose REGION segment is not this endpoint's,
/// and the one it states for a hypervisor it holds no record of. Written out rather than read
/// off the crate, so what is asserted does not depend on the code under test; the sibling
/// suites that carry a cross-region row assert the same two.
const WRONG_REGION_MESSAGE: &str = "The resource does not belong to the region.";
const HYPERVISOR_NOT_FOUND_MESSAGE: &str = "The hypervisor is not found.";

/// The records one region holds, as that region's own endpoint minted them.
#[derive(Debug, Clone)]
struct Records {
    region: &'static str,
    gateway: String,
    hypervisor: String,
    /// The `Host` that region's hypervisor is configured for — one host per region, so a
    /// host names a configuration in exactly one of them. Inside the modelled
    /// `@length(min: 3, max: 128)` (`smithy_query(query="shape",shape="Host")`).
    host: String,
}

/// One region a request can be addressed to.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    /// The region the request's SigV4 credential scope names.
    signed: String,
    /// The region whose records such a request reaches: the scope's own when it can be an
    /// ARN segment, and the fallback region when it cannot.
    reaches: &'static str,
}

/// The regions a request is addressed to, differing in what that region holds, in how its
/// name stands to the owner's, and in whether the scope can be an ARN segment at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the owner's own endpoint",
            signed: OWNER.to_string(),
            reaches: OWNER,
        },
        Row {
            case: "an endpoint on another continent",
            signed: NEIGHBOUR.to_string(),
            reaches: NEIGHBOUR,
        },
        Row {
            case: "the fallback region's endpoint, asked for by name",
            signed: FALLBACK.to_string(),
            reaches: FALLBACK,
        },
        Row {
            case: "a scope spelled with a character no ARN segment may carry",
            signed: "us_west_2".to_string(),
            reaches: FALLBACK,
        },
        Row {
            case: "a scope one character past the length an ARN segment may have",
            signed: "r".repeat(MAX_ARN_REGION_LENGTH + 1),
            reaches: FALLBACK,
        },
    ]
}

/// What a reply refused with, as the four parts a refusal of this service is made of: the
/// HTTP status, the awsJson error shape, the `ErrorCode` and the sentence. A reply that
/// carries no sentence reports an empty one rather than panicking, so a case that was SERVED
/// where it had to be refused fails on the comparison and not on the reading.
fn refusal_of(reply: &crate::gateway_lifecycle::Reply) -> (u16, Option<&str>, Option<&str>, &str) {
    (
        reply.status,
        reply.code.as_deref(),
        reply.str_at("/ErrorCode"),
        reply
            .str_at("/message")
            .or_else(|| reply.str_at("/Message"))
            .unwrap_or_default(),
    )
}

/// One call that must be SERVED, and its reply.
async fn served(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &serde_json::Value,
) -> crate::gateway_lifecycle::Reply {
    let reply = call_in_region(router, region, operation, body).await;
    assert_eq!(
        reply.status, 200,
        "case {region:?}/{operation}: must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
}

/// One region's records: a gateway the activation handshake of that region leads to, and a
/// hypervisor that region's own import minted, for a host configured nowhere else.
async fn seed_region(
    router: &MultiServiceRouter,
    region: &'static str,
    host: String,
) -> Records {
    let activation_key = issued_activation_key_for(router, region).await;
    let created = served(
        router,
        region,
        "CreateGateway",
        &create_body(&format!("gw-{region}"), &activation_key, &BTreeMap::new()),
    )
    .await;
    let gateway = created.gateway_arn().to_string();

    let imported = served(
        router,
        region,
        "ImportHypervisorConfiguration",
        &json!({ "Name": format!("hv-{region}"), "Host": host }),
    )
    .await;
    let hypervisor = imported
        .str_at("/HypervisorArn")
        .unwrap_or_else(|| panic!("no HypervisorArn in {:?}", imported.body))
        .to_string();

    Records {
        region,
        gateway,
        hypervisor,
        host,
    }
}

/// The records of the region a row's request really reaches.
fn records_of<'a>(seeded: &'a [Records], region: &str) -> &'a Records {
    seeded
        .iter()
        .find(|records| records.region == region)
        .unwrap_or_else(|| panic!("no records seeded in {region}"))
}

/// The rule: one statement of the request's region scope decides which records a request
/// reaches, so an operation that names its hypervisor by `Host` reaches exactly the records
/// an operation that names one by its ARN does — for every region the table addresses, and
/// whether the credential scope is an ARN segment or had to be normalised into one — and
/// nothing is written either way.
#[tokio::test]
async fn one_statement_decides_which_records_a_requests_region_reaches() {
    let engine = build_engine();
    let router = build_router(&engine);

    let mut seeded: Vec<Records> = Vec::new();
    for (index, region) in SEEDED_REGIONS.into_iter().enumerate() {
        seeded.push(seed_region(&router, region, format!("198.51.100.{}", 91 + index)).await);
    }
    let before = (gateway_count(&engine), hypervisor_count(&engine));

    for row in rows() {
        let addressed = records_of(&seeded, row.reaches);
        for records in &seeded {
            let reachable = records.region == row.reaches;
            let label = format!("{}, naming the records of {}", row.case, records.region);

            // The half whose hypervisor is named by a member that is not an ARN: the gateway
            // is the one the addressed region really holds, so the only thing left to decide
            // is whether this endpoint has a configuration for the host.
            let tested = call_in_region(
                &router,
                &row.signed,
                "TestHypervisorConfiguration",
                &json!({ "GatewayArn": addressed.gateway, "Host": records.host }),
            )
            .await;
            // The half whose hypervisor is named by its ARN, through the shared identifier
            // gate.
            let read = call_in_region(
                &router,
                &row.signed,
                "GetHypervisor",
                &json!({ "HypervisorArn": records.hypervisor }),
            )
            .await;

            if reachable {
                assert_eq!(
                    tested.status, 200,
                    "case {label:?}: a host this endpoint holds a configuration for must be \
                     served, got {} {:?}",
                    tested.status, tested.body
                );
                assert_eq!(
                    (read.status, read.str_at("/Hypervisor/HypervisorArn")),
                    (200, Some(records.hypervisor.as_str())),
                    "case {label:?}: the ARN of a record this endpoint reaches must read \
                     back, got {} {:?}",
                    read.status,
                    read.body
                );
            } else {
                assert_eq!(
                    refusal_of(&tested),
                    (
                        400,
                        Some("ResourceNotFoundException"),
                        Some("HypervisorNotFound"),
                        HYPERVISOR_NOT_FOUND_MESSAGE,
                    ),
                    "case {label:?}: a host configured only in a region this request does not \
                     reach must be the missing hypervisor refusal, got {} {:?}",
                    tested.status,
                    tested.body
                );
                assert_eq!(
                    refusal_of(&read),
                    (
                        400,
                        Some("ValidationException"),
                        Some("InvalidResourceARN"),
                        WRONG_REGION_MESSAGE,
                    ),
                    "case {label:?}: an ARN of a region this request does not reach must be \
                     the invalid-resource-ARN refusal, got {} {:?}",
                    read.status,
                    read.body
                );
            }

            // The point of the suite: both kinds of operation made the SAME reachability
            // decision, however the credential scope had to be normalised.
            assert_eq!(
                (tested.status == 200, read.status == 200),
                (reachable, reachable),
                "case {label:?}: the host-named and the ARN-named operation must agree on \
                 whether this request reaches the record, got {} and {}",
                tested.status,
                read.status
            );
        }
    }

    // Neither operation writes: a configuration test reports, and a read reports.
    let after = (gateway_count(&engine), hypervisor_count(&engine));
    assert_eq!(
        after, before,
        "deciding which records a request reaches must write nothing, got {after:?} against \
         {before:?}"
    );
}
