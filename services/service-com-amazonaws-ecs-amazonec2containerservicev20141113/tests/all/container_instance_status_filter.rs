// SPDX-License-Identifier: CC0-1.0

//! What `ListContainerInstances` does with its `status` FILTER, and WHEN it reads it — driven
//! end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rules under test
//!
//! > `ListContainerInstances$status` targets `ContainerInstanceStatus`
//! > (`smithy_query(query="shape",shape="ContainerInstanceStatus")`: ACTIVE, DRAINING,
//! > REGISTERING, DEREGISTERING, REGISTRATION_FAILED), and the value is read WITHOUT REGARD TO
//! > CASE: every spelling of a published status selects exactly what the published spelling
//! > selects. A value that is no member of that set in any case is refused HTTP 400
//! > `InvalidParameterException` with `Container instances status should be one
//! > of [ACTIVE,DRAINING,REGISTERING,DEREGISTERING,REGISTRATION_FAILED]` — the subject is the
//! > container instances the listing is about, and the values stand in the order the model
//! > declares them, not sorted. `INACTIVE` is a `ContainerInstance$status` that enum does NOT
//! > carry, so the member's sentence "if you don't specify this parameter, the default is to
//! > include container instances set to all states other than INACTIVE" states what the DEFAULT
//! > leaves out, not a value a request may name.
//! >
//! > That reading is of the REQUEST, so it is answered BEFORE the cluster the listing is scoped
//! > to is resolved: a value outside the set is refused whatever cluster stands beside it, while
//! > a request whose filter names a published status goes on to resolve the cluster — earning
//! > `ClusterNotFoundException` with `Cluster not found.` for one this account does not hold.
//!
//! # What the rows span
//!
//! Every published status, in the spelling the model publishes and in the spellings a caller can
//! send it in, over a cluster holding one registered (ACTIVE) instance and one deregistered one,
//! so each value is shown selecting exactly the instances it names and the default is shown
//! leaving the deregistered one out; then the forms a value outside the set takes — `INACTIVE` in
//! either case, a truncation, a status of another resource of this API, a value that is no status
//! at all, and a value that spells nothing. The ordering rule is crossed over a cluster that was
//! never created: every published value earns the cluster's refusal there, and every value outside
//! the set earns the filter's.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct and a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, list, ok, refusal, register_instance, service};

/// The cluster the instances of this suite are registered into.
const CLUSTER: &str = "instancestatusfilter";

/// The ids of the EC2 instances their agents register as: one left registered, one deregistered.
const REGISTERED_ID: &str = "i-0fedcba987654321f";
const DEREGISTERED_ID: &str = "i-0abcdef123456789a";

/// The modelled errors the two rules answer in.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const CLUSTER_NOT_FOUND: &str = "ClusterNotFoundException";

/// The whole sentence a reference that resolves to no cluster record earns: fixed text, naming
/// nothing the request carried.
const NOT_FOUND: &str = "Cluster not found.";

/// The whole sentence a `status` that is no member of the set in any case earns. Spelled out here
/// rather than imported, so a wrong wording in the implementation cannot make this suite pass.
const STATUS_SET: &str = "Container instances status should be one of \
                          [ACTIVE,DRAINING,REGISTERING,DEREGISTERING,REGISTRATION_FAILED]";

/// Every status the filter may name: the values `ContainerInstanceStatus` publishes, in the order
/// the model declares them.
const PUBLISHED: [&str; 5] = [
    "ACTIVE",
    "DRAINING",
    "REGISTERING",
    "DEREGISTERING",
    "REGISTRATION_FAILED",
];

/// The spellings one published status reaches the wire in: the set's own, all lower case, and the
/// first letter as the set spells it with the rest lower-cased.
fn spellings(status: &str) -> [String; 3] {
    [
        status.to_string(),
        status.to_lowercase(),
        format!("{}{}", &status[..1], status[1..].to_lowercase()),
    ]
}

/// The forms a value OUTSIDE that set takes, in no case a member of it.
const OUTSIDE: [(&str, &str); 6] = [
    (
        "a ContainerInstance status the enum does not carry",
        "INACTIVE",
    ),
    ("that same status in lower case", "inactive"),
    ("a truncation of a published status", "ACTIV"),
    ("a status of another resource of this API", "RUNNING"),
    ("a value that is no status of this API", "RETIRED"),
    ("a value that spells nothing", ""),
];

