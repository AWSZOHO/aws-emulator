// SPDX-License-Identifier: CC0-1.0

//! The PAIR a daemon task-definition listing's `status` and `revision` filters make, driven
//! end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: `ListDaemonTaskDefinitions` reads its `status` and `revision` filters
//! together — the widest status, which narrows by nothing at all ("If you set this parameter
//! to `ALL`, all daemon task definitions are listed regardless of status"), is served only
//! alongside the revision filter that narrows the listing to one revision per family
//! ("Specify `LAST_REGISTERED` to return only the last registered revision for each daemon
//! task definition family"), so a request naming that status without that revision filter
//! names a listing this operation does not serve and is refused
//! `InvalidParameterException`.
//!
//! The rows span the pairs the two filters can make: every value of
//! `DaemonTaskDefinitionStatusFilter` with and without the one value of
//! `DaemonTaskDefinitionRevisionFilter`, so the refusal falls on exactly the one pair the rule
//! names and every other pair is answered — and each answered row states which revisions it
//! reports, so the filters are shown to still narrow what they narrow.
//!
//! The docs the rows are read off:
//!
//! * `ListDaemonTaskDefinitions$status`: "By default, only ACTIVE daemon task definitions are
//!   listed. If you set this parameter to DELETE_IN_PROGRESS, only daemon task definitions
//!   that are in the process of being deleted are listed. If you set this parameter to ALL,
//!   all daemon task definitions are listed regardless of status."
//! * `ListDaemonTaskDefinitions$revision`: "Specify LAST_REGISTERED to return only the last
//!   registered revision for each daemon task definition family."
//! * `InvalidParameterException`: "The specified parameter isn't valid. Review the available
//!   parameters for the API request."
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the
//! state struct and a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal, service, string, ACCOUNT, SIGNED_REGION};

/// The filter catalogs this suite pairs, as this crate generated them from the model
/// (`smithy_query(query="shape",shape="DaemonTaskDefinitionStatusFilter,\
/// DaemonTaskDefinitionRevisionFilter")`), so every value under test is the model's and not a
/// copy of it.
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::ops::types::{
    DAEMON_TASK_DEFINITION_REVISION_FILTER_VALUES, DAEMON_TASK_DEFINITION_STATUS_FILTER_VALUES,
};

/// The image every container here starts from; irrelevant to the rule, so one value.
const IMAGE: &str = "public.ecr.aws/aws-observability/aws-otel-collector:latest";

/// The family every revision below belongs to.
const FAMILY: &str = "pairs";

/// The status whose listing is served only beside [`LAST_REGISTERED`].
const ALL: &str = "ALL";

/// The one value of `DaemonTaskDefinitionRevisionFilter`.
const LAST_REGISTERED: &str = "LAST_REGISTERED";

/// The modelled error the pair the operation does not serve earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence it carries: fixed text naming the pairing that IS served, echoing
/// nothing the request sent.
const ALL_NEEDS_LAST_REGISTERED: &str = "ALL status can only be used with LAST_REGISTERED \
                                         revision";

/// The ARN a daemon revision of [`FAMILY`] carries.
fn daemon_arn(revision: i64) -> String {
    format!(
        "arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:daemon-task-definition/{FAMILY}:{revision}"
    )
}

/// Register one revision of [`FAMILY`].
async fn register(router: &MultiServiceRouter, slot: i64, case: &str) {
    ok(
        router,
        "RegisterDaemonTaskDefinition",
        json!({
            "family": FAMILY,
            "containerDefinitions": [{
                "name": format!("agent{slot}"),
                "image": IMAGE,
                "memory": 128,
            }],
        }),
        case,
    )
    .await;
}

/// The request one row sends: the filters it pairs, over the one family.
fn request(status: Option<&str>, revision: Option<&str>) -> Value {
    let mut request = json!({ "family": FAMILY });
    if let Some(status) = status {
        request["status"] = json!(status);
    }
    if let Some(revision) = revision {
        request["revision"] = json!(revision);
    }
    request
}

