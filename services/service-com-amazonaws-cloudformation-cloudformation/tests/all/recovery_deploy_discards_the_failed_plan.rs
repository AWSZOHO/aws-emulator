// SPDX-License-Identifier: CC0-1.0

//! The RECOVERY deploy a client makes after a deployment whose execution did NOT carry its
//! change through, driven end to end over the awsQuery wire.
//!
//! RULE: `DeleteChangeSet` refuses a record that is a plan no longer — one CloudFormation has an
//! operation of its own in flight on (a creation still computing its plan, an execution being
//! applied to the stack right now), and the record of an execution CARRIED OUT onto a stack that
//! already existed — so a plan whose execution did NOT carry its change through is discarded like
//! any other plan, as is the plan of a stack's own creation once that creation has concluded, and
//! the name such a record deployed under is free for the next plan. A deployment tool therefore
//! plans every round under one fixed change-set name, tidying up the round before it first, and
//! the stack a failure was PARKED on (`DisableRollback`) takes that next plan: a
//! create whose resource failed is fixed forward to `UPDATE_COMPLETE` on the same stack record,
//! and an update whose resource failed rests in `UPDATE_FAILED` with what it had already applied
//! in place until a later round corrects it.
//!
//! Why it matters: a client that cannot discard the record of a deployment that FAILED cannot
//! plan the next deployment under the name it always plans under, so the recovery from a parked
//! failure — correct the template, deploy again — is unreachable and the half-built stack stays
//! parked for ever.
//!
//! The rows are the ROUNDS of such a deployment: they differ along what the rule generalises
//! over — the execution status the discarded record is in (`EXECUTE_FAILED` for a round whose
//! resource failed, `EXECUTE_COMPLETE` for one that deployed), the change-set type the round
//! plans under (`CREATE`, `UPDATE`), the stack status the round before it parked the stack in
//! (`CREATE_FAILED`, `CREATE_COMPLETE`, `UPDATE_FAILED`) and how many rounds share the one name.
//! The recorded flows this suite was written for are two of these rows.
//!
//! The resource that fails is one CLOUDFORMATION refuses itself: a second declaration asking for
//! the physical name a resource of the same stack already holds, which
//! `kept_collision_event_reason.rs` owns the REASON of. What is new here is the round AFTER such
//! a failure. `executed_plan_discarded_each_deploy.rs` drives the same cycle over rounds that all
//! COMPLETE, and `change_set_status_refusals.rs` holds the delete's guard over every
//! `ExecutionStatus` the model declares.

use std::time::Duration;

use serde_json::{json, Map, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::{execution_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, awaiting_execution_status, create_change_set, delete_change_set,
    describe_change_set, settle_the_store, stack_once_settled,
};
use crate::executed_change_set_create_outcomes::execute_change_set;
use crate::harness::{call, member, refusal, router_with_engine, xml_text};
use crate::update_rollback_recovery::{parameter, parameter_value, template};

/// The ONE change-set name every round of the deployment plans under: "the name must be unique
/// among all change sets that are associated with the specified stack", so the name is free
/// again only once the round before it is done with its plan — by discarding its record, or by
/// carrying it out.
const DEPLOY_SET: &str = "deploy-change-set";

/// The logical id of the declaration that HOLDS the parameter name, and of the one that asks for
/// that same name a round later — the resource CloudFormation refuses.
const KEPT: &str = "Keep";
const COLLIDING: &str = "Bad";

/// The value the colliding declaration asks for. Nothing ever writes it: the collision is
/// refused before the owning service is asked, so a round that asserts the kept parameter's
/// value can tell the holder's write from the refused one's.
const NEVER_WRITTEN: &str = "the-second-declaration";

/// How long a round waits for the conclusion of the stack operation its execution started, and
/// for the stack to settle. Far longer than the spans this emulator gives a transition, so
/// neither a loaded nor a fast host can decide a case: what is asserted is the CONDITION, never
/// the time it took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// What one round's template declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plans {
    /// The kept parameter alone: a round nothing refuses.
    AChangeThatDeploys,
    /// The kept parameter beside a second declaration asking for the name it holds, which
    /// CloudFormation refuses itself — so the round's deployment fails on that resource while
    /// the change to the kept parameter stands.
    AResourceThatFails,
}

/// One round of the deployment: what it plans, and what its execution must leave behind.
struct Round {
    plans: Plans,
    /// `ChangeSetType`, exactly as `CreateChangeSet` carries it.
    change_set_type: &'static str,
    /// The value this round's template asks the kept parameter to carry, so each round is a real
    /// change against what the round before it left in force.
    value: &'static str,
    /// The `ExecutionStatus` the round's change set concludes in — which is also the status the
    /// NEXT round's delete has to accept.
    execution_settles_to: &'static str,
    /// The `StackStatus` the round's stack operation settles in.
    stack_settles_to: &'static str,
}

