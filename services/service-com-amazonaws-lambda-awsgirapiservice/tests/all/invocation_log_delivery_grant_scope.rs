// SPDX-License-Identifier: CC0-1.0

//! WHICH resource an execution role's logs grant has to be scoped to for an invocation's log to
//! be delivered.
//!
//! RULE: Lambda makes each of an invocation's log writes on the resource THAT call is made on —
//! the function's own log group for the group-level create, and a stream of that group for the
//! calls that open and write one — and judges it against the execution role's policies over
//! every ARN form that names that resource: a log group is named both on its own
//! (`arn:<partition>:logs:<region>:<account>:log-group:<name>`) and together with everything
//! under it (the same ARN with `:*`), and a grant on a group is a grant on the streams it holds.
//! So a least-privilege role whose logs statement is scoped to the function's own log group, or
//! to a stream ARN inside it, delivers that function's log exactly as a wildcard grant does —
//! while a statement scoped to ANOTHER group names none of those resources and delivers nothing
//! to this one, which is what makes the scope of such a grant worth anything.
//!
//! The rows differ along what the rule generalises over: the FORM the role's one logs statement
//! names its resource in (the group on its own, the group with everything under it, a stream ARN
//! inside it, the group beside its streams — the pair AWS's own least-privilege example writes —
//! and a prefix wildcard above the group) and, as the negative control the security property
//! rests on, the same forms pointed at ANOTHER group.
//!
//! The group is created out of band in every row, and no row's role carries
//! `logs:CreateLogGroup`: what is under test is the scope the stream writes are judged against,
//! not whether the group can be brought into being — that is
//! [`crate::invocation_log_group_lazy_creation`]'s rule. What a delivery IS, and which of the
//! three writes an unscoped role allows, is [`crate::invocation_log_delivery`]'s, whose harness
//! this suite drives so the two cannot drift.
//!
//! Every row drives real HTTP through the production `MultiServiceRouter` with Lambda,
//! CloudWatch Logs and IAM mounted on ONE engine, and reads the delivery back through CloudWatch
//! Logs' own API.
//!
//! Every test here RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use serde_json::{json, Value};

use crate::event_source_mapping_role_access::given_role;
use crate::invocation_log_delivery::{
    create_function, emulator, logs, searched, streams, Created, NODE_RUNTIME,
};

/// The Region every request of this suite is signed for, which is the Region the ARNs its
/// statements are written with name.
const REGION: &str = "us-east-1";

/// The two calls that open and write an invocation's log stream — the ones whose scope this
/// suite is about. `logs:CreateLogGroup` is deliberately absent: every row's group is there
/// already.
const STREAM_WRITES: [&str; 2] = ["logs:CreateLogStream", "logs:PutLogEvents"];

/// The line the platform closes every run's log with, which is the part of the log the handler
/// did not write: a row that delivers carries it beside the handler's own output.
const REPORT_PREFIX: &str = "REPORT RequestId: ";

/// A log group of ANOTHER function, used by the rows whose grant points somewhere else.
const ANOTHER_GROUP: &str = "/aws/lambda/somewhere-else";

/// The ARN of the log group `group`: the group ON ITS OWN, as CloudWatch Logs reports it under
/// `LogGroup$logGroupArn`.
fn group_arn(group: &str) -> String {
    format!(
        "arn:aws:logs:{REGION}:{}:log-group:{group}",
        engine::emulator_account_id()
    )
}

/// The ARN of that group TOGETHER WITH everything under it — "this version of the ARN includes
/// a trailing :* after the log group name" — which is the form a client reads off
/// `LogGroup$arn`.
fn group_arn_with_everything_under_it(group: &str) -> String {
    format!("{}:*", group_arn(group))
}

/// The ARN of the streams of that group, which is the resource a write of one event is made on.
fn streams_arn(group: &str) -> String {
    format!("{}:log-stream:*", group_arn(group))
}

/// One row: how the role's one logs statement names the resource it is scoped to, and whether
/// that leaves the invocation's log in the function's own group.
struct Scope {
    case: &'static str,
    /// The resources that statement names, built from the function's own log group name.
    resources: fn(&str) -> Vec<String>,
    /// Whether the run's lines have to be in that group afterwards.
    delivers: bool,
}

