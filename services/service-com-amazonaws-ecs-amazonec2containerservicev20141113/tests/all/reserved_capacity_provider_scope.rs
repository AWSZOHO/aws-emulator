// SPDX-License-Identifier: CC0-1.0

//! Which capacity providers a read SCOPED TO A CLUSTER reports, and the two scopes one request
//! may not combine.
//!
//! The rules under test:
//!
//! 1. the capacity providers Amazon ECS RESERVES for every account (`CapacityProviderStrategyItem`:
//!    "the only valid capacity provider values are FARGATE or FARGATE_SPOT") belong to the
//!    account rather than to one cluster's association list: nothing creates them, nothing
//!    associates them and nothing can delete them, so a read scoped to a cluster reports them
//!    beside the providers that cluster really was associated with
//!    (`DescribeCapacityProviders$cluster`: "When specified, only capacity providers associated
//!    with this cluster are returned, including Amazon ECS Managed Instances capacity
//!    providers"), each with the projection every read of it carries — its ARN under the
//!    account and Region of the request, `ACTIVE`, the Fargate class it binds onto and an empty
//!    tag list.
//! 2. `capacityProviders` and `cluster` each say WHICH providers the read reports, and
//!    `maxResults` bounds "paginated output" a request that named its providers has none of, so
//!    Amazon ECS refuses either pair rather than answering one of the two questions: the
//!    cluster pair with `InvalidParameterException` and the page pair with `ClientException`,
//!    each naming neither the providers nor the cluster nor the page size the request carried.
//!
//! The rows span what rule 1 generalises over: a cluster associated with NOTHING, one
//! associated with a provider over an Auto Scaling group of the caller's, one associated with a
//! reserved provider by name, one holding a cluster-scoped managed-instances provider of its
//! own, and one holding both — in an account that also holds providers the OTHER clusters were
//! associated with, so a read that reported every provider of the account would fail each row.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_providers::{group_arn, managed_instances};
use crate::ecs_wire::{
    create_auto_scaling_group, create_cluster, list, ok, refusal, service, string, ACCOUNT,
    SIGNED_REGION,
};

/// The providers Amazon ECS reserves for every account, in every Region.
const RESERVED: [&str; 2] = ["FARGATE", "FARGATE_SPOT"];

/// The whole sentence a read that scopes itself by provider names AND by a cluster is refused
/// with.
const BOTH_SCOPES: &str =
    "Cannot specify both capacity providers and cluster in the same request. Provide either \
     capacity provider names or cluster, but not both.";

/// The whole sentence a read that names its providers and bounds a page as well is refused
/// with.
const NAMES_AND_PAGE: &str =
    "MaxResults cannot be provided when CapacityProviders are included in the request.";

/// The ARN a capacity provider of this account carries.
fn provider_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:capacity-provider/{name}")
}

/// Create a capacity provider over an Auto Scaling group the caller already has.
async fn create_group_provider(router: &MultiServiceRouter, name: &str, case: &str) {
    create_auto_scaling_group(router, name, case).await;
    ok(
        router,
        "CreateCapacityProvider",
        json!({
            "name": name,
            "autoScalingGroupProvider": { "autoScalingGroupArn": group_arn(name) },
        }),
        case,
    )
    .await;
}

/// Create a managed-instances capacity provider scoped to `cluster` — the one class of
/// provider that is a resource OF its cluster.
async fn create_cluster_scoped_provider(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    case: &str,
) {
    ok(
        router,
        "CreateCapacityProvider",
        json!({
            "name": name,
            "cluster": cluster,
            "managedInstancesProvider": managed_instances(),
        }),
        case,
    )
    .await;
}

/// Associate `providers` with `cluster`, leaving it no default strategy.
async fn associate(router: &MultiServiceRouter, cluster: &str, providers: &[&str], case: &str) {
    ok(
        router,
        "PutClusterCapacityProviders",
        json!({
            "cluster": cluster,
            "capacityProviders": providers,
            "defaultCapacityProviderStrategy": [],
        }),
        case,
    )
    .await;
}

/// The names one `DescribeCapacityProviders` reports, sorted.
fn reported_names(body: &Value, case: &str) -> Vec<String> {
    let mut names: Vec<String> = list(body, "capacityProviders", case)
        .iter()
        .map(|provider| string(provider, "name", case))
        .collect();
    names.sort();
    names
}

/// One row: a cluster, what it was associated with, what was created scoped to it, and the
/// providers a read of that cluster must report.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// The account-scoped providers `PutClusterCapacityProviders` associates with it.
    associated: &'static [&'static str],
    /// The managed-instances provider created scoped to it, if any.
    scoped: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a cluster associated with nothing at all",
        cluster: "reservednone",
        associated: &[],
        scoped: None,
    },
    Row {
        case: "a cluster associated with a provider over the caller's own group",
        cluster: "reservedgroup",
        associated: &["reservedasg"],
        scoped: None,
    },
    Row {
        case: "a cluster associated with a reserved provider by name",
        cluster: "reservednamed",
        associated: &["FARGATE"],
        scoped: None,
    },
    Row {
        case: "a cluster holding a managed-instances provider of its own",
        cluster: "reservedscoped",
        associated: &[],
        scoped: Some("reservedmanaged"),
    },
    Row {
        case: "a cluster holding both",
        cluster: "reservedboth",
        associated: &["reservedasg"],
        scoped: Some("reservedbothmanaged"),
    },
];

