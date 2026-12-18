// SPDX-License-Identifier: CC0-1.0

//! The deploy CYCLE a deployment tool repeats against a stack whose template declares NESTED
//! stacks: plan the whole hierarchy under one fixed change-set name, execute that plan, then
//! discard the change set the deploy just executed and plan the next deployment under the very
//! same name.
//!
//! RULE: `DeleteChangeSet` discards the change-set RECORD its request addressed whenever
//! CloudFormation has no operation of its own in flight on it — a record whose execution has
//! already CONCLUDED among them — together with every nested change set of the hierarchy below
//! it, and answers the operation's own empty result (HTTP 200, the `DeleteChangeSetResponse`
//! envelope, no member of its own). The stacks that execution changed are not touched, so no
//! stack of the hierarchy reports a change set any more, the name the discarded plan deployed
//! under is free for the next plan, and the next round updates the same stacks and the same
//! resources again.
//!
//! The rows differ along what the rule generalises over: the DEPTH of the hierarchy the delete
//! discards (a child of the root, and a grandchild one level below it) and the two forms
//! `ChangeSetName` admits for the executed record (its own ARN, and the name it deployed under
//! beside its stack). Each row runs the cycle twice, so the round a deployment tool diverged on
//! is one row of that table too.
//!
//! `change_set_status_refusals.rs` holds the same guard over every `ExecutionStatus` the model
//! declares and `executed_plan_discarded_each_deploy.rs` over the repeated cycle on a FLAT
//! stack; this suite is the hierarchy — the nested records the delete has to take with the root,
//! and the redeployment of every level under the freed name.
//!
//! Nothing is waited out: every status this emulator makes due at an instant is polled for until
//! it holds.

use std::time::Duration;

use serde_json::json;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status, status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    awaiting_execution_status, create_change_set, delete_change_set, describe_change_set,
    execute_change_set, settle_the_store,
};
use crate::harness::{
    call, create_stack, member, physical_resource_id, refusal, router_with_engine, xml_blocks,
    xml_text, xml_texts,
};
use crate::nested_change_set_execution::{
    leaf_topic_arn, settled_hierarchy, topic_attribute, LEAF_LOGICAL_ID,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::template_by_reference::{create_staging_bucket, stage};

/// The logical id the ROOT stack declares its nested stack under.
const CHILD_LOGICAL_ID: &str = "Child";

/// The parameter the root template takes the child's template URL as.
const CHILD_URL_PARAMETER: &str = "ChildTemplateUrl";

/// The parameter every level passes the leaf topic's name down through, so the topic keeps one
/// name across every revision and each round's change is a property change rather than a
/// replacement.
const TOPIC_NAME_PARAMETER: &str = "TopicName";

/// The ONE change-set name every round of the deployment plans under, as a deployment tool
/// does: "the name must be unique among all change sets that are associated with the specified
/// stack", so the name is free again only once the round before it is done with it.
const DEPLOY_SET: &str = "deploy-change-set";

/// The topic property each revision declares: the deployed one, then one per round of the
/// cycle. `DisplayName` is settable on a live topic (`SetTopicAttributesInput$AttributeName`
/// documents it among the names it writes), so every round's change is an in-place `Modify`.
const DISPLAY_NAMES: [&str; 3] = [
    "the deployed revision",
    "the first redeployment",
    "the second redeployment",
];

/// How long a round waits for the change set to report the conclusion of the stack operation
/// its execution started. Far longer than the spans this emulator gives a transition, so
/// neither a loaded nor a fast host can decide a case: what is asserted is the CONDITION,
/// never the time it took.
const EXECUTION_DEADLINE: Duration = Duration::from_secs(180);

/// How a request addresses the executed record it is about: the two forms `ChangeSetName`
/// admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    /// The executed record's own ARN, which names it on its own.
    Arn,
    /// The name the plan deployed under, with the stack it belonged to beside it.
    NameAndStack,
}

/// The leaf template: one topic, named by the parameter the stack above passes down, carrying
/// the `DisplayName` this revision declares.
fn leaf_template(display_name: &str) -> String {
    json!({
        "Parameters": {TOPIC_NAME_PARAMETER: {"Type": "String"}},
        "Resources": {
            LEAF_LOGICAL_ID: {
                "Type": "AWS::SNS::Topic",
                "Properties": {
                    "TopicName": {"Ref": TOPIC_NAME_PARAMETER},
                    "DisplayName": display_name,
                },
            }
        },
    })
    .to_string()
}

