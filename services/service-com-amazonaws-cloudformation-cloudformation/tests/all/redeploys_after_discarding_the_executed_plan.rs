// SPDX-License-Identifier: CC0-1.0

//! The deploy loop a tool runs against a stack it already deployed: discard the plan the last
//! deploy carried out, plan the next one under the SAME change-set name, execute it, and read
//! the stack back.
//!
//! RULE: `DeleteChangeSet` discards a PLAN, not the stack. The plan of the stack's own CREATION
//! is discarded once its execution has concluded — the call is answered HTTP 200 with the empty
//! `DeleteChangeSetResult` and the name it was created under addresses no plan afterwards — while
//! the record of an execution carried out onto a stack that already existed is a plan no longer
//! and the call is refused on the `ExecutionStatus` it is in. Neither answer touches the stack:
//! it keeps exactly the configuration its execution left in force, and the name is free for the
//! next plan either way, because the execution carried the last one out. So the next plan under
//! that name resolves `Parameter$UsePreviousValue` — "during a stack update, use the existing
//! parameter value that the stack is using for a given parameter key" — against the values the
//! LAST execution deployed, and every deploy's `Outputs` are the ones its own parameter values
//! resolve to.
//!
//! The rounds below are the table: one `CREATE` deploy followed by three `UPDATE` deploys under
//! one name, so the rule is held over a name re-used more than once, over both change-set types,
//! and over each form an entry of `Parameters` takes — a stated value, a value asked for with
//! `UsePreviousValue`, and both forms side by side in one request — with the stack read back
//! after the delete as well as after the deploy, so a delete that took anything of the stack
//! with it would show.
//!
//! The rounds below are the table: one `CREATE` deploy followed by three `UPDATE` deploys under
//! one name, so the rule is held over a name re-used more than once, over both change-set types,
//! and over each form an entry of `Parameters` takes — a stated value, a value asked for with
//! `UsePreviousValue`, and both forms side by side in one request — with the stack read back
//! after the delete as well as after the deploy, so a delete that took anything of the stack
//! with it would show.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::{execution_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, assert_refused_delete, awaiting_execution_status,
    create_change_set, delete_change_set, describe_change_set, execute_change_set,
    settle_the_store, stack_once_settled,
};
use crate::harness::{member, router_with_engine, refusal, xml_blocks, xml_text};

/// The ONE change-set name every round of the deployment plans under, the way a deployment tool
/// names the plan of every deploy of one stack.
const DEPLOY_SET: &str = "deploy-change-set";

/// How long a round waits for a transition this emulator owes, and far longer than the span it
/// gives one: what every case asserts is the CONDITION, never how long the host took to reach
/// it.
const DEADLINE: Duration = Duration::from_secs(180);

/// The template every round deploys: two parameters the deployed resource and the stack's own
/// outputs read, so a round's parameter values are observable both as the stack's `Parameters`
/// and as the `Outputs` a client reads after the deploy.
const TEMPLATE: &str = r#"{"Parameters":{"Stage":{"Type":"String"},
    "Retention":{"Type":"String"}},
  "Resources":{"Topic":{"Type":"AWS::SNS::Topic",
    "Properties":{"DisplayName":{"Ref":"Stage"}}}},
  "Outputs":{"DeployedStage":{"Value":{"Ref":"Stage"}},
    "DeployedRetention":{"Value":{"Ref":"Retention"}}}}"#;

/// How one entry of a round's `Parameters` states the value for its key.
#[derive(Debug, Clone, Copy)]
enum Restated {
    /// `ParameterValue`: the value this round states for the key.
    To(&'static str),
    /// `UsePreviousValue`: the key is restated and its value left as the stack holds it.
    ThePreviousValue,
}

/// One round of the deploy loop: what its plan states for each parameter, and the values the
/// stack must report once that plan has been executed.
struct Round {
    case: &'static str,
    /// `CREATE` for the deploy that brings the stack into existence, `UPDATE` for every later
    /// one.
    change_set_type: &'static str,
    stated: &'static [(&'static str, Restated)],
    /// The `(Stage, Retention)` values in force after this round deployed, which are also the
    /// values its outputs resolve to.
    deployed: (&'static str, &'static str),
    /// The status the stack reports once this round's execution has concluded.
    stack_status: &'static str,
}

