// SPDX-License-Identifier: CC0-1.0

//! `DeleteMigrationProject` — the operation addressed BY a `MigrationProjectIdentifier` that
//! takes a project off the account, over the real request path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.DeleteMigrationProject`).
//!
//! The rules under test:
//!
//! 1. A delete takes the project off the account: the answer is "the migration project that
//!    was deleted", exactly as the last reading reported it, a later describe no longer finds
//!    it, the other projects of the account are untouched, and the name it held can be taken
//!    again by a different project.
//! 2. An identifier that names no migration project of the account is refused with HTTP 400
//!    `ResourceNotFoundFault`, worded as every operation of this service that resolves a
//!    migration project identifier words that verdict, and nothing is removed.
//! 3. A project a resource of the account still USES is not deleted: a data migration belongs
//!    to one migration project, so while one of them holds the project the delete answers the
//!    state fault the operation models and the project stays exactly as it was. A project
//!    nothing holds is deleted as usual, and so is one whose data migrations have themselves
//!    been deleted — a `DeleteDataMigration` takes the migration off the account, answers the
//!    record it removed, and releases the project it belonged to.
//!
//! The rows span what the rules generalise over: which handle addresses the project (its name
//! or its ARN), whether the project carries a name at all, why an identifier resolves to
//! nothing (never created, written as an ARN nothing was minted for, or the handle of a
//! project that has just left the account), and how many data migrations hold the project
//! (one, two, and — for the project that is deleted — none).

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::MIGRATION_PROJECT_IN_USE_MESSAGE;

use crate::data_migrations::migration_project;
use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};

/// The modelled fault the delete answers an identifier that names nothing with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The modelled fault the delete answers a project something still uses with.
const INVALID_RESOURCE_STATE: &str = "InvalidResourceStateFault";

/// What `DeleteMigrationProject` answers a `MigrationProjectIdentifier` that names no project
/// of the account with: all fixed text, naming the resource kind rather than the identifier
/// the request carried.
const NOT_FOUND: &str =
    "DMS can't find the migration project. Check that the migration project exists in your AWS \
     Region or choose another migration project.";

/// What DMS answers a `DataMigrationIdentifier` that names no data migration of the account:
/// AWS's fixed text — the typographic apostrophe in "can’t" included — around the migration
/// the request addressed, which is the ARN's resource id when the caller sent an ARN and the
/// name when the caller sent a name.
fn migration_not_found(identifier: &str) -> String {
    let named = identifier
        .rsplit_once(":data-migration:")
        .map_or(identifier, |(_, resource_id)| resource_id);
    format!(
        "DMS can’t find the '{named}' data migration. Check that the data migration exists in \
         your Region or choose another data migration."
    )
}

/// The service access role a data migration of these rows acts as.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/dms-data-migration")
}

