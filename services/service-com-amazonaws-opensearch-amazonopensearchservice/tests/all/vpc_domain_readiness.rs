// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the readiness a domain provisioned INSIDE A VPC reports, and for
//! what that readiness unlocks.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`],
//! the index calls from [`super::index_registry`] and the access grant from
//! [`super::vpc_endpoint_access`]; this suite adds no second copy of any of them.
//!
//! ONE rule:
//!
//! > a domain created with `VPCOptions` is reported READY by the reads that FOLLOW its
//! > create: once the span the clock owes that provisioning has passed, the first read of
//! > the domain answers `DomainStatus$Created` true, `DomainStatus$Processing` false and
//! > the hosts it is reached on in `DomainStatus$Endpoints` — "the key-value pair that
//! > exists if the OpenSearch Service domain uses VPC endpoints" — rather than the public
//! > `Endpoint` a domain outside a VPC publishes; and from that read on every call gated
//! > on the domain being up is served on it, so the documented wait a client makes after
//! > `CreateDomain` terminates and the calls after it are reachable.
//!
//! What a client does with it is why this is one rule rather than three: a waiter polls
//! `Created` / `Processing` / the endpoint members and only then issues the calls that
//! need a cluster, so a domain that never reports all three leaves every one of those
//! calls unreachable however correctly each is implemented.
//!
//! The rows differ along what the rule generalises over: how many subnets and security
//! groups the placement names, how many Availability Zones the cluster spans, and the
//! `IPAddressType` the domain is reached over — which is what decides WHICH hosts the
//! `Endpoints` map carries.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::A_W_S_SERVICE_PRINCIPAL_VALUES;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    ENDPOINTS_KEY_VPC, ENDPOINTS_KEY_VPC_DUALSTACK, INDEX_MANAGEMENT_ENGINE_VERSION,
};

use super::domain_lifecycle::{poll_until, publishes_an_address, Emulator};
use super::index_registry::{created_index, get as get_index, reported_schema};
use super::vpc_endpoint_access::authorize;

/// `IPAddressType`'s `dualstack` value — the setting that gives a VPC-access domain a
/// second, dual-stack host beside its IPv4 one
/// (`smithy_query(query="shape",shape="IPAddressType")`).
const DUALSTACK: &str = "dualstack";

/// One domain to create: how its placement is named, and the `Endpoints` keys the rule
/// says the settled read publishes for it.
struct Row {
    case: &'static str,
    domain: &'static str,
    subnets: &'static [&'static str],
    security_groups: &'static [&'static str],
    ip_address_type: Option<&'static str>,
    endpoints_keys: &'static [&'static str],
}

/// The table: the placements a VPC-access domain is created with, across both address
/// families the model declares.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one subnet and one security group",
            domain: "vpc-ready-single",
            subnets: &["subnet-0123456789abcdef0"],
            security_groups: &["sg-0123456789abcdef0"],
            ip_address_type: None,
            endpoints_keys: &[ENDPOINTS_KEY_VPC],
        },
        Row {
            case: "two subnets in two zones, two security groups",
            domain: "vpc-ready-zoned",
            subnets: &["subnet-00000000000000001", "subnet-00000000000000002"],
            security_groups: &["sg-00000000000000001", "sg-00000000000000002"],
            ip_address_type: Some("ipv4"),
            endpoints_keys: &[ENDPOINTS_KEY_VPC],
        },
        Row {
            case: "a dual-stack domain in one subnet",
            domain: "vpc-ready-dualstack",
            subnets: &["subnet-00000000000000003"],
            security_groups: &["sg-00000000000000003"],
            ip_address_type: Some(DUALSTACK),
            endpoints_keys: &[ENDPOINTS_KEY_VPC, ENDPOINTS_KEY_VPC_DUALSTACK],
        },
    ]
}

/// The `CreateDomain` body for one row: the cluster is placed in one Availability Zone per
/// subnet the row names, with one data node in each.
fn create_body(row: &Row) -> Value {
    let zones = row.subnets.len();
    let mut cluster = json!({
        "InstanceType": "t3.small.search",
        "InstanceCount": zones,
        "DedicatedMasterEnabled": false,
    });
    if zones > 1 {
        cluster["ZoneAwarenessEnabled"] = json!(true);
        cluster["ZoneAwarenessConfig"] = json!({ "AvailabilityZoneCount": zones });
    } else {
        cluster["ZoneAwarenessEnabled"] = json!(false);
    }
    let mut body = json!({
        "DomainName": row.domain,
        // The release the index-management operations are served on, read off the
        // service's own catalog rather than written out here.
        "EngineVersion": INDEX_MANAGEMENT_ENGINE_VERSION,
        "ClusterConfig": cluster,
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        "AccessPolicies": "{\"Version\":\"2012-10-17\",\"Statement\":[]}",
        "VPCOptions": {
            "SubnetIds": row.subnets,
            "SecurityGroupIds": row.security_groups,
        },
    });
    if let Some(ip_address_type) = row.ip_address_type {
        body["IPAddressType"] = json!(ip_address_type);
    }
    body
}