/// A template whose one resource is a nested stack at `template_url`, passing the topic name
/// it was given straight down — the shape of every level between the root and the leaf.
fn wrapping_template(logical_id: &str, template_url: &str) -> String {
    json!({
        "Parameters": {TOPIC_NAME_PARAMETER: {"Type": "String"}},
        "Resources": {
            logical_id: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {
                    "TemplateURL": template_url,
                    "Parameters": {TOPIC_NAME_PARAMETER: {"Ref": TOPIC_NAME_PARAMETER}},
                },
            }
        },
    })
    .to_string()
}

/// The root template: one nested stack whose `TemplateURL` is a PARAMETER's value, so each
/// round repoints the hierarchy at the revision it deploys.
fn root_template() -> String {
    json!({
        "Parameters": {
            CHILD_URL_PARAMETER: {"Type": "String"},
            TOPIC_NAME_PARAMETER: {"Type": "String"},
        },
        "Resources": {
            CHILD_LOGICAL_ID: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {
                    "TemplateURL": {"Ref": CHILD_URL_PARAMETER},
                    "Parameters": {TOPIC_NAME_PARAMETER: {"Ref": TOPIC_NAME_PARAMETER}},
                },
            }
        },
    })
    .to_string()
}

/// The `Parameters` members an SDK sends for the values a round states.
fn parameters(values: &[(&str, &str)]) -> Vec<(String, String)> {
    values
        .iter()
        .enumerate()
        .flat_map(|(index, (key, value))| {
            let position = index + 1;
            [
                member(&format!("Parameters.member.{position}.ParameterKey"), key),
                member(
                    &format!("Parameters.member.{position}.ParameterValue"),
                    value,
                ),
            ]
        })
        .collect()
}

/// One row: how deep the hierarchy the cycle deploys is, and how each round's delete addresses
/// the record of the execution it discards.
struct Row {
    case: &'static str,
    /// The root stack's name, which every stack of its hierarchy is named under and which the
    /// row's staged keys are prefixed with.
    stack: &'static str,
    /// How many `AWS::CloudFormation::Stack` levels sit between the root stack and the topic:
    /// 1 is a child of the root, 2 a grandchild.
    depth: usize,
    addressed_by: AddressedBy,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a child of the root, the executed record addressed by its own ARN",
            stack: "nested-redeploy-arn",
            depth: 1,
            addressed_by: AddressedBy::Arn,
        },
        Row {
            case: "a child of the root, addressed by the name it deployed under",
            stack: "nested-redeploy-named",
            depth: 1,
            addressed_by: AddressedBy::NameAndStack,
        },
        Row {
            case: "a grandchild two levels below the root, addressed by the name it deployed \
                   under",
            stack: "nested-redeploy-deep",
            depth: 2,
            addressed_by: AddressedBy::NameAndStack,
        },
    ]
}

/// The S3 key one revision of one level is staged under; level 0 is the leaf.
fn key(row: &Row, level: usize, revision: usize) -> String {
    format!("{}/{level}-{revision}.json", row.stack)
}

/// Stage every revision of every level of one row's hierarchy, and answer the `TemplateURL`
/// the ROOT addresses the level below it by, one per revision.
async fn stage_the_hierarchy(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    for (revision, display_name) in DISPLAY_NAMES.iter().enumerate() {
        stage(
            router,
            &key(row, 0, revision),
            &leaf_template(display_name),
        )
        .await;
        // Every level above the leaf WRAPS the one below it, so a level above it differs
        // between revisions exactly by the URL it addresses the level below with — which makes
        // each level's own change a plain `Modify` of a nested stack.
        for level in 1..row.depth {
            stage(
                router,
                &key(row, level, revision),
                &wrapping_template(
                    &format!("Level{level}"),
                    &staged_url(&key(row, level - 1, revision)),
                ),
            )
            .await;
        }
    }
    (0..DISPLAY_NAMES.len())
        .map(|revision| staged_url(&key(row, row.depth - 1, revision)))
        .collect()
}