/// The projects a describe reported, in the order it reported them.
fn projects(response: &Value) -> Vec<Value> {
    response
        .pointer("/MigrationProjects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The project a describe narrowed to `identifier` reports, asserting that exactly one
/// matched.
async fn described(emulator: &Emulator, case: &str, identifier: &str) -> Value {
    let response = emulator
        .ok(
            case,
            "DescribeMigrationProjects",
            &json!({
                "Filters": [{ "Name": "migration-project-identifier", "Values": [identifier] }],
            }),
        )
        .await;
    let reported = projects(&response);
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the filter {identifier:?} to select exactly one project, got \
         {response}"
    );
    reported[0].clone()
}

/// Assert that no migration project of the account answers to `identifier`, which the describe
/// reports as the resource it cannot find.
async fn assert_absent(emulator: &Emulator, case: &str, identifier: &str) {
    let (status, response) = emulator
        .call(
            "DescribeMigrationProjects",
            &json!({
                "Filters": [{ "Name": "migration-project-identifier", "Values": [identifier] }],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, RESOURCE_NOT_FOUND),
        "case {case:?}: expected the describe to find no project for {identifier:?}, got {status} \
         {response}"
    );
}

/// Another migration project over the same instance profile and data providers as `over`, so a
/// row needs no second set of prerequisites: a resource a project names is held by every
/// project that names it, not by one of them. `name` is the project's name, or `None` for a
/// project that carries none — one the account addresses by its ARN alone.
async fn project_like(emulator: &Emulator, case: &str, over: &Value, name: Option<&str>) -> Value {
    let descriptors = |member: &str| -> Value {
        over.pointer(member)
            .and_then(Value::as_array)
            .map(|reported| {
                reported
                    .iter()
                    .map(|descriptor| {
                        json!({
                            "DataProviderIdentifier": text(descriptor, "/DataProviderArn"),
                        })
                    })
                    .collect::<Vec<Value>>()
            })
            .map(Value::from)
            .unwrap_or(Value::Null)
    };
    let mut body = json!({
        "InstanceProfileIdentifier": text(over, "/InstanceProfileArn"),
        "SourceDataProviderDescriptors": descriptors("/SourceDataProviderDescriptors"),
        "TargetDataProviderDescriptors": descriptors("/TargetDataProviderDescriptors"),
    });
    if let Some(name) = name {
        body["MigrationProjectName"] = json!(name);
    }
    emulator
        .ok(case, "CreateMigrationProject", &body)
        .await
        .pointer("/MigrationProject")
        .cloned()
        .unwrap_or(Value::Null)
}

/// A data migration named `name` over the project `project` names, which holds that project
/// for as long as the migration is on the account. Answers the migration the create reported.
async fn data_migration(emulator: &Emulator, case: &str, name: &str, project: &str) -> Value {
    emulator
        .ok(
            case,
            "CreateDataMigration",
            &json!({
                "DataMigrationName": name,
                "MigrationProjectIdentifier": project,
                "DataMigrationType": "full-load",
                "ServiceAccessRoleArn": role(),
            }),
        )
        .await
        .pointer("/DataMigration")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The data migrations the account holds, in the order a describe reports them.
async fn held_migrations(emulator: &Emulator, case: &str) -> Vec<Value> {
    emulator
        .ok(case, "DescribeDataMigrations", &json!({}))
        .await
        .pointer("/DataMigrations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_delete_takes_the_project_off_the_account_and_releases_its_name() {
    let emulator = Emulator::new();

    // Three projects, so a delete is seen to take exactly one: one addressed by name, one by
    // ARN — the two handles an identifier resolves — and one carrying no name at all, which
    // only an ARN addresses.
    let (_, kept_arn) = migration_project(&emulator, "mp-kept").await;
    let kept_project = described(&emulator, "the project nothing deletes", &kept_arn).await;
    let by_name = project_like(&emulator, "a project deleted by name", &kept_project, Some("mp-by-name")).await;
    let by_arn = project_like(&emulator, "a project deleted by ARN", &kept_project, Some("mp-by-arn")).await;
    let unnamed = project_like(&emulator, "a project carrying no name", &kept_project, None).await;

    for (case, identifier, project) in [
        ("deleted by name", "mp-by-name".to_string(), by_name),
        (
            "deleted by ARN",
            text(&by_arn, "/MigrationProjectArn"),
            by_arn.clone(),
        ),
        (
            "an unnamed project, deleted by ARN",
            text(&unnamed, "/MigrationProjectArn"),
            unnamed.clone(),
        ),
    ] {
        // What the delete answers is the record the last reading reported, not a second
        // projection of it.
        let read = described(&emulator, case, &identifier).await;
        assert_eq!(
            read, project,
            "case {case:?}: expected the reading to report the created project, got {read}"
        );

        let deleted = emulator
            .ok(
                case,
                "DeleteMigrationProject",
                &json!({ "MigrationProjectIdentifier": identifier }),
            )
            .await;
        assert_eq!(
            deleted.pointer("/MigrationProject"),
            Some(&project),
            "case {case:?}: expected the delete to answer the project it removed, got {deleted}"
        );
        assert_absent(&emulator, case, &identifier).await;

        // A second delete of the same project is refused: it left the account.
        let (status, response) = emulator
            .call(
                "DeleteMigrationProject",
                &json!({ "MigrationProjectIdentifier": identifier }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, RESOURCE_NOT_FOUND.to_string(), NOT_FOUND.to_string()),
            "case {case:?}: expected the second delete to be refused, got {status} {response}"
        );
    }

    // The projects the account still holds are the ones nothing deleted.
    let remaining = emulator
        .ok("what the account holds", "DescribeMigrationProjects", &json!({}))
        .await;
    assert_eq!(
        projects(&remaining),
        vec![kept_project.clone()],
        "case \"what the account holds\": expected only the project nothing deleted, got \
         {remaining}"
    );

    // The name a deleted project held is free: a new project can take it, and it is a
    // different resource.
    let again = project_like(&emulator, "the released name", &kept_project, Some("mp-by-name")).await;
    assert_ne!(
        text(&again, "/MigrationProjectArn"),
        text(&kept_project, "/MigrationProjectArn"),
        "case \"the released name\": expected a new project rather than the one nothing deleted"
    );
    assert_eq!(
        text(&described(&emulator, "the released name", "mp-by-name").await, "/MigrationProjectArn"),
        text(&again, "/MigrationProjectArn"),
        "case \"the released name\": expected the name to address the new project"
    );
}

#[tokio::test]
async fn an_identifier_that_names_no_migration_project_is_refused() {
    let emulator = Emulator::new();
    let (_, held_arn) = migration_project(&emulator, "mp-held").await;
    let held = described(&emulator, "the project the account holds", &held_arn).await;

    // The rows span why the identifier resolves to nothing: never created, written as an ARN
    // nothing was minted for, or the handle of a project that has just left the account.
    let gone = project_like(&emulator, "a project to delete", &held, Some("mp-gone")).await;
    let gone_arn = text(&gone, "/MigrationProjectArn");
    emulator
        .ok(
            "a project to delete",
            "DeleteMigrationProject",
            &json!({ "MigrationProjectIdentifier": "mp-gone" }),
        )
        .await;

    for (case, identifier) in [
        ("a name nobody holds", "mp-nobody-holds".to_string()),
        (
            "an ARN nothing was minted for",
            format!("arn:aws:dms:{REGION}:{ACCOUNT}:migration-project:ABSENT"),
        ),
        ("the name of a deleted project", "mp-gone".to_string()),
        ("the ARN of a deleted project", gone_arn.clone()),
        (
            "the ARN of another resource of the account",
            text(&held, "/InstanceProfileArn"),
        ),
    ] {
        let (status, response) = emulator
            .call(
                "DeleteMigrationProject",
                &json!({ "MigrationProjectIdentifier": identifier }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, RESOURCE_NOT_FOUND.to_string(), NOT_FOUND.to_string()),
            "case {case:?}: expected the delete to be refused, got {status} {response}"
        );
    }

    // A refused call removes nothing: the project the account does hold is untouched.
    let read = described(&emulator, "the project the account holds", &held_arn).await;
    assert_eq!(
        read, held,
        "expected the held project to be unchanged by the refusals, got {read}"
    );
}

#[tokio::test]
async fn a_project_a_data_migration_uses_is_not_deleted() {
    // The rows span how many data migrations hold the project and which handle the delete
    // addresses it by; the project nothing holds is deleted in the same account, so the
    // refusal is seen to be about the hold and not about the operation.
    for (case, migrations, by_arn) in [
        ("one data migration, deleted by name", 1, false),
        ("one data migration, deleted by ARN", 1, true),
        ("two data migrations, deleted by name", 2, false),
    ] {
        // One account per row, so a row reads the resources the row created.
        let emulator = Emulator::new();
        let (project, project_arn) = migration_project(&emulator, "mp-held-project").await;
        let held = described(&emulator, case, &project_arn).await;
        let free = project_like(&emulator, case, &held, Some("mp-free-project")).await;
        let mut created: Vec<Value> = Vec::new();

        for index in 0..migrations {
            created.push(data_migration(&emulator, case, &format!("dm-{index}"), &project).await);
        }

        let identifier = if by_arn {
            project_arn.clone()
        } else {
            project.clone()
        };
        let (status, response) = emulator
            .call(
                "DeleteMigrationProject",
                &json!({ "MigrationProjectIdentifier": identifier }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_RESOURCE_STATE.to_string(),
                MIGRATION_PROJECT_IN_USE_MESSAGE.to_string()
            ),
            "case {case:?}: expected the delete to be refused, got {status} {response}"
        );

        // The refusal removed nothing: the project is still there, exactly as it was.
        let read = described(&emulator, case, &project_arn).await;
        assert_eq!(
            read, held,
            "case {case:?}: expected the held project to be unchanged by the refusal, got {read}"
        );

        // A project no data migration holds is deleted as usual, in the same account.
        let deleted = emulator
            .ok(
                case,
                "DeleteMigrationProject",
                &json!({ "MigrationProjectIdentifier": "mp-free-project" }),
            )
            .await;
        assert_eq!(
            deleted.pointer("/MigrationProject"),
            Some(&free),
            "case {case:?}: expected the free project to be deleted, got {deleted}"
        );

        // Every migration that held the project leaves the account in turn, each answered
        // with the record it removed; the project is deleted only once the last one is gone,
        // so the hold is the migrations' and not the project's own.
        for (index, migration) in created.iter().enumerate() {
            let by_arn = index % 2 == 1;
            let identifier = if by_arn {
                text(migration, "/DataMigrationArn")
            } else {
                text(migration, "/DataMigrationName")
            };
            let removed = emulator
                .ok(
                    case,
                    "DeleteDataMigration",
                    &json!({ "DataMigrationIdentifier": identifier }),
                )
                .await;
            assert_eq!(
                removed.pointer("/DataMigration"),
                Some(migration),
                "case {case:?}: expected the delete to answer the migration it removed, got \
                 {removed}"
            );

            // A second delete of the same migration is refused: it left the account.
            let (status, response) = emulator
                .call(
                    "DeleteDataMigration",
                    &json!({ "DataMigrationIdentifier": identifier }),
                )
                .await;
            assert_eq!(
                (status, error_code(&response), text(&response, "/message")),
                (
                    400,
                    RESOURCE_NOT_FOUND.to_string(),
                    migration_not_found(&identifier)
                ),
                "case {case:?}: expected the second delete to be refused, got {status} {response}"
            );
        }
        assert!(
            held_migrations(&emulator, case).await.is_empty(),
            "case {case:?}: expected the account to hold no data migration once each is deleted"
        );

        // The project nothing holds any more is deleted, and answers the record it removed.
        let deleted = emulator
            .ok(
                case,
                "DeleteMigrationProject",
                &json!({ "MigrationProjectIdentifier": identifier }),
            )
            .await;
        assert_eq!(
            deleted.pointer("/MigrationProject"),
            Some(&held),
            "case {case:?}: expected the released project to be deleted, got {deleted}"
        );
        assert_absent(&emulator, case, &project_arn).await;
    }
}
