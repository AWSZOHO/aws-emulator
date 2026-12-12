// SPDX-License-Identifier: CC0-1.0

//! What a nested child stack's OWN terminal status is once its parent has finished rolling the
//! update back, end to end over the awsQuery wire.
//!
//! RULE: a stack that rolled its own failed update back holds the configuration in force before
//! that update — that is what `UPDATE_ROLLBACK_COMPLETE` says of it — and that is exactly the
//! configuration a parent's rollback puts back, so the parent asks such a child for nothing.
//! The child therefore keeps its own verdict: a nested stack whose update failed rests in
//! `UPDATE_ROLLBACK_COMPLETE`, with the resources and the outputs of the template it had, while
//! its parent rests in `UPDATE_ROLLBACK_COMPLETE` too. A child reporting `UPDATE_COMPLETE`
//! under a parent that rolled back would be announcing an update carried through on a stack
//! whose update failed, and a client polling the child — the documented way to follow a nested
//! failure — would read the deployment's verdict inverted.
//!
//! The rows differ along what the rule generalises over:
//!
//! * HOW FAR the child's own rollback has got when the parent's rollback reaches the child's
//!   resource, which is what a client's waiter decides by how often it looks: a waiter that
//!   looks often drives the hierarchy forward in small steps and the parent finds the child
//!   still undoing its update, while one that looks seldom lets the child's whole rollback fall
//!   due between two looks, so the parent finds it already undone. Neither may change the
//!   child's verdict.
//! * WHAT failed inside the child: a wait condition whose span runs out (the recorded shape of
//!   the defect — `AWS::CloudFormation::WaitCondition` with `Timeout` 1 and `Count` 1, which
//!   fails the child's own create of it), and a resource the OWNING service refuses to replace
//!   (a bucket renamed onto a name a client already holds, which Amazon S3 answers
//!   `BucketAlreadyOwnedByYou` for).

use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::harness::{call_in, member, router_with_engine, xml_text, xml_texts};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_resource_provisioning::s3;
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every stack here is deployed in.
///
/// Not North Virginia: a re-create of a bucket the account already owns is refused everywhere
/// else ("Amazon S3 returns this error in all Amazon Web Services Regions except in the North
/// Virginia Region" — `BucketAlreadyOwnedByYou`), which is what makes the renaming rows'
/// replacement a refusal at all.
const REGION: &str = "us-west-2";

/// How long a waiter here waits for a stack to settle before the suite calls it stuck: far
/// longer than the spans this emulator gives a stack's transitions, so a loaded host cannot
/// decide a row. What every row asserts is the CONDITION — a status that is not an operation in
/// flight — never the time it took.
const DEADLINE: Duration = Duration::from_secs(60);

/// The logical id every parent declares its nested stack under.
const CHILD: &str = "Child";

/// The output every child template publishes, and the value each revision publishes for it:
/// the pre-update value is what a rolled-back child still serves.
const OUTPUT: &str = "Version";
const BEFORE: &str = "v1";
const AFTER: &str = "v2";

/// What the child's update trips over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// A wait condition the child's update adds, whose span runs out with no signal sent.
    AnExpiredWait,
    /// A bucket the child's update renames onto a name a client already holds, which the
    /// owning service refuses to create.
    ARefusedReplacement,
}

/// One row: a parent stack with one nested child, what fails inside that child, and how often
/// the client's waiter looks while the hierarchy settles.
struct Row {
    case: &'static str,
    /// The prefix every stack, bucket and object name of the row is built from, so the rows
    /// share one router without colliding.
    name: &'static str,
    failure: Failure,
    /// How often the waiter looks. It is an INTERVAL, not a bound: a row's verdict is the
    /// status the stacks settle in, whenever they settle. Looking seldom is what lets the
    /// child's whole rollback fall due between two looks, which is the state the parent's own
    /// rollback then finds it in.
    looks_every: Duration,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a wait condition that ran out, a waiter that looks often",
            name: "nest-keep-wait-often",
            failure: Failure::AnExpiredWait,
            looks_every: Duration::from_millis(100),
        },
        Row {
            // The recorded shape of the defect: the child's own rollback has ended by the time
            // the parent puts its configuration back.
            case: "a wait condition that ran out, a waiter that looks seldom",
            name: "nest-keep-wait-seldom",
            failure: Failure::AnExpiredWait,
            looks_every: Duration::from_millis(1_500),
        },
        Row {
            case: "a replacement the owning service refused, a waiter that looks often",
            name: "nest-keep-bucket-often",
            failure: Failure::ARefusedReplacement,
            looks_every: Duration::from_millis(100),
        },
        Row {
            case: "a replacement the owning service refused, a waiter that looks seldom",
            name: "nest-keep-bucket-seldom",
            failure: Failure::ARefusedReplacement,
            looks_every: Duration::from_millis(1_500),
        },
    ]
}

