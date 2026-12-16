// SPDX-License-Identifier: CC0-1.0

//! A grant NARROWED by the condition key this service publishes for the cluster a call acts
//! in, driven end to end over the real wire path (an `awsJson1_1` request through the
//! multi-service router into the mounted service), so what is asserted is what a client
//! holding those credentials sees.
//!
//! THE RULE UNDER TEST: the access request a call to this service is decided against carries
//! the condition keys this service publishes for the action and the REQUEST determines — the
//! cluster a placement runs in, named by the `cluster` member ("the short name or full Amazon
//! Resource Name (ARN) of the cluster to run your task on. If you do not specify a cluster,
//! the default cluster is assumed", `RunTaskRequest$cluster`) and carried as that cluster's
//! ARN. So a statement narrowed by a clause over that key is decided on the value the request
//! carries: it admits the call the clause holds for, and the call it does not hold for is
//! refused with `AccessDeniedException` at the status this front door answers an
//! authorization failure with, having placed nothing.
//!
//! The rows differ along what the rule generalises over: the operator the clause compares
//! with (an ARN comparison, its wildcard form, the string comparison of the same value and a
//! negated one), whether the cluster the clause names is the one the request places into, and
//! whether the request names a cluster at all — a request that names none is taken in the
//! default cluster, which is the value the key then carries.
//!
//! The role, its inline policy and the session are made the way a client makes them, through
//! the harness [`crate::mutating_request_authorization`] keeps for this service's
//! authorization decision.

use serde_json::{json, Value};

use crate::ecs_wire::{create_cluster, list, ok, register_capacity, register_definition, ACCOUNT, SIGNED_REGION};
use crate::mutating_request_authorization::{
    assumed_role, ecs_as, emulator, error_code, Session, ACCESS_DENIED, DENIED_STATUS,
};

/// The cluster a row's placement names, and the one every other value stands against.
const CLUSTER: &str = "clusterkey";

/// The cluster a request naming NO cluster is taken in ("if you do not specify a cluster, the
/// default cluster is assumed", `RunTaskRequest$cluster`).
const DEFAULT_CLUSTER: &str = "default";

/// The task-definition family every row places a revision of.
const FAMILY: &str = "clusterkeyapp";

/// The status a served call answers.
const OK: u16 = 200;

/// The ARN of a cluster of this account in the signed Region, as this service mints one.
fn cluster_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{name}")
}

/// One row: the clause the grant of `ecs:RunTask` carries, the cluster the request places
/// into, and whether the documents in force then admit the placement.
struct Row {
    case: &'static str,
    /// The condition operator the clause is written with.
    operator: &'static str,
    /// What the clause states for the key, `{cluster}` standing for the ARN of [`CLUSTER`]
    /// and `{default}` for the ARN of the default cluster.
    states: &'static str,
    /// The `cluster` the request carries, or `None` for a request that names none.
    requests: Option<&'static str>,
    /// Whether the placement happens.
    admitted: bool,
}

/// The table spans the rule: four operator forms, a clause that names another cluster
/// entirely, and the request that names no cluster at all.
const ROWS: &[Row] = &[
    Row {
        case: "an ARN comparison with the cluster the request places into",
        operator: "ArnEquals",
        states: "{cluster}",
        requests: Some(CLUSTER),
        admitted: true,
    },
    Row {
        case: "a wildcard the cluster matches",
        operator: "ArnLike",
        states: "arn:aws:ecs:*:*:cluster/cluster*",
        requests: Some(CLUSTER),
        admitted: true,
    },
    Row {
        case: "the same value compared as a string",
        operator: "StringEquals",
        states: "{cluster}",
        requests: Some(CLUSTER),
        admitted: true,
    },
    Row {
        case: "a negated comparison the cluster does not match",
        operator: "StringNotEquals",
        states: "arn:aws:ecs:us-west-2:000000000000:cluster/elsewhere",
        requests: Some(CLUSTER),
        admitted: true,
    },
    Row {
        case: "an ARN comparison naming another cluster entirely",
        operator: "ArnEquals",
        states: "arn:aws:ecs:us-west-2:000000000000:cluster/elsewhere",
        requests: Some(CLUSTER),
        admitted: false,
    },
    Row {
        case: "a negated comparison the cluster itself matches",
        operator: "StringNotEquals",
        states: "{cluster}",
        requests: Some(CLUSTER),
        admitted: false,
    },
    Row {
        case: "a request naming no cluster, under a grant for the default one",
        operator: "ArnEquals",
        states: "{default}",
        requests: None,
        admitted: true,
    },
    Row {
        case: "a request naming no cluster, under a grant for a named one",
        operator: "ArnEquals",
        states: "{cluster}",
        requests: None,
        admitted: false,
    },
];