/// One row: a stack deployed round after round under the one change-set name.
struct Row {
    case: &'static str,
    stack: &'static str,
    rounds: &'static [Round],
}

/// The class the rule covers.
const ROWS: &[Row] = &[
    Row {
        case: "a create whose resource failed, parked, then the corrected redeploy",
        stack: "recovery-parked-create",
        rounds: &[
            Round {
                plans: Plans::AResourceThatFails,
                change_set_type: "CREATE",
                value: "v1",
                execution_settles_to: execution_status::EXECUTE_FAILED,
                stack_settles_to: status::CREATE_FAILED,
            },
            Round {
                plans: Plans::AChangeThatDeploys,
                change_set_type: "UPDATE",
                value: "v2",
                execution_settles_to: execution_status::EXECUTE_COMPLETE,
                stack_settles_to: status::UPDATE_COMPLETE,
            },
        ],
    },
    Row {
        case: "a deploy that completed, an update whose resource failed, then the correction",
        stack: "recovery-parked-update",
        rounds: &[
            Round {
                plans: Plans::AChangeThatDeploys,
                change_set_type: "CREATE",
                value: "v1",
                execution_settles_to: execution_status::EXECUTE_COMPLETE,
                stack_settles_to: status::CREATE_COMPLETE,
            },
            Round {
                plans: Plans::AResourceThatFails,
                change_set_type: "UPDATE",
                value: "v2",
                execution_settles_to: execution_status::EXECUTE_FAILED,
                stack_settles_to: status::UPDATE_FAILED,
            },
            Round {
                plans: Plans::AChangeThatDeploys,
                change_set_type: "UPDATE",
                value: "v3",
                execution_settles_to: execution_status::EXECUTE_COMPLETE,
                stack_settles_to: status::UPDATE_COMPLETE,
            },
        ],
    },
];

/// The parameter name every round of one row's stack declares.
fn kept_parameter(stack: &str) -> String {
    format!("/{stack}/keep")
}

/// One round's `Resources` section.
///
/// The colliding declaration states `DependsOn` the holder, so the holder is the resource that
/// gets the name and the collision is found against it whatever order the walk would otherwise
/// have taken the two declarations in.
fn resources(stack: &str, round: &Round) -> Value {
    let name = kept_parameter(stack);
    let mut declared = Map::new();
    declared.insert(KEPT.to_string(), parameter(&name, round.value));
    if round.plans == Plans::AResourceThatFails {
        let mut colliding = parameter(&name, NEVER_WRITTEN);
        colliding
            .as_object_mut()
            .expect("a resource declaration is an object")
            .insert("DependsOn".to_string(), json!(KEPT));
        declared.insert(COLLIDING.to_string(), colliding);
    }
    Value::Object(declared)
}

/// The `StackStatus` the stack reports right now, or `None` while no stack of that name is
/// there (the first round's, before its plan has brought one into existence).
async fn stack_status(router: &MultiServiceRouter, stack: &str) -> Option<String> {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    (code == 200).then(|| xml_text(&body, "StackStatus").unwrap_or_default())
}

/// Assert a read of `addressed` is answered the modelled not-found: what a record a delete has
/// discarded reads back as, and what a name an execution has retired addresses.
async fn assert_no_record_is_addressed(
    case: &str,
    router: &MultiServiceRouter,
    addressed: &str,
    stack: &str,
) {
    let (code, body) = describe_change_set(router, addressed, Some(stack)).await;
    assert_eq!(
        (code, refusal(&body).0),
        (404, "ChangeSetNotFound".to_string()),
        "case {case:?}: expected {addressed:?} to address no change set after the discard, got \
         {code} {body}"
    );
}