/// RULE 1: a cluster-scoped read reports the providers Amazon ECS reserves for the account
/// beside the cluster's own, whatever that cluster was associated with.
#[tokio::test]
async fn a_cluster_scoped_read_reports_the_reserved_providers_beside_the_cluster_s_own() {
    let router = service();
    let setup = "setup";
    create_group_provider(&router, "reservedasg", setup).await;
    // A provider of ANOTHER cluster, so a read that answered with every provider of the
    // account rather than with the cluster's own would report a name no row expects.
    create_group_provider(&router, "reservedelsewhere", setup).await;
    create_cluster(&router, "reservedelsewherecluster", setup).await;
    associate(
        &router,
        "reservedelsewherecluster",
        &["reservedelsewhere"],
        setup,
    )
    .await;

    for row in ROWS {
        let case = row.case;
        create_cluster(&router, row.cluster, case).await;
        if let Some(scoped) = row.scoped {
            create_cluster_scoped_provider(&router, row.cluster, scoped, case).await;
        }
        if !row.associated.is_empty() {
            associate(&router, row.cluster, row.associated, case).await;
        }

        let body = ok(
            &router,
            "DescribeCapacityProviders",
            json!({ "cluster": row.cluster }),
            case,
        )
        .await;
        let mut expected: Vec<String> = RESERVED.iter().map(|name| (*name).to_string()).collect();
        expected.extend(
            row.associated
                .iter()
                // A reserved provider a cluster was also associated with is reported ONCE.
                .filter(|name| !RESERVED.contains(name))
                .map(|name| (*name).to_string()),
        );
        expected.extend(row.scoped.map(str::to_string));
        expected.sort();
        let actual = reported_names(&body, case);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?} in {body}"
        );

        // Each reserved provider is projected as every read of it projects it, in the account
        // and Region this request was signed for.
        for name in RESERVED {
            let provider = list(&body, "capacityProviders", case)
                .into_iter()
                .find(|provider| string(provider, "name", case) == name)
                .unwrap_or_else(|| panic!("case {case:?}: no {name} provider in {body}"));
            assert_eq!(
                (
                    provider["capacityProviderArn"].as_str(),
                    provider["status"].as_str(),
                    provider["type"].as_str(),
                    provider["tags"].clone(),
                ),
                (
                    Some(provider_arn(name).as_str()),
                    Some("ACTIVE"),
                    Some(name),
                    json!([]),
                ),
                "case {case:?}: unexpected projection of {name}, got {provider}"
            );
        }

        // The cluster's own association list is untouched by the read: the reserved providers
        // are reported without being associated.
        let described = ok(
            &router,
            "DescribeClusters",
            json!({ "clusters": [row.cluster] }),
            case,
        )
        .await;
        let held: Vec<String> = list(&described["clusters"][0], "capacityProviders", case)
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_string())
            .collect();
        let mut associated: Vec<String> = row
            .associated
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        associated.sort();
        let mut reported = held.clone();
        reported.sort();
        assert_eq!(
            reported, associated,
            "case {case:?}: expected the cluster to hold exactly what it was associated with, \
             got {held:?}"
        );
    }
}

/// RULE 2: a read that scopes itself two ways at once is refused, whichever pair it carries,
/// and the refusal names nothing of the request.
#[tokio::test]
async fn a_read_that_scopes_itself_two_ways_at_once_is_refused() {
    let router = service();
    let setup = "setup";
    create_cluster(&router, "exclusivescope", setup).await;
    create_group_provider(&router, "exclusiveasg", setup).await;

    // (case, the request, the error class and the sentence it carries). The rows span the two
    // pairs and the forms each member takes: a provider by name and by ARN, a cluster by name
    // and by ARN, and a page size inside the range this read serves and above it.
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a provider by name beside a cluster by name",
            json!({ "capacityProviders": ["exclusiveasg"], "cluster": "exclusivescope" }),
            "InvalidParameterException",
            BOTH_SCOPES,
        ),
        (
            "a provider by ARN beside a cluster by name",
            json!({
                "capacityProviders": [provider_arn("exclusiveasg")],
                "cluster": "exclusivescope",
            }),
            "InvalidParameterException",
            BOTH_SCOPES,
        ),
        (
            "a reserved provider beside a cluster",
            json!({ "capacityProviders": ["FARGATE"], "cluster": "exclusivescope" }),
            "InvalidParameterException",
            BOTH_SCOPES,
        ),
        (
            "a provider name nothing holds beside a cluster",
            json!({ "capacityProviders": ["noprovider"], "cluster": "exclusivescope" }),
            "InvalidParameterException",
            BOTH_SCOPES,
        ),
        (
            "a provider beside the smallest page",
            json!({ "capacityProviders": ["exclusiveasg"], "maxResults": 1 }),
            "ClientException",
            NAMES_AND_PAGE,
        ),
        (
            "a provider beside the largest page this read serves",
            json!({ "capacityProviders": ["exclusiveasg"], "maxResults": 10 }),
            "ClientException",
            NAMES_AND_PAGE,
        ),
        (
            "a provider beside a page above the one this read serves",
            json!({ "capacityProviders": ["FARGATE"], "maxResults": 50 }),
            "ClientException",
            NAMES_AND_PAGE,
        ),
    ];

    for (case, request, expected_code, expected_message) in rows {
        let (code, message) = refusal(&router, "DescribeCapacityProviders", request, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (expected_code, expected_message),
            "case {case:?}: expected {expected_code} with {expected_message:?}, got {code:?} \
             with {message:?}"
        );
    }

    // Each member on its OWN is served, so the refusals above are about the COMBINATION.
    for (case, request) in [
        ("the providers alone", json!({ "capacityProviders": ["exclusiveasg"] })),
        ("the cluster alone", json!({ "cluster": "exclusivescope" })),
        ("the page alone", json!({ "maxResults": 1 })),
    ] {
        let body = ok(&router, "DescribeCapacityProviders", request, case).await;
        assert!(
            !list(&body, "capacityProviders", case).is_empty(),
            "case {case:?}: expected the read to be served, got {body}"
        );
    }
}