/// The rounds, in the order one deploy loop runs them. Every round changes at least one value,
/// so each plan is a real change against what the round before it left in force.
fn rounds() -> Vec<Round> {
    vec![
        Round {
            case: "the first deploy, which brings the stack into existence",
            change_set_type: "CREATE",
            stated: &[
                ("Stage", Restated::To("alpha")),
                ("Retention", Restated::To("7")),
            ],
            deployed: ("alpha", "7"),
            stack_status: status::CREATE_COMPLETE,
        },
        Round {
            case: "one value restated beside one asked for with UsePreviousValue",
            change_set_type: "UPDATE",
            stated: &[
                ("Stage", Restated::To("beta")),
                ("Retention", Restated::ThePreviousValue),
            ],
            deployed: ("beta", "7"),
            stack_status: status::UPDATE_COMPLETE,
        },
        Round {
            case: "the other parameter restated, the first asked for with UsePreviousValue",
            change_set_type: "UPDATE",
            stated: &[
                ("Stage", Restated::ThePreviousValue),
                ("Retention", Restated::To("30")),
            ],
            deployed: ("beta", "30"),
            stack_status: status::UPDATE_COMPLETE,
        },
        Round {
            case: "every value restated",
            change_set_type: "UPDATE",
            stated: &[
                ("Stage", Restated::To("gamma")),
                ("Retention", Restated::To("90")),
            ],
            deployed: ("gamma", "90"),
            stack_status: status::UPDATE_COMPLETE,
        },
    ]
}

/// The `Parameters` members one round sends, indexed from 1 as an AWS SDK sends them.
fn parameter_members(stated: &[(&str, Restated)]) -> Vec<(String, String)> {
    let mut members = Vec::new();
    for (index, (key, how)) in stated.iter().enumerate() {
        let position = index + 1;
        members.push(member(
            &format!("Parameters.member.{position}.ParameterKey"),
            key,
        ));
        match how {
            Restated::To(value) => members.push(member(
                &format!("Parameters.member.{position}.ParameterValue"),
                value,
            )),
            Restated::ThePreviousValue => members.push(member(
                &format!("Parameters.member.{position}.UsePreviousValue"),
                "true",
            )),
        }
    }
    members
}

/// The `(Key, Value)` pairs one `<Parameters>` or `<Outputs>` list of a `DescribeStacks` answer
/// reports, read out of the list's own block so a sibling list's members cannot be swept up
/// with them.
fn reported_pairs(body: &str, list: &str, key_tag: &str, value_tag: &str) -> Vec<(String, String)> {
    xml_blocks(body, list)
        .iter()
        .flat_map(|block| xml_blocks(block, "member"))
        .filter_map(|entry| {
            Some((
                xml_text(&entry, key_tag)?,
                xml_text(&entry, value_tag).unwrap_or_default(),
            ))
        })
        .collect()
}

/// The stack's `Parameters`, sorted by key so a case asserts WHICH values are in force rather
/// than the order the answer happens to list them in.
fn reported_parameters(body: &str) -> Vec<(String, String)> {
    let mut pairs = reported_pairs(body, "Parameters", "ParameterKey", "ParameterValue");
    pairs.sort();
    pairs
}

/// The stack's `Outputs`, sorted by key for the same reason.
fn reported_outputs(body: &str) -> Vec<(String, String)> {
    let mut pairs = reported_pairs(body, "Outputs", "OutputKey", "OutputValue");
    pairs.sort();
    pairs
}

/// The `(Stage, Retention)` values of a round as the stack reports them: its `Parameters`, and
/// the `Outputs` those values resolve to.
fn expected_parameters(deployed: (&str, &str)) -> Vec<(String, String)> {
    let mut pairs = vec![
        ("Retention".to_string(), deployed.1.to_string()),
        ("Stage".to_string(), deployed.0.to_string()),
    ];
    pairs.sort();
    pairs
}

fn expected_outputs(deployed: (&str, &str)) -> Vec<(String, String)> {
    let mut pairs = vec![
        ("DeployedRetention".to_string(), deployed.1.to_string()),
        ("DeployedStage".to_string(), deployed.0.to_string()),
    ];
    pairs.sort();
    pairs
}

/// `DescribeStacks` for a stack no operation is in flight on, asserted readable.
async fn settled(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stack: &str,
) -> String {
    stack_once_settled(case, router, engine, stack, DEADLINE).await
}