/// The bucket a renaming row's child holds before its update, and the name a client holds
/// before the deployment ever runs — the one the rename collides with.
fn held_bucket(row: &Row) -> String {
    format!("{}-store", row.name)
}

/// See [`held_bucket`].
fn taken_bucket(row: &Row) -> String {
    format!("{}-taken", row.name)
}

/// The logical ids the child's template declares: the resource it keeps across both revisions,
/// the wait its update adds, and the bucket a renaming row's child holds.
const KEPT: &str = "Handle";
const ADDED: &str = "Fast";
const STORE: &str = "Data";

/// The staged object key one revision of a row's child template is submitted by.
fn child_key(row: &Row, revision: &str) -> String {
    format!("{}-child-{revision}.json", row.name)
}

/// The child's template, in the revision in force and in the one its parent's update states.
///
/// The row decides what the second revision trips over; each revision publishes its own output
/// value, so the output a settled child serves says WHICH revision is in force.
fn child_template(row: &Row, updated: bool) -> String {
    let mut resources = Map::new();
    match row.failure {
        Failure::AnExpiredWait => {
            resources.insert(
                KEPT.to_string(),
                json!({"Type": "AWS::CloudFormation::WaitConditionHandle"}),
            );
            if updated {
                resources.insert(
                    ADDED.to_string(),
                    json!({
                        "Type": "AWS::CloudFormation::WaitCondition",
                        "Properties": {
                            "Handle": {"Ref": KEPT},
                            // One second, with no signal ever sent: the wait runs out and
                            // fails the child's own create of it.
                            "Timeout": "1",
                            "Count": 1,
                        }
                    }),
                );
            }
        }
        Failure::ARefusedReplacement => {
            let bucket = if updated {
                taken_bucket(row)
            } else {
                held_bucket(row)
            };
            resources.insert(
                STORE.to_string(),
                json!({"Type": "AWS::S3::Bucket", "Properties": {"BucketName": bucket}}),
            );
        }
    }
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {OUTPUT: {"Value": if updated { AFTER } else { BEFORE }}},
    })
    .to_string()
}

/// The logical ids the child holds while the revision in force is the pre-update one.
fn kept_resources(row: &Row) -> Vec<String> {
    match row.failure {
        Failure::AnExpiredWait => vec![KEPT.to_string()],
        Failure::ARefusedReplacement => vec![STORE.to_string()],
    }
}

/// The parent's template: one nested stack addressing the revision this deployment deploys,
/// with the child's own output read back through `Fn::GetAtt` as the parent's.
fn parent_template(row: &Row, updated: bool) -> String {
    let revision = if updated { "v2" } else { "v1" };
    json!({
        "Resources": {
            CHILD: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(&child_key(row, revision))}
            }
        },
        "Outputs": {
            OUTPUT: {"Value": {"Fn::GetAtt": [CHILD, format!("Outputs.{OUTPUT}")]}}
        },
    })
    .to_string()
}

/// The whole `DescribeStacks` answer for one stack, as a client reads it.
async fn described(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call_in(
        router,
        REGION,
        "DescribeStacks",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
    );
    body
}

/// Poll one stack the way a client's waiter does, looking every `looks_every`, and answer the
/// `StackStatus` it SETTLED in — the first status that is not an operation in flight.
async fn settled(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    looks_every: Duration,
) -> String {
    let deadline = std::time::Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let reported = xml_text(&described(case, router, stack).await, "StackStatus")
            .unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return reported;
        }
        if seen.last().map(String::as_str) != Some(reported.as_str()) {
            seen.push(reported);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, saw {seen:?}"
        );
        tokio::time::sleep(looks_every).await;
    }
}