/// Every NESTED change set of one hierarchy's plan, walked down from the root through the
/// change each level reports on the nested stack below it (`ResourceChange$ChangeSetId`, "the
/// change set ID of the nested change set").
async fn nested_change_set_ids(
    case: &str,
    router: &MultiServiceRouter,
    root_plan: &str,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut frontier = vec![root_plan.to_string()];
    while let Some(plan) = frontier.pop() {
        for change in xml_blocks(&plan, "ResourceChange") {
            if xml_text(&change, "ResourceType").as_deref() != Some(STACK_RESOURCE_TYPE) {
                continue;
            }
            let nested = xml_text(&change, "ChangeSetId").unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a nested-stack change to name its change set, got \
                     {change}"
                )
            });
            let (code, body) = describe_change_set(router, &nested, None).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the nested change set {nested} must be readable, got {code} \
                 {body}"
            );
            found.push(nested);
            frontier.push(body);
        }
    }
    found
}

/// The change sets one stack REPORTS as its own.
async fn listed_change_sets(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "ListChangeSets", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListChangeSets({stack}) must answer 200, got {code} {body}"
    );
    xml_texts(&body, "ChangeSetId")
}

/// Assert one answer is the delete's own EMPTY result: its envelope, a request id in it and no
/// error — the modelled `DeleteChangeSetOutput` declares no member at all
/// (`smithy_query(query="operation",operation="DeleteChangeSet")` reports `output: {}`).
fn assert_empty_result(case: &str, http_status: u16, body: &str) {
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected the delete to be answered, got {http_status} {body}"
    );
    assert!(
        body.contains("<DeleteChangeSetResponse"),
        "case {case:?}: expected the DeleteChangeSetResponse envelope, got {body:?}"
    );
    assert!(
        !xml_text(body, "RequestId").unwrap_or_default().is_empty(),
        "case {case:?}: expected the envelope to carry a RequestId, got {body:?}"
    );
    assert!(
        !body.contains("<Error>"),
        "case {case:?}: an answered call carries no error element, got {body:?}"
    );
}

