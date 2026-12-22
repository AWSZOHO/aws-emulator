// SPDX-License-Identifier: CC0-1.0

//! What `DeleteChangeSet` does with the record of an execution that was CARRIED OUT, driven the
//! whole way over the awsQuery wire for each way a change set comes about.
//!
//! RULE: **once a change set's execution has SETTLED, the record it leaves is CloudFormation's to
//! discard whatever the plan was and whatever that execution came to: `DeleteChangeSet` is
//! answered HTTP 200 with the empty `DeleteChangeSetResult`, a read of the record afterwards is
//! the modelled `ChangeSetNotFound`, and asking again is the same empty success. The delete takes
//! the record and nothing else.**
//!
//! The rows differ along what the rule generalises over — how the change set came about, which is
//! not the `ChangeSetType` string: a `CREATE` change set planned on a stack another `CREATE` left
//! in `REVIEW_IN_PROGRESS` still brings that stack into being, an `IMPORT` of resources into a
//! stack that is not there yet brings one into being too, and the same `IMPORT` against a stack
//! that already exists does not. One row in every other pair also sends the tidy-up under the name
//! the plan deployed under first: that execution retired the stack's change sets, so such a
//! request addresses no record — it is the empty success that takes nothing, and the record's own
//! ARN is what reaches it. One row states no `ChangeSetType` at all — "by default, CloudFormation
//! specifies UPDATE".
//!
//! `executed_change_set_delete_refusal.rs` drives the CREATE and UPDATE rows of this rule with
//! the execution still in flight as the refusing control, and `change_set_status_refusals.rs`
//! holds it over every `ExecutionStatus` the model declares; this suite is the one place the rule
//! is read against the way the change set came about rather than against the type it carries.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::execution_status;
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_import_and_drift::parameter_template;
use crate::change_set_lifecycle::{
    assert_empty_delete_result, awaiting_execution_status, create_change_set, delete_change_set,
    describe_change_set, execute_change_set, settle_the_store,
};
use crate::dynamic_references::put_parameter;
use crate::harness::{create_stack, member, refusal, router_with_engine, xml_text};

/// How long a row waits for the conclusion of the stack operation its execution started. Far
/// longer than the span this emulator gives any transition, so neither a loaded nor a fast host
/// can decide a row: what is asserted is the CONDITION, never the time it took.
const DEADLINE: Duration = Duration::from_secs(180);

/// The template the stacks of the non-importing rows carry, and the one their change sets plan.
const TOPIC: &str = r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"}}}"#;
const TOPIC_AND_GROUP: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"},"G":{"Type":"AWS::Logs::LogGroup"}}}"#;

/// How a row addresses the record of the execution: the record's own ARN, which reaches it, and
/// the name the plan deployed under, which the execution retired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    /// The record's own ARN, which names it on its own.
    Arn,
    /// The name it was created under, with the stack it belongs to beside it — sent first, and
    /// reaching nothing, before the ARN tidies the record away.
    NameAndStack,
}

/// How one row's change set comes about, which is what decides whether its executed record is
/// still CloudFormation's to discard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlannedAs {
    /// `ChangeSetType=CREATE` for a stack nothing has created yet.
    CreateOfANewStack,
    /// `ChangeSetType=CREATE` for a stack another `CREATE` change set left in review: the stack
    /// record is there, but nothing has brought it into existence yet.
    CreateOfAStackInReview,
    /// `ChangeSetType=UPDATE` for a stack that already carries a revision.
    UpdateOfAnExistingStack,
    /// No `ChangeSetType` at all: "By default, CloudFormation specifies UPDATE."
    DefaultedTypeOfAnExistingStack,
    /// `ChangeSetType=IMPORT` adopting a resource into a stack that is not there yet, which that
    /// change set brings into existence.
    ImportIntoANewStack,
    /// `ChangeSetType=IMPORT` adopting a resource into a stack that already exists.
    ImportIntoAnExistingStack,
}

/// One row: how the change set was planned, and the form the delete addresses the executed
/// record by.
struct Row {
    case: &'static str,
    stack: &'static str,
    planned_as: PlannedAs,
    addressed_by: AddressedBy,
}

const ROWS: &[Row] = &[
    Row {
        case: "a CREATE change set for a stack nothing had created",
        stack: "discard-create-new",
        planned_as: PlannedAs::CreateOfANewStack,
        addressed_by: AddressedBy::Arn,
    },
    Row {
        case: "a CREATE change set for a stack another plan left in review",
        stack: "discard-create-in-review",
        planned_as: PlannedAs::CreateOfAStackInReview,
        addressed_by: AddressedBy::NameAndStack,
    },
    Row {
        case: "an UPDATE change set for a stack that already carried a revision",
        stack: "discard-update-existing",
        planned_as: PlannedAs::UpdateOfAnExistingStack,
        addressed_by: AddressedBy::Arn,
    },
    Row {
        case: "a change set stating no ChangeSetType, which defaults to UPDATE",
        stack: "discard-defaulted-type",
        planned_as: PlannedAs::DefaultedTypeOfAnExistingStack,
        addressed_by: AddressedBy::NameAndStack,
    },
    Row {
        case: "an IMPORT change set that brought the stack into existence",
        stack: "discard-import-new",
        planned_as: PlannedAs::ImportIntoANewStack,
        addressed_by: AddressedBy::Arn,
    },
    Row {
        case: "an IMPORT change set into a stack that already existed",
        stack: "discard-import-existing",
        planned_as: PlannedAs::ImportIntoAnExistingStack,
        addressed_by: AddressedBy::NameAndStack,
    },
];