/// The stack id CloudFormation minted for the child, read the documented way: the
/// `PhysicalResourceId` of the parent's nested-stack resource.
async fn child_stack(case: &str, router: &MultiServiceRouter, parent: &str) -> String {
    let (code, body) = call_in(
        router,
        REGION,
        "DescribeStackResource",
        &[
            member("StackName", parent),
            member("LogicalResourceId", CHILD),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({parent}, {CHILD}) must answer 200, got {code} \
         {body}"
    );
    xml_text(&body, "PhysicalResourceId")
        .unwrap_or_else(|| panic!("case {case:?}: expected the child's stack id, got {body}"))
}

/// The `LogicalResourceId/ResourceStatus/ResourceStatusReason` of every event one stack
/// recorded — what a failed assertion names the deployment's own account of itself by.
async fn events(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, body) = call_in(
        router,
        REGION,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    crate::harness::xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            format!(
                "{}/{}/{}",
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// The logical ids one stack reports resources for, sorted.
async fn resources(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (code, body) = call_in(
        router,
        REGION,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources({stack}) must answer 200, got {code} {body}"
    );
    let mut held = xml_texts(&body, "LogicalResourceId");
    held.sort();
    held
}

/// The value one stack publishes under [`OUTPUT`].
///
/// Read as the pair of lists the answer carries them in: every output of these templates
/// publishes a value, so the two lists stand in step.
async fn published_output(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let body = described(case, router, stack).await;
    xml_texts(&body, "OutputKey")
        .into_iter()
        .zip(xml_texts(&body, "OutputValue"))
        .find(|(key, _)| key == OUTPUT)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

#[tokio::test]
async fn a_nested_child_keeps_the_rollback_status_its_own_failed_update_left() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in rows() {
        let case = row.case;
        if row.failure == Failure::ARefusedReplacement {
            // The name the rename collides with, taken by a client outside any stack.
            let taken = taken_bucket(&row);
            let created = s3(&router, "PUT", &format!("/{taken}"), b"").await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the bucket the rename collides with must be created first, got \
                 {} {}",
                created.status, created.body
            );
        }
        stage(&router, &child_key(&row, "v1"), &child_template(&row, false)).await;
        stage(&router, &child_key(&row, "v2"), &child_template(&row, true)).await;

        let (code, body) = call_in(
            &router,
            REGION,
            "CreateStack",
            &[
                member("StackName", row.name),
                member("TemplateBody", &parent_template(&row, false)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let created = settled(case, &router, row.name, row.looks_every).await;
        assert_eq!(
            created,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the parent and its child created, got {created:?} with the \
             events {:?}",
            events(&router, row.name).await
        );
        let child = child_stack(case, &router, row.name).await;

        let (code, body) = call_in(
            &router,
            REGION,
            "UpdateStack",
            &[
                member("StackName", row.name),
                member("TemplateBody", &parent_template(&row, true)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );

        // The parent's own verdict: a child that did not come up is its failure.
        let parent = settled(case, &router, row.name, row.looks_every).await;
        assert_eq!(
            parent,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the parent to roll back, got {parent:?} with the events \
             {:?}",
            events(&router, row.name).await
        );

        // The child's own verdict, read AFTER its parent finished: the put-back asked it for
        // nothing, so the status its own failed update left is the status it still reports.
        let settled_child = settled(case, &router, &child, row.looks_every).await;
        assert_eq!(
            settled_child,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the child to keep the status its own failed update left, \
             got {settled_child:?} with the events {:?}",
            events(&router, &child).await
        );

        // ...and the configuration in force under that status is the pre-update one: the
        // resources of the template the child had, and the output it published for it.
        let held = resources(case, &router, &child).await;
        assert_eq!(
            held,
            kept_resources(&row),
            "case {case:?}: expected the rolled-back child to hold {:?}, got {held:?}",
            kept_resources(&row)
        );
        let published = published_output(case, &router, &child).await;
        assert_eq!(
            published, BEFORE,
            "case {case:?}: expected the rolled-back child to publish {BEFORE:?}, got \
             {published:?}"
        );
        // ...which is what the parent reads off it through `Fn::GetAtt`.
        let parent_output = published_output(case, &router, row.name).await;
        assert_eq!(
            parent_output, BEFORE,
            "case {case:?}: expected the parent to publish the rolled-back child's {BEFORE:?}, \
             got {parent_output:?}"
        );
    }
}