/// A router holding one cluster with one registered and one deregistered container instance, and
/// the registered one's ARN.
async fn fixture() -> (MultiServiceRouter, String) {
    let case = "status filter fixture";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    let registered = register_instance(&router, CLUSTER, REGISTERED_ID, case).await;
    let deregistered = register_instance(&router, CLUSTER, DEREGISTERED_ID, case).await;
    // "The instance then transitions to an INACTIVE status", which is the status the default
    // filter is documented as leaving out — so one instance stands in each half of that rule.
    ok(
        &router,
        "DeregisterContainerInstance",
        json!({ "cluster": CLUSTER, "containerInstance": deregistered }),
        case,
    )
    .await;
    (router, registered)
}

/// The instance ARNs the listing answers for `request`.
async fn listed(router: &MultiServiceRouter, request: Value, case: &str) -> Vec<String> {
    let body = ok(router, "ListContainerInstances", request, case).await;
    list(&body, "containerInstanceArns", case)
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn the_status_filter_selects_the_instances_in_the_status_it_names() {
    let (router, registered) = fixture().await;

    for status in PUBLISHED {
        let expected: Vec<String> = match status {
            "ACTIVE" => vec![registered.clone()],
            _ => Vec::new(),
        };
        for spelled in spellings(status) {
            let row = format!("the status {spelled:?}");
            assert_eq!(
                listed(&router, json!({ "cluster": CLUSTER, "status": spelled }), &row).await,
                expected,
                "case {row:?}: expected the filter to select {} instance(s)",
                expected.len()
            );
        }
    }

    // "If you don't specify this parameter, the default is to include container instances set to
    // all states other than INACTIVE."
    let row = "no status filter";
    assert_eq!(
        listed(&router, json!({ "cluster": CLUSTER }), row).await,
        vec![registered],
        "case {row:?}: expected the default filter to leave the deregistered instance out"
    );
}

#[tokio::test]
async fn a_status_that_is_no_member_of_the_set_in_any_case_is_refused_for_the_value() {
    let (router, registered) = fixture().await;

    for (shape, value) in OUTSIDE {
        let row = format!("the status filter carrying {shape}");
        let (code, message) = refusal(
            &router,
            "ListContainerInstances",
            json!({ "cluster": CLUSTER, "status": value }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, STATUS_SET),
            "case {row:?}: expected the published set in the refusal of {value:?}, got {code} \
             with {message:?}"
        );
    }

    // Nothing the refusals touched moved: the registered instance is still reported by the
    // unfiltered listing.
    let row = "after the refusals";
    assert_eq!(
        listed(&router, json!({ "cluster": CLUSTER }), row).await,
        vec![registered],
        "case {row:?}: expected the registered instance to be reported still"
    );
}

#[tokio::test]
async fn the_filter_is_read_from_the_request_before_the_cluster_is_resolved() {
    let (router, _registered) = fixture().await;

    // A cluster this account does not hold: every value the filter MAY name reaches the cluster
    // and earns its refusal, filter or no filter.
    let absent = "never-created";
    let published: Vec<(String, Option<String>)> = [("no status filter".to_string(), None)]
        .into_iter()
        .chain(PUBLISHED.iter().flat_map(|value| {
            spellings(value)
                .into_iter()
                .map(|spelled| (format!("the status {spelled:?}"), Some(spelled)))
        }))
        .collect();
    for (shape, status) in published {
        let row = format!("a cluster nothing holds, with {shape}");
        let mut request = json!({ "cluster": absent });
        if let Some(status) = status {
            request["status"] = json!(status);
        }
        let (code, message) = refusal(&router, "ListContainerInstances", request, &row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLUSTER_NOT_FOUND, NOT_FOUND),
            "case {row:?}: expected the cluster that is not there to be reported, got {code} \
             with {message:?}"
        );
    }

    // And every value it may NOT name is refused for the value, before that cluster is resolved
    // at all: the same answer the held cluster earns.
    for (shape, value) in OUTSIDE {
        let row = format!("a cluster nothing holds, with a filter carrying {shape}");
        let (code, message) = refusal(
            &router,
            "ListContainerInstances",
            json!({ "cluster": absent, "status": value }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, STATUS_SET),
            "case {row:?}: expected the filter to be read before the cluster, got {code} with \
             {message:?}"
        );
    }
}