fn scope_rows() -> Vec<Scope> {
    vec![
        Scope {
            case: "scoped to the function's own log group",
            resources: |group| vec![group_arn(group)],
            delivers: true,
        },
        Scope {
            case: "scoped to that group with everything under it",
            resources: |group| vec![group_arn_with_everything_under_it(group)],
            delivers: true,
        },
        Scope {
            case: "scoped to a stream ARN inside that group",
            resources: |group| vec![streams_arn(group)],
            delivers: true,
        },
        Scope {
            case: "scoped to the group beside the streams inside it",
            resources: |group| vec![group_arn(group), streams_arn(group)],
            delivers: true,
        },
        Scope {
            case: "scoped to a prefix wildcard above that group",
            resources: |_| {
                vec![format!(
                    "arn:aws:logs:{REGION}:{}:log-group:/aws/lambda/*",
                    engine::emulator_account_id()
                )]
            },
            delivers: true,
        },
        Scope {
            case: "scoped to another group",
            resources: |_| vec![group_arn(ANOTHER_GROUP)],
            delivers: false,
        },
        Scope {
            case: "scoped to the streams inside another group",
            resources: |_| vec![streams_arn(ANOTHER_GROUP)],
            delivers: false,
        },
    ]
}

/// The role's one logs statement: the two stream writes, on the resources the row names.
fn statement(resources: &[String]) -> Value {
    json!([{
        "Effect": "Allow",
        "Action": STREAM_WRITES,
        "Resource": resources,
    }])
}

/// A grant scoped to the function's own log group — in any form that names it — delivers that
/// function's log, and one scoped to another group delivers nothing to it.
#[tokio::test]
async fn the_scope_of_the_logs_grant_decides_whether_the_functions_own_group_is_written() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    for (index, row) in scope_rows().iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let name = format!("log-scope-{index}");
        let group = format!("/aws/lambda/{name}");
        let marker = format!("scoped run {index}");
        // The group is the client's, created before the function runs — the least-privilege
        // shape, where a role is granted writes on a group it did not have to create.
        logs(
            &router,
            case,
            "CreateLogGroup",
            &json!({ "logGroupName": group }),
        )
        .await;
        let resources = (row.resources)(&group);
        let role = given_role(
            &router,
            case,
            &format!("log-scope-grantee-{index}"),
            Some(statement(&resources)),
        )
        .await;
        create_function(
            &router,
            &Created {
                case,
                name: &name,
                source: &format!(
                    "exports.handler = async () => {{\n    console.log('{marker}');\n    return \
                     {{ ok: true }};\n}};"
                ),
                runtime: NODE_RUNTIME,
                role: &role,
                log_group: None,
            },
        )
        .await;

        // The invocation is answered whatever became of its log, and the run's own tail states
        // what the delivery had to carry.
        let (reported, _) = crate::invocation_log_delivery::invoke(&router, case, &name).await;
        assert!(
            reported.contains(&marker),
            "case {case:?}: expected the run's own line on the answer, got {reported:?}"
        );

        let held = searched(&router, case, &group).await;
        let wrote_its_output = held.iter().any(|line| line.contains(&marker));
        assert_eq!(
            wrote_its_output, row.delivers,
            "case {case:?}: expected the handler's output in {group:?}: {}, got {held:?}",
            row.delivers
        );
        let wrote_its_report = held.iter().any(|line| line.contains(REPORT_PREFIX));
        assert_eq!(
            wrote_its_report, row.delivers,
            "case {case:?}: expected the run's {REPORT_PREFIX:?} line in {group:?}: {}, got \
             {held:?}",
            row.delivers
        );
        // A grant that reaches the group opened a stream in it; one that does not left the
        // client's group exactly as it found it.
        let opened = streams(&router, case, &group).await;
        assert_eq!(
            !opened.is_empty(),
            row.delivers,
            "case {case:?}: expected a stream of the run in {group:?}: {}, got {opened:?}",
            row.delivers
        );
    }
}