/// RULE: see the module docs — a grant narrowed by the cluster key is decided on the cluster
/// the request names, and a placement it withholds is refused and places nothing.
#[tokio::test]
async fn a_grant_narrowed_by_the_cluster_key_is_decided_on_the_cluster_the_request_names() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // A fresh emulator per row, so one row's documents and tasks cannot decide another's.
        let router = emulator();
        // Both clusters a row may name, each with capacity for a placement to land on, so a
        // row that places nothing did so because of the documents in force.
        for cluster in [CLUSTER, DEFAULT_CLUSTER] {
            create_cluster(&router, cluster, case).await;
            register_capacity(&router, cluster, case).await;
        }
        register_definition(&router, FAMILY, case).await;
        let states = row
            .states
            .replace("{cluster}", &cluster_arn(CLUSTER))
            .replace("{default}", &cluster_arn(DEFAULT_CLUSTER));
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "ecs:RunTask",
                "Resource": "*",
                "Condition": { row.operator: { "ecs:cluster": states } },
            }],
        })
        .to_string();
        let session: Session = assumed_role(
            &router,
            &format!("cluster-key-{index}"),
            Some(&document),
            case,
        )
        .await;

        let mut body = json!({ "taskDefinition": FAMILY, "launchType": "EC2", "count": 1 });
        if let Some(cluster) = row.requests {
            body["cluster"] = json!(cluster);
        }
        let (status, answered) = ecs_as(&router, &session.access_key_id, "RunTask", body).await;
        let placed_in = row.requests.unwrap_or(DEFAULT_CLUSTER);
        match row.admitted {
            // The clause holds for the cluster the request named, so the grant covers the
            // call: Amazon ECS served it and holds the task it placed.
            true => {
                assert_eq!(
                    status, OK,
                    "case {case:?}: expected the placement served {OK}, got {status} with \
                     {answered}"
                );
                let tasks = placed_tasks(&router, placed_in, case).await;
                assert_eq!(
                    tasks.len(),
                    1,
                    "case {case:?}: expected the one task the placement started in \
                     {placed_in}, got {tasks:?}"
                );
            }
            // And a clause the request's own value does not satisfy withholds the grant: the
            // call is refused at the authorization layer and nothing is placed.
            false => {
                assert_eq!(
                    status, DENIED_STATUS,
                    "case {case:?}: expected a withheld placement refused {DENIED_STATUS}, got \
                     {status} with {answered}"
                );
                assert_eq!(
                    error_code(&answered),
                    ACCESS_DENIED,
                    "case {case:?}: expected {ACCESS_DENIED}, got {answered}"
                );
                let tasks = placed_tasks(&router, placed_in, case).await;
                assert!(
                    tasks.is_empty(),
                    "case {case:?}: a withheld placement starts no task, got {tasks:?}"
                );
            }
        }
    }
}

/// The task ARNs `cluster` holds, whatever their state, as `ListTasks` reports them.
async fn placed_tasks(
    router: &::smithy_server_runtime::MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Vec<Value> {
    let listed = ok(router, "ListTasks", json!({ "cluster": cluster }), case).await;
    list(&listed, "taskArns", case)
}