#[tokio::test]
async fn each_deploy_tidies_up_the_plan_the_last_one_executed_and_keeps_the_stacks_configuration() {
    let (router, engine) = router_with_engine();
    let stack = "redeployed-through-one-plan-name";
    // What the round before this one left in force, so the delete can be asserted to leave it
    // exactly there.
    let mut in_force: Option<(&str, &str)> = None;
    // Whether the plan the round before this one executed was the stack's own CREATION, which is
    // what decides whether its record is discardable.
    let mut last_deploy_created_the_stack = false;

    for round in rounds() {
        let case = round.case;

        // Every round after the first begins with the tidy-up delete of the plan the last one
        // carried out, which is the record that name addresses and which reports a CONCLUDED
        // execution. What that delete answers is what the plan WAS: the plan of the stack's own
        // creation is taken away, while the record of a change the stack's revision took is kept
        // and the call refused on the execution status it carried out in. Either way the name is
        // free for this round's plan, because the execution carried the last one out.
        if in_force.is_some() {
            let (code, described) = describe_change_set(&router, DEPLOY_SET, Some(stack)).await;
            assert_eq!(
                (
                    code,
                    xml_text(&described, "ExecutionStatus").unwrap_or_default()
                ),
                (200, execution_status::EXECUTE_COMPLETE.to_string()),
                "case {case:?}: the name must address the plan the last deploy carried out, got \
                 {code} {described}"
            );
            let addressed = xml_text(&described, "ChangeSetId").unwrap_or_default();
            let (code, body) = delete_change_set(&router, DEPLOY_SET, Some(stack)).await;
            if last_deploy_created_the_stack {
                assert_empty_delete_result(case, code, &body);
                let (code, body) = describe_change_set(&router, DEPLOY_SET, Some(stack)).await;
                assert_eq!(
                    (code, refusal(&body).0),
                    (404, "ChangeSetNotFound".to_string()),
                    "case {case:?}: the discarded record must leave the name addressing no \
                     change set, got {code} {body}"
                );
            } else {
                assert_refused_delete(case, code, &body, execution_status::EXECUTE_COMPLETE);
                let (code, body) = describe_change_set(&router, DEPLOY_SET, Some(stack)).await;
                assert_eq!(
                    (code, xml_text(&body, "ChangeSetId").unwrap_or_default()),
                    (200, addressed),
                    "case {case:?}: a refused delete must leave the record the name addresses \
                     exactly where it was, got {code} {body}"
                );
            }
        }

        // ...and neither the delete nor the refusal took anything of the STACK with it: whatever
        // the last deploy left in force is still what the stack reports.
        if let Some(previous) = in_force {
            let body = settled(case, &router, &engine, stack).await;
            assert_eq!(
                reported_parameters(&body),
                expected_parameters(previous),
                "case {case:?}: discarding the executed plan must leave the stack's parameters \
                 where the last deploy left them, got {body}"
            );
            assert_eq!(
                reported_outputs(&body),
                expected_outputs(previous),
                "case {case:?}: discarding the executed plan must leave the stack's outputs \
                 where the last deploy left them, got {body}"
            );
        }

        // The round's own plan, under the name the round before it deployed under.
        let mut members = vec![
            member("ChangeSetType", round.change_set_type),
            member("TemplateBody", TEMPLATE),
        ];
        members.extend(parameter_members(round.stated));
        let (code, body) = create_change_set(&router, stack, DEPLOY_SET, &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the round must plan under the freed name, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;
        let (code, described) = describe_change_set(&router, DEPLOY_SET, Some(stack)).await;
        assert_eq!(
            (
                code,
                xml_text(&described, "ExecutionStatus").unwrap_or_default()
            ),
            (200, execution_status::AVAILABLE.to_string()),
            "case {case:?}: expected a plan ready to execute, got {code} {described}"
        );
        let arn = xml_text(&described, "ChangeSetId")
            .unwrap_or_else(|| panic!("case {case:?}: a described change set carries its ARN"));

        let (code, body) = execute_change_set(&router, DEPLOY_SET, Some(stack)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the round's plan must execute, got {code} {body}"
        );
        awaiting_execution_status(
            case,
            &router,
            &engine,
            &arn,
            execution_status::EXECUTE_COMPLETE,
            DEADLINE,
        )
        .await;

        // The deploy happened, and what it deployed is what its own parameter values resolve
        // to — the restated ones, and the ones it asked for by the values the stack held.
        let body = settled(case, &router, &engine, stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").unwrap_or_default(),
            round.stack_status,
            "case {case:?}: expected the stack in {}, got {body}",
            round.stack_status
        );
        assert_eq!(
            reported_parameters(&body),
            expected_parameters(round.deployed),
            "case {case:?}: expected the values this round deployed, got {body}"
        );
        assert_eq!(
            reported_outputs(&body),
            expected_outputs(round.deployed),
            "case {case:?}: expected the outputs those values resolve to, got {body}"
        );
        in_force = Some(round.deployed);
        last_deploy_created_the_stack = round.change_set_type == "CREATE";
    }
}