#[tokio::test]
async fn a_parked_deployment_is_discarded_and_the_name_carries_the_next_round() {
    for row in ROWS {
        let (router, engine) = router_with_engine();
        let name = kept_parameter(row.stack);
        // The ARN each round's record reported, so no round can be answered with another
        // round's plan.
        let mut arns: Vec<String> = Vec::new();
        let mut stack_id: Option<String> = None;

        for (index, round) in row.rounds.iter().enumerate() {
            let case = format!("{} (round {index})", row.case);

            // Every round after the first plans under the name the round before it deployed
            // under. The tool tidies that round's record up first: a plan whose execution did
            // not carry its change through is still the stack's, so the name reaches it and the
            // delete discards it, while a plan an execution CARRIED OUT was retired with that
            // execution — the name reaches nothing, the tidy-up takes nothing, and the record
            // stays under the ARN that names it on its own. Either way the name is free for this
            // round.
            if let Some(previous) = arns.last().cloned() {
                let previous_round = &row.rounds[index - 1];
                let carried_out = previous_round.execution_settles_to
                    == execution_status::EXECUTE_COMPLETE;
                let before = stack_status(&router, row.stack).await;
                let (code, body) = delete_change_set(&router, DEPLOY_SET, Some(row.stack)).await;
                assert_empty_delete_result(&case, code, &body);
                assert_no_record_is_addressed(&case, &router, DEPLOY_SET, row.stack).await;
                if carried_out {
                    let (code, body) = describe_change_set(&router, &previous, None).await;
                    assert_eq!(
                        (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                        (200, execution_status::EXECUTE_COMPLETE.to_string()),
                        "case {case:?}: the record of an execution that was carried out stays \
                         under its own ARN, got {code} {body}"
                    );
                } else {
                    assert_no_record_is_addressed(&case, &router, &previous, row.stack).await;
                }
                // Discarding a plan is not a change to the STACK: it rests exactly where the
                // round before it left it, which is what the next plan is computed against.
                let after = stack_status(&router, row.stack).await;
                assert_eq!(
                    after, before,
                    "case {case:?}: the discard must leave the stack where it was, got {after:?}"
                );
            }

            let mut planned_with = vec![
                member("ChangeSetType", round.change_set_type),
                member("TemplateBody", &template(resources(row.stack, round))),
            ];
            if round.plans == Plans::AResourceThatFails {
                // "Set to true to disable pre-deployment validations": where the stack ALREADY
                // holds the contested name, the pre-deployment stage would fail the change set
                // itself (`change_set_early_validation.rs` is the suite that holds it to that),
                // and what this suite is about is what a concluded EXECUTION leaves behind — so
                // the collision is left to the deployment, which is what the member is for.
                planned_with.push(member("DisableValidation", "true"));
            }
            let (code, created) =
                create_change_set(&router, row.stack, DEPLOY_SET, &planned_with).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the round must plan under the shared name, got {code} {created}"
            );
            settle_the_store(&router, &engine).await;

            let (code, planned) = describe_change_set(&router, DEPLOY_SET, Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the planned change set must be readable, got {code} {planned}"
            );
            assert_eq!(
                xml_text(&planned, "ExecutionStatus").as_deref(),
                Some(execution_status::AVAILABLE),
                "case {case:?}: expected a plan ready to execute, got {planned}"
            );
            let arn = xml_text(&planned, "ChangeSetId").unwrap_or_default();
            assert!(
                !arns.contains(&arn),
                "case {case:?}: expected a record of its own, got the ARN {arn:?} an earlier \
                 round already reported"
            );

            // `--no-rollback`: every round asks for a failure to be PARKED, which is what makes
            // the round after it a deployment onto a stack whose own operation failed.
            let (code, executed) = execute_change_set(
                &router,
                DEPLOY_SET,
                row.stack,
                &[member("DisableRollback", "true")],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: the round's plan must execute, got {code} {executed}"
            );
            awaiting_execution_status(
                &case,
                &router,
                &engine,
                &arn,
                round.execution_settles_to,
                SETTLE_DEADLINE,
            )
            .await;
            arns.push(arn);

            // What the round's execution left: the stack in the status its outcome decides, the
            // SAME stack record every round deployed onto, and the change the round carried in
            // force in the service that owns the resource — a parked failure keeps what it had
            // already applied.
            let settled = stack_once_settled(&case, &router, &engine, row.stack, SETTLE_DEADLINE)
                .await;
            assert_eq!(
                xml_text(&settled, "StackStatus").as_deref(),
                Some(round.stack_settles_to),
                "case {case:?}: expected the round to settle the stack in {}, got {settled}",
                round.stack_settles_to
            );
            let reported = xml_text(&settled, "StackId").unwrap_or_default();
            match &stack_id {
                None => stack_id = Some(reported),
                Some(first) => assert_eq!(
                    &reported, first,
                    "case {case:?}: every round must deploy onto the same stack record"
                ),
            }
            let value = parameter_value(&router, &name).await;
            assert_eq!(
                value.as_deref(),
                Some(round.value),
                "case {case:?}: expected Parameter Store to hold {:?} under {name:?}, got \
                 {value:?}",
                round.value
            );
        }
    }
}