/// The ARNs a listing reports for `body`.
fn listed(body: &Value, case: &str) -> Vec<String> {
    list(body, "daemonTaskDefinitions", case)
        .iter()
        .map(|summary| string(summary, "arn", case))
        .collect()
}

#[tokio::test]
async fn the_widest_status_filter_is_served_only_beside_the_revision_filter() {
    let case = "filter pairs";
    let router = service();
    for slot in 1..=3 {
        register(&router, slot, case).await;
    }

    // The catalogs the rows are built from are the model's own, so a value the model carries
    // and this suite does not pair would fail here rather than go untested.
    let mut statuses: Vec<&str> = DAEMON_TASK_DEFINITION_STATUS_FILTER_VALUES.to_vec();
    statuses.sort_unstable();
    assert_eq!(
        statuses,
        vec!["ACTIVE", ALL, "DELETE_IN_PROGRESS"],
        "case {case:?}: expected the status-filter values the model publishes, got {statuses:?}"
    );
    assert_eq!(
        DAEMON_TASK_DEFINITION_REVISION_FILTER_VALUES.to_vec(),
        vec![LAST_REGISTERED],
        "case {case:?}: expected the one revision-filter value the model publishes, got \
         {DAEMON_TASK_DEFINITION_REVISION_FILTER_VALUES:?}"
    );

    let every = vec![daemon_arn(1), daemon_arn(2), daemon_arn(3)];
    let last = vec![daemon_arn(3)];

    // Every pair but one is answered, and reports what its filters narrow to: the rows differ
    // along the status named (absent, each value the model publishes) and whether the revision
    // filter is named beside it.
    let answered: Vec<(&str, Value, Vec<String>)> = vec![
        ("no filter at all", request(None, None), every.clone()),
        (
            "the revision filter on its own",
            request(None, Some(LAST_REGISTERED)),
            last.clone(),
        ),
        (
            "the default status made explicit",
            request(Some("ACTIVE"), None),
            every.clone(),
        ),
        (
            "the default status beside the revision filter",
            request(Some("ACTIVE"), Some(LAST_REGISTERED)),
            last.clone(),
        ),
        (
            "a status no revision stands in",
            request(Some("DELETE_IN_PROGRESS"), None),
            Vec::new(),
        ),
        (
            "that status beside the revision filter",
            request(Some("DELETE_IN_PROGRESS"), Some(LAST_REGISTERED)),
            Vec::new(),
        ),
        (
            "the widest status beside the revision filter it is served with",
            request(Some(ALL), Some(LAST_REGISTERED)),
            last.clone(),
        ),
    ];
    for (row, body, expected) in answered {
        let answered = ok(&router, "ListDaemonTaskDefinitions", body, row).await;
        assert_eq!(
            listed(&answered, row),
            expected,
            "case {row:?}: expected {expected:?}, got {answered}"
        );
    }

    // And the one pair the operation does not serve is refused, whatever else the request
    // narrows by — the rule is about the two filters and not about the rest of the request.
    let refused: Vec<(&str, Value)> = vec![
        ("the widest status on its own", request(Some(ALL), None)),
        (
            "the widest status with a family prefix beside it",
            json!({ "familyPrefix": FAMILY, "status": ALL }),
        ),
        (
            "the widest status with a sort order beside it",
            json!({ "family": FAMILY, "status": ALL, "sort": "DESC" }),
        ),
        (
            "the widest status with a page size inside the range it serves",
            json!({ "family": FAMILY, "status": ALL, "maxResults": 1 }),
        ),
        (
            "the widest status named by a request that narrows by nothing else",
            json!({ "status": ALL }),
        ),
    ];
    for (row, body) in refused {
        let (code, message) = refusal(&router, "ListDaemonTaskDefinitions", body, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, ALL_NEEDS_LAST_REGISTERED),
            "case {row:?}: expected the pairing refusal, got {code} with {message:?}"
        );
    }

    // A reporting operation: the refusals and the listings changed nothing a later caller
    // sees.
    let row = "after the rows";
    let answered = ok(&router, "ListDaemonTaskDefinitions", request(None, None), row).await;
    assert_eq!(
        listed(&answered, row),
        every,
        "case {row:?}: expected the stored revisions to be reported still, got {answered}"
    );
}