/// RULE (above): the record of a hierarchy's executed change set is discarded with the nested
/// change sets below it, and the name it deployed under carries the next round of the cycle.
#[tokio::test]
async fn a_hierarchys_executed_change_set_is_discarded_and_its_name_redeployed() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in rows() {
        let case = row.case;
        let topic = format!("{}-topic", row.stack);
        let urls = stage_the_hierarchy(&router, &row).await;

        // The hierarchy is deployed first, with the deployed revision in force.
        let (code, body) = create_stack(
            &router,
            row.stack,
            &root_template(),
            &parameters(&[
                (CHILD_URL_PARAMETER, &urls[0]),
                (TOPIC_NAME_PARAMETER, &topic),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the root stack must be created, got {code} {body}"
        );
        let settled = settled_hierarchy(case, &router, &engine, row.stack).await;
        assert!(
            settled
                .iter()
                .all(|(_, reported)| reported == status::CREATE_COMPLETE),
            "case {case:?}: every stack of the hierarchy must deploy, got {settled:?}"
        );
        assert_eq!(
            settled.len(),
            row.depth + 1,
            "case {case:?}: expected one stack per level of the hierarchy, got {settled:?}"
        );

        // What the hierarchy holds before any round: the nested stack's identity, the topic's
        // identity and the property the deployed revision declared.
        let child_before = physical_resource_id(&router, case, row.stack, CHILD_LOGICAL_ID).await;
        let topic_arn = leaf_topic_arn(case, &router, &settled).await;
        let held = topic_attribute(case, &router, &topic_arn, "DisplayName").await;
        assert_eq!(
            held, DISPLAY_NAMES[0],
            "case {case:?}: expected Amazon SNS to hold the deployed DisplayName, got {held:?}"
        );

        // ...and then the cycle, twice, every round planning under the SAME change-set name:
        // the round before it executed a plan under that name and discarded the record of that
        // execution, which is the only thing that frees the name.
        for round in 1..DISPLAY_NAMES.len() {
            let case = format!("{case} / round {round}");
            let case = case.as_str();
            let members = [
                vec![
                    member("ChangeSetType", "UPDATE"),
                    member("IncludeNestedStacks", "true"),
                    member("UsePreviousTemplate", "true"),
                ],
                parameters(&[
                    (CHILD_URL_PARAMETER, &urls[round]),
                    (TOPIC_NAME_PARAMETER, &topic),
                ]),
            ]
            .concat();
            let (code, body) = create_change_set(&router, row.stack, DEPLOY_SET, &members).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the round must plan under the name the round before it deployed \
                 under, got {code} {body}"
            );
            settle_the_store(&router, &engine).await;
            let (code, planned) = describe_change_set(&router, DEPLOY_SET, Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeChangeSet must answer 200, got {code} {planned}"
            );
            assert_eq!(
                xml_text(&planned, "Status").as_deref(),
                Some(change_set_status::CREATE_COMPLETE),
                "case {case:?}: the root change set must complete, got {planned}"
            );
            let root_id = xml_text(&planned, "ChangeSetId").unwrap_or_else(|| {
                panic!("case {case:?}: a described change set carries its ARN, got {planned}")
            });
            let nested_ids = nested_change_set_ids(case, &router, &planned).await;
            assert_eq!(
                nested_ids.len(),
                row.depth,
                "case {case:?}: expected one nested change set per level below the root, got \
                 {nested_ids:?}"
            );

            // The round executes its plan and waits for the execution to CONCLUDE, which is the
            // state the record is in when the next round comes to discard it.
            let (code, body) = execute_change_set(&router, DEPLOY_SET, Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: ExecuteChangeSet must be accepted, got {code} {body}"
            );
            awaiting_execution_status(
                case,
                &router,
                &engine,
                &root_id,
                execution_status::EXECUTE_COMPLETE,
                EXECUTION_DEADLINE,
            )
            .await;
            let settled = settled_hierarchy(case, &router, &engine, row.stack).await;
            let root = settled
                .iter()
                .find(|(name, _)| name == row.stack)
                .map(|(_, reported)| reported.clone())
                .unwrap_or_default();
            assert_eq!(
                root,
                status::UPDATE_COMPLETE,
                "case {case:?}: expected the root stack to complete its update, got {root:?} \
                 with the hierarchy {settled:?}"
            );
            assert!(
                settled
                    .iter()
                    .all(|(_, reported)| !reported.contains("ROLLBACK")),
                "case {case:?}: a previewed in-place change rolls nothing back, got {settled:?}"
            );
            let applied = topic_attribute(case, &router, &topic_arn, "DisplayName").await;
            assert_eq!(
                applied, DISPLAY_NAMES[round],
                "case {case:?}: expected Amazon SNS to hold this round's DisplayName, got \
                 {applied:?}"
            );

            // The round is done with the plan it executed, so it discards that record — which
            // CloudFormation answers with the operation's own empty result, whichever form the
            // request addressed the record by.
            let (addressed, stack) = match row.addressed_by {
                AddressedBy::Arn => (root_id.as_str(), None),
                AddressedBy::NameAndStack => (DEPLOY_SET, Some(row.stack)),
            };
            let (code, body) = delete_change_set(&router, addressed, stack).await;
            assert_empty_result(case, code, &body);

            // The record is gone, and so is every nested change set of the hierarchy below it:
            // each reads back as the modelled not-found and no stack of the hierarchy reports a
            // change set any more.
            for discarded in std::iter::once(&root_id).chain(nested_ids.iter()) {
                let (code, body) = describe_change_set(&router, discarded, None).await;
                assert_eq!(
                    (code, refusal(&body)),
                    (
                        404,
                        (
                            "ChangeSetNotFound".to_string(),
                            format!("ChangeSet [{discarded}] does not exist"),
                        ),
                    ),
                    "case {case:?}: expected the discarded record to read back as absent, got \
                     {code} {body}"
                );
            }
            for (stack_name, _) in &settled {
                let listed = listed_change_sets(case, &router, stack_name).await;
                assert!(
                    listed.is_empty(),
                    "case {case:?}: expected {stack_name} to report no change set once the \
                     hierarchy's plan was discarded, got {listed:?}"
                );
            }

            // ...and the delete took nothing but the change set: the stacks the execution
            // changed keep the identities and the state that execution left them with.
            let child_after =
                physical_resource_id(&router, case, row.stack, CHILD_LOGICAL_ID).await;
            assert_eq!(
                child_after, child_before,
                "case {case:?}: discarding a change set replaces no nested stack, got \
                 {child_after:?} against {child_before:?}"
            );
            let topic_after = leaf_topic_arn(case, &router, &settled).await;
            assert_eq!(
                topic_after, topic_arn,
                "case {case:?}: discarding a change set replaces no topic, got {topic_after:?} \
                 against {topic_arn:?}"
            );
            let held = topic_attribute(case, &router, &topic_arn, "DisplayName").await;
            assert_eq!(
                held, DISPLAY_NAMES[round],
                "case {case:?}: discarding a change set leaves the applied property in force, \
                 got {held:?}"
            );
        }
    }
}
