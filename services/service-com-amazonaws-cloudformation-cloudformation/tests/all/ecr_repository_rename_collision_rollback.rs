// SPDX-License-Identifier: CC0-1.0

//! A REPLACEMENT an owning service blocks because the name it asks for is already taken, and what
//! the stack's rollback then reports about the resource it could not replace.
//!
//! RULE under test: **a stack update that renames a resource whose owning service cannot rename
//! one in place carries the change out by REPLACING the resource, and when the create of that
//! replacement is refused the stack rolls back — so the logical resource's event stream reports
//! the replacement being attempted, its failure in the class the refusal falls in, and then the
//! resource going BACK to the identity and the configuration it had before the update, in that
//! order.** The last of the three is what tells a client reading the stream that the resource it
//! had survived: automation that waits for the rollback entry before retrying never observes it
//! otherwise.
//!
//! An `AWS::ECR::Repository` is such a resource: `CreateRepository` refuses a name the registry
//! already holds a repository under, and that registry publishes no call that renames one — so a
//! declaration stating another `RepositoryName` asks for a repository this stack can only make by
//! creating it.
//!
//! The rows differ along WHO holds the name the replacement asks for — a repository created
//! outside the stack through the owning service's own API, and a sibling resource of the same
//! stack — so what blocks the replacement is the name being taken in the registry rather than
//! anything about the resource being replaced.
//!
//! Everything goes through the one router `harness.rs` builds, over each service's own wire:
//! CloudFormation's awsQuery, Amazon ECR's awsJson1.1.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::provisioned_ecr_repository::{deploy_until_settled, ecr, update_until_settled};
use crate::stack_lifecycle::{call, member, router, xml_blocks, xml_text};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_status, status, RESOURCE_REPLACEMENT_IN_PROGRESS,
};

/// The logical id every template of this suite declares the replaced repository under.
const LOGICAL_ID: &str = "Repo";

/// The `HandlerErrorCode` class a resource handler puts a name already in use in.
const ALREADY_EXISTS: &str = "AlreadyExists";

/// One row: who holds the name the replacement asks for.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// Whether the holder is created outside the stack, through Amazon ECR's own API, rather
    /// than declared beside the repository the update renames.
    holder_outside_the_stack: bool,
}
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the name is held by a repository created outside the stack",
            stack: "ecr-rename-collision-outside",
            holder_outside_the_stack: true,
        },
        Row {
            case: "the name is held by a sibling resource of the same stack",
            stack: "ecr-rename-collision-sibling",
            holder_outside_the_stack: false,
        },
    ]
}

/// The name the holder of a row carries, and the name the replacement therefore asks for.
fn held_name(row: &Row) -> String {
    format!("{}-holder", row.stack)
}

/// The name the stack's own repository is deployed under.
fn deployed_name(row: &Row) -> String {
    format!("{}-images", row.stack)
}

/// The template one revision of a row deploys: the repository under `name`, and — where the
/// holder is declared rather than created outside — the sibling that holds the colliding name.
fn template(row: &Row, name: &str) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        LOGICAL_ID.to_string(),
        json!({
            "Type": "AWS::ECR::Repository",
            "Properties": {"RepositoryName": name},
        }),
    );
    if !row.holder_outside_the_stack {
        resources.insert(
            "Holder".to_string(),
            json!({
                "Type": "AWS::ECR::Repository",
                "Properties": {"RepositoryName": held_name(row)},
            }),
        );
    }
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// Every event the stack's stream carries for `logical_id`, OLDEST first — the order the
/// deployment recorded them in, which is what the rule is about. `DescribeStackEvents` "returns
/// all stack related events … in reverse chronological order", so the stream is reversed here.
///
/// Each entry is the triple a client reads: the `ResourceStatus`, its `ResourceStatusReason` and
/// the `PhysicalResourceId` the event names.
async fn resource_events(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> Vec<(String, String, String)> {
    let (code, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) answered {code}: {body}"
    );
    let mut reported: Vec<(String, String, String)> = xml_blocks(&body, "member")
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|entry| {
            (
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
                xml_text(entry, "PhysicalResourceId").unwrap_or_default(),
            )
        })
        .collect();
    reported.reverse();
    reported
}

/// What one WANTED entry of a resource's event stream is: the `ResourceStatus` it must report,
/// and a predicate on the reason and the physical id it must carry beside that status.
type WantedEvent<'a> = (&'a str, &'a dyn Fn(&str, &str) -> bool);

/// Whether `rows` carries the entries `wanted` names, in that order — each `wanted` entry being
/// the status it must report and a predicate on the rest of the entry.
fn in_order(rows: &[(String, String, String)], wanted: &[WantedEvent<'_>]) -> bool {
    let mut remaining = rows.iter();
    wanted.iter().all(|(status, matches)| {
        remaining.any(|(reported, reason, physical)| {
            reported == status && matches(reason, physical)
        })
    })
}

/// The repository Amazon ECR holds under `name`, created through that registry's own API.
async fn create_repository(router: &MultiServiceRouter, case: &str, name: &str) {
    let (code, body) = ecr(router, "CreateRepository", &json!({"repositoryName": name})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateRepository({name}) answered {code}: {body}"
    );
}

/// RULE: the three entries, in order, on the logical resource whose replacement was blocked.
#[tokio::test]
async fn a_blocked_replacement_rolls_the_resource_back_to_its_original_identity() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let held = held_name(&row);
        if row.holder_outside_the_stack {
            create_repository(&router, case, &held).await;
        }

        let deployed = deployed_name(&row);
        let (settled, reason) =
            deploy_until_settled(case, &router, row.stack, &template(&row, &deployed), &[]).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?} ({reason:?})"
        );

        // The update asks for the name the holder still has, so the replacement's create is
        // refused by the registry.
        let (settled, _) =
            update_until_settled(case, &router, row.stack, &template(&row, &held), &[]).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the update to roll back, got {settled:?}"
        );

        let events = resource_events(case, &router, row.stack, LOGICAL_ID).await;
        let announces_the_replacement =
            |reason: &str, _: &str| reason == RESOURCE_REPLACEMENT_IN_PROGRESS;
        // WHO holds the name decides who words the refusal: a name held outside CloudFormation is
        // the owning service's to refuse, quoted in the handler envelope under the class the
        // refusal falls in, while a name one of the Region's own stacks manages is reported in
        // CloudFormation's own words, naming that stack.
        let taken = if row.holder_outside_the_stack {
            format!("HandlerErrorCode: {ALREADY_EXISTS}")
        } else {
            format!("{held} already exists in stack ")
        };
        let reports_the_name_as_taken = move |reason: &str, _: &str| reason.contains(&taken);
        let original = deployed.clone();
        let names_the_original = move |_: &str, physical: &str| physical == original;
        let wanted: &[WantedEvent<'_>] = &[
            (resource_status::UPDATE_IN_PROGRESS, &announces_the_replacement),
            (resource_status::UPDATE_FAILED, &reports_the_name_as_taken),
            (resource_status::UPDATE_COMPLETE, &names_the_original),
        ];
        assert!(
            in_order(&events, wanted),
            "case {case:?}: expected the replacement to be announced, to fail because {held:?} is \
             taken and then to roll back to {deployed:?}, got {events:?}"
        );
    }
}