/// The `Endpoints` map of a `DomainStatus`, as the keys it carries paired with their hosts
/// — empty when the member is absent at all.
fn endpoints(status: &Value, case: &str) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = match &status["Endpoints"] {
        Value::Null => Vec::new(),
        Value::Object(map) => map
            .iter()
            .map(|(key, host)| {
                let host = host.as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a host under Endpoints[{key:?}], got {host:?}")
                });
                (key.clone(), host.to_owned())
            })
            .collect(),
        other => panic!("case {case:?}: expected an Endpoints map or none, got {other:?}"),
    };
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}

/// RULE: a created VPC-access domain is reported created, with nothing in flight and with
/// the hosts it is reached on, by the reads that follow its create — and every call gated
/// on it being up is served from that read on.
#[tokio::test]
async fn a_created_vpc_domain_is_reported_ready_and_serves_what_readiness_gates() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every row's domain is created FIRST, so the provisioning the clock owes them runs
    // alongside rather than one row after another.
    for row in &rows {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
        // The create itself answers a domain whose cluster is not up yet: a caller acting
        // straight after it still sees the work in flight, which is what the wait below is
        // a wait FOR.
        let status = created.body["DomainStatus"].clone();
        assert_eq!(
            (
                status["Processing"].as_bool(),
                publishes_an_address(&status)
            ),
            (Some(true), false),
            "case {:?}: the create answers a domain still being provisioned, got {status:?}",
            row.case
        );
    }

    for row in &rows {
        let case = row.case;
        // The CONDITION a client polls for, never a span: created, nothing in flight, and
        // an address published. A generous deadline, since what is asserted is that the
        // condition is reached at all.
        poll_until(case, || async {
            let read = emulator.describe(row.domain).await;
            let status = read.body["DomainStatus"].clone();
            status["Created"].as_bool() == Some(true)
                && status["Processing"].as_bool() == Some(false)
                && publishes_an_address(&status)
        })
        .await;

        // And the read that first reports the condition reports the WHOLE settled
        // descriptor: created, nothing in flight, and the VPC hosts rather than a public
        // endpoint.
        let read = emulator.describe(row.domain).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from DescribeDomain, got {} with {:?}",
            read.status, read.body
        );
        let status = read.body["DomainStatus"].clone();
        assert_eq!(
            (
                status["Created"].as_bool(),
                status["Processing"].as_bool(),
                status["Endpoint"].as_str(),
            ),
            (Some(true), Some(false), None),
            "case {case:?}: expected a created, idle domain reached on no public endpoint, got \
             {status:?}"
        );
        let published = endpoints(&status, case);
        assert_eq!(
            published
                .iter()
                .map(|(key, _)| key.as_str())
                .collect::<Vec<&str>>(),
            row.endpoints_keys.to_vec(),
            "case {case:?}: expected the hosts a VPC-access domain publishes, got {published:?}"
        );
        for (key, host) in &published {
            assert!(
                !host.is_empty(),
                "case {case:?}: expected a host under {key:?}, got {host:?}"
            );
        }

        // What that readiness GATES, in the order a client drives it: the VPC endpoint
        // access grant, the index write and the read-back of the sections it carried.
        let service_principal = A_W_S_SERVICE_PRINCIPAL_VALUES
            .first()
            .copied()
            .expect("the model declares at least one service principal");
        let granted = authorize(
            &emulator,
            row.domain,
            json!({ "Service": service_principal }),
        )
        .await;
        assert_eq!(
            granted.status, 200,
            "case {case:?}: expected 200 from AuthorizeVpcEndpointAccess, got {} with {:?}",
            granted.status, granted.body
        );

        let index = format!("{}-index", row.domain);
        let schema = json!({
            "mappings": { "properties": { "title": { "type": "text" } } },
            "settings": { "index": { "number_of_shards": "1" } },
        });
        created_index(&emulator, row.domain, &index, &schema, case).await;

        let read_back = get_index(&emulator, row.domain, &index).await;
        assert_eq!(
            read_back.status, 200,
            "case {case:?}: expected 200 from GetIndex, got {} with {:?}",
            read_back.status, read_back.body
        );
        let reported = reported_schema(&read_back, &index);
        assert_eq!(
            reported.pointer("/mappings/properties/title/type"),
            Some(&json!("text")),
            "case {case:?}: expected the mapping the create carried, got {reported:?}"
        );
        assert_eq!(
            reported.pointer("/settings/index/number_of_shards"),
            Some(&json!("1")),
            "case {case:?}: expected the setting the create carried, got {reported:?}"
        );
    }
}