/// The name of the parameter a row's IMPORT adopts, one per row so no row adopts another's.
fn imported_parameter(stack: &str) -> String {
    format!("/{stack}/adopted")
}

/// The members `ResourcesToImport` takes for the one parameter an importing row adopts: "the key
/// is the name of one of the primary identifiers for the resource", which for
/// `AWS::SSM::Parameter` is its `Name`.
fn resources_to_import(name: &str) -> Vec<(String, String)> {
    vec![
        member("ResourcesToImport.member.1.ResourceType", "AWS::SSM::Parameter"),
        member("ResourcesToImport.member.1.LogicalResourceId", "Param"),
        member("ResourcesToImport.member.1.ResourceIdentifier.entry.1.key", "Name"),
        member(
            "ResourcesToImport.member.1.ResourceIdentifier.entry.1.value",
            name,
        ),
    ]
}

/// Bring the row's stack to the state its change set is planned against, and answer the members
/// that plan it.
async fn planned_with(
    row: &Row,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
) -> Vec<(String, String)> {
    let case = row.case;
    match row.planned_as {
        PlannedAs::CreateOfANewStack => vec![
            member("ChangeSetType", "CREATE"),
            member("TemplateBody", TOPIC),
        ],
        PlannedAs::CreateOfAStackInReview => {
            // The first CREATE change set brings the stack RECORD into existence in
            // REVIEW_IN_PROGRESS and is left unexecuted, so the row's own plan is still the one
            // that brings the stack itself into being.
            let (code, body) = create_change_set(
                router,
                row.stack,
                "left-in-review",
                &[
                    member("ChangeSetType", "CREATE"),
                    member("TemplateBody", TOPIC),
                ],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: the plan that puts the stack in review must be created, got \
                 {code} {body}"
            );
            settle_the_store(router, engine).await;
            vec![
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", TOPIC_AND_GROUP),
            ]
        }
        PlannedAs::UpdateOfAnExistingStack | PlannedAs::DefaultedTypeOfAnExistingStack => {
            let (code, body) = create_stack(router, row.stack, TOPIC, &[]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the stack the change set changes must exist, got {code} {body}"
            );
            settle_the_store(router, engine).await;
            let mut members = vec![member("TemplateBody", TOPIC_AND_GROUP)];
            if row.planned_as == PlannedAs::UpdateOfAnExistingStack {
                members.insert(0, member("ChangeSetType", "UPDATE"));
            }
            members
        }
        PlannedAs::ImportIntoANewStack | PlannedAs::ImportIntoAnExistingStack => {
            let name = imported_parameter(row.stack);
            put_parameter(router, case, &name, "String", "held").await;
            if row.planned_as == PlannedAs::ImportIntoAnExistingStack {
                let (code, body) = create_stack(router, row.stack, TOPIC, &[]).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: the stack the import adopts into must exist, got {code} \
                     {body}"
                );
                settle_the_store(router, engine).await;
            }
            // "The following resources to import ... must have DeletionPolicy attribute
            // specified in the template": an imported resource states one.
            let mut members = vec![
                member("ChangeSetType", "IMPORT"),
                member(
                    "TemplateBody",
                    &parameter_template(&name, "held", r#","DeletionPolicy":"Retain""#),
                ),
            ];
            members.extend(resources_to_import(&name));
            members
        }
    }
}

/// The rule over every way a change set comes about: the record of an execution that has settled
/// is discarded, whether that execution brought the stack into being or changed a revision the
/// stack already carried.
#[tokio::test]
async fn an_executed_record_is_discarded_however_its_plan_came_about() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let change_set_name = format!("{}-set", row.stack);

        let members = planned_with(row, &router, &engine).await;
        let (code, body) =
            create_change_set(&router, row.stack, &change_set_name, &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the change set must be created, got {code} {body}"
        );
        let arn = xml_text(&body, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: CreateChangeSet answers the ARN, {body}"));
        settle_the_store(&router, &engine).await;

        let (code, body) = execute_change_set(&router, &arn, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the plan must execute, got {code} {body}"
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

        // The tidy-up delete. A row that sends it under the name the plan deployed under
        // addresses no record at all — the execution that was carried out retired the stack's
        // change sets — so that call takes nothing and the record is still there; the record's
        // own ARN is what reaches it.
        if row.addressed_by == AddressedBy::NameAndStack {
            let (code, body) =
                delete_change_set(&router, &change_set_name, Some(row.stack)).await;
            assert_empty_delete_result(case, code, &body);
            let (code, body) = describe_change_set(&router, &arn, None).await;
            assert_eq!(
                (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                (200, execution_status::EXECUTE_COMPLETE.to_string()),
                "case {case:?}: a delete carrying the retired name reaches no record, so the \
                 executed record stays, got {code} {body}"
            );
        }
        let (code, body) = delete_change_set(&router, &arn, None).await;
        assert_empty_delete_result(case, code, &body);
        let (code, body) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (code, refusal(&body)),
            (
                404,
                (
                    "ChangeSetNotFound".to_string(),
                    format!("ChangeSet [{arn}] does not exist"),
                ),
            ),
            "case {case:?}: expected the discarded record to read back as not found, got \
             {code} {body}"
        );
        // ...and asking again is the same empty success, now addressing no record at all.
        let (code, body) = delete_change_set(&router, &arn, None).await;
        assert_empty_delete_result(case, code, &body);
    }
}
