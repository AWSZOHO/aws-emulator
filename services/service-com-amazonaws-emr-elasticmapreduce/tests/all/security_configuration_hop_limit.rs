// SPDX-License-Identifier: CC0-1.0

//! The BOUND a security configuration's instance-metadata hop limit is held to, end to end
//! over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends. What was stored is only ever read back through
//! `DescribeSecurityConfiguration` and `ListSecurityConfigurations`.
//!
//! THE RULE: a NUMBER a security-configuration document sets is held to the band the field
//! publishes for it, and `InstanceMetadataServiceConfiguration.HttpPutResponseHopLimit` is
//! published as "integers from 1 to 64" (`InstanceMetadataOptionsRequest$
//! HttpPutResponseHopLimit`, Amazon EC2 API Reference — the hop limit Amazon EMR sets on a
//! cluster's nodes). A document naming a value past that maximum is refused with HTTP 400
//! `InvalidRequestException`, the `INVALID_SECURITY_CONFIGURATION` discriminator and the
//! clause the document's own judgement states — the rejected value in parentheses and the
//! maximum the field allows — under the one prefix every document-level rejection carries,
//! and NOTHING is stored under the refused name.
//!
//! The rows span the published bound, the values below it, one past it and far past it, so
//! the band is asserted on each side rather than on the one value a recording covers.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_refused, at, Emr};
use crate::refusal_messages::message;
use crate::resource_tags::error_code;

/// The modelled client-input error this operation declares
/// (`smithy_query(query="operation", operation="CreateSecurityConfiguration")`:
/// `InvalidRequestException`, HTTP 400).
const REFUSED_CODE: &str = "InvalidRequestException";

/// The discriminator Amazon EMR publishes for a security configuration it will not store.
const INVALID_SECURITY_CONFIGURATION: &str = "INVALID_SECURITY_CONFIGURATION";

/// The discriminator a read of a name nothing was stored under carries.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFound";

/// The prefix Amazon EMR states every document-level rejection of a security configuration
/// with.
const PREFIX: &str = "Invalid security configuration; ";

/// The largest hop limit the field publishes (see the module docs).
const MAX_HOP_LIMIT: i64 = 64;

/// A document that sets the instance metadata service's version and hop limit, which is the
/// section the bound lives in.
fn document(hop_limit: i64) -> String {
    json!({
        "InstanceMetadataServiceConfiguration": {
            "MinimumInstanceMetadataServiceVersion": 2,
            "HttpPutResponseHopLimit": hop_limit,
        }
    })
    .to_string()
}

/// The hop limit `DescribeSecurityConfiguration` reports for `name`, read out of the
/// document it answers with.
async fn stored_hop_limit(emr: &Emr, case: &str, name: &str) -> i64 {
    let described = emr
        .ok("DescribeSecurityConfiguration", json!({ "Name": name }))
        .await;
    let document = at(&described, &["SecurityConfiguration"])
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a document, got {described}"));
    let parsed: Value = serde_json::from_str(document)
        .unwrap_or_else(|_| panic!("case {case:?}: the stored document is JSON, got {document}"));
    at(
        &parsed,
        &["InstanceMetadataServiceConfiguration", "HttpPutResponseHopLimit"],
    )
    .as_i64()
    .unwrap_or_else(|| panic!("case {case:?}: expected a hop limit, got {document}"))
}

/// The names `ListSecurityConfigurations` reports.
async fn listed_names(emr: &Emr, case: &str) -> Vec<String> {
    let listed = emr.ok("ListSecurityConfigurations", json!({})).await;
    at(&listed, &["SecurityConfigurations"])
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {listed}"))
        .iter()
        .filter_map(|held| held["Name"].as_str().map(str::to_string))
        .collect()
}

/// THE RULE: the hop limit is stored up to the published maximum and refused past it, with
/// nothing left behind under a refused name.
#[tokio::test]
async fn the_metadata_hop_limit_is_held_to_its_published_maximum() {
    let emr = Emr::new();
    // (case, the hop limit the document sets, whether the field admits it)
    let rows: [(&str, i64, bool); 6] = [
        ("the smallest hop limit the field publishes", 1, true),
        ("a hop limit inside the band", 2, true),
        ("the largest hop limit the field publishes", MAX_HOP_LIMIT, true),
        ("one past the largest", MAX_HOP_LIMIT + 1, false),
        ("far past the largest", 1_000, false),
        ("the widest value the document could carry", i32::MAX.into(), false),
    ];

    for (case, hop_limit, admitted) in rows {
        let name = format!("secconf-hop-{hop_limit}");
        let (status, payload) = emr
            .call(
                "CreateSecurityConfiguration",
                json!({ "Name": &name, "SecurityConfiguration": document(hop_limit) }),
            )
            .await;

        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the configuration to be stored, got {status} with \
                 {payload}"
            );
            let stored = stored_hop_limit(&emr, case, &name).await;
            assert_eq!(
                stored, hop_limit,
                "case {case:?}: the stored document must read back the hop limit it set, got \
                 {stored}"
            );
            let listed = listed_names(&emr, case).await;
            assert!(
                listed.contains(&name),
                "case {case:?}: a stored configuration is listed, got {listed:?}"
            );
            continue;
        }

        assert_refused(case, status, &payload, REFUSED_CODE);
        assert_eq!(
            message(case, &payload),
            format!(
                "{PREFIX}instance value ({hop_limit}) is not allowed; maximum allowed value \
                 is: {MAX_HOP_LIMIT}."
            ),
            "case {case:?}: unexpected refusal sentence in {payload}"
        );
        assert_eq!(
            error_code(&payload).as_deref(),
            Some(INVALID_SECURITY_CONFIGURATION),
            "case {case:?}: expected the document discriminator, got {payload}"
        );

        // Nothing was stored under the refused name: the read answers the absent-resource
        // refusal and the listing does not name it.
        let (status, payload) = emr
            .call("DescribeSecurityConfiguration", json!({ "Name": &name }))
            .await;
        assert_refused(case, status, &payload, REFUSED_CODE);
        assert_eq!(
            message(case, &payload),
            format!("Security configuration with name \"{name}\" does not exist."),
            "case {case:?}: unexpected read refusal in {payload}"
        );
        assert_eq!(
            error_code(&payload).as_deref(),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: expected the absent-resource discriminator, got {payload}"
        );
        let listed = listed_names(&emr, case).await;
        assert!(
            !listed.contains(&name),
            "case {case:?}: a refused configuration is not listed, got {listed:?}"
        );
    }
}
