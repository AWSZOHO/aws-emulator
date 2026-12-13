// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the CLASS each table-migration refusal falls in:
//! which modelled error a refusal is, which HTTP status it carries, and the one
//! fixed sentence it states.
//!
//! Two rules are under test.
//!
//! * `UpdateTableMigration` moves a migration only out of the states its
//!   `requestedState` names — `queued` "to continue a migration in the
//!   pendingReview state", `cancelled` "to cancel a migration in the new,
//!   planning, pendingReview, queued, or migrating state". A requested state the
//!   migration's CURRENT state does not admit is a request that cannot be carried
//!   out however often it is repeated, so it is the modelled client-input refusal
//!   (`BadRequestException`, HTTP 400) rather than the conflict a concurrent
//!   write makes, which is retryable.
//! * `StartTableMigration` refuses a destination whose name a table already
//!   stands under: "If a table with the specified name already exists, the
//!   request fails with a ConflictException" (HTTP 409), stated in the sentence
//!   that carries the remedy.
//!
//! Each table spans what its rule generalises over — every pair of requested
//! state and resting state the first rule covers, and how the destination name
//! came to be taken plus the published bounds of a table name for the second —
//! rather than one recorded request, and each case asserts the whole sentence.

use serde_json::{json, Value};

use super::harness::{await_migration_state, served, start_migration_request, Emulator, Reply};

/// The sentences this service states each class with, in full: that they carry no
/// variable part is exactly what the cases below assert.
const NOT_ALLOWED: &str = "The migration is not in a state that allows the requested update.";
const DESTINATION_EXISTS: &str = "A table already exists at the specified destination. If a \
                                  migration created the table, use SyncTableMigration to add \
                                  data to it. Otherwise, choose a different table name, or \
                                  delete the existing table.";

/// The states `UpdateTableMigration` admits as a `requestedState`
/// (`MigrationRequestedState`, `smithy_query(query="shape",
/// shape="MigrationRequestedState")`).
const REQUESTED_STATES: [&str; 2] = ["queued", "cancelled"];

/// The namespace every case below migrates into.
const NAMESPACE: &str = "sales";

/// Create a table bucket holding one namespace, and answer its ARN.
async fn create_bucket(emulator: &Emulator, region: &str, bucket: &str) -> String {
    let created = served(
        emulator
            .create_table_bucket(region, &json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        bucket,
    );
    let bucket_arn = created.text("arn");
    served(
        emulator
            .create_namespace(region, &bucket_arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        bucket,
    );
    bucket_arn
}

/// Start a migration into `name` of `bucket_arn`, asking for a plan review when
/// `review` is set, and answer its id.
async fn start(
    emulator: &Emulator,
    region: &str,
    bucket_arn: &str,
    name: &str,
    review: bool,
    case: &str,
) -> String {
    let mut request = start_migration_request(bucket_arn, NAMESPACE, name);
    request
        .as_object_mut()
        .expect("a start request is an object")
        .insert("reviewMigrationPlan".to_string(), Value::Bool(review));
    let started = emulator.start_table_migration(region, &request).await;
    assert_eq!(
        started.status, 202,
        "case {case:?}: StartTableMigration answers its modelled 202, got {status} {body}",
        status = started.status,
        body = started.body
    );
    started.text("migrationId")
}

/// Ask the migration `migration_id` to move to `requested`.
async fn request_state(
    emulator: &Emulator,
    region: &str,
    migration_id: &str,
    requested: &str,
) -> Reply {
    emulator
        .update_table_migration(
            region,
            &[("migrationId", migration_id.to_string())],
            &json!({ "requestedState": requested }),
        )
        .await
}

/// A migration of `bucket_arn` resting in `resting`, and the id it rests under.
///
/// The three states a migration RESTS in that a request can drive it to:
/// `pendingReview`, which it leaves only when the caller continues or cancels it,
/// and the two ended states a migration of this store reaches.
async fn resting_migration(
    emulator: &Emulator,
    region: &str,
    bucket_arn: &str,
    name: &str,
    resting: &str,
    case: &str,
) -> String {
    match resting {
        "pendingReview" => {
            let id = start(emulator, region, bucket_arn, name, true, case).await;
            await_migration_state(emulator, region, &id, "pendingReview", case).await;
            id
        }
        "succeeded" => {
            let id = start(emulator, region, bucket_arn, name, false, case).await;
            await_migration_state(emulator, region, &id, "succeeded", case).await;
            id
        }
        "cancelled" => {
            let id = start(emulator, region, bucket_arn, name, true, case).await;
            await_migration_state(emulator, region, &id, "pendingReview", case).await;
            served(
                request_state(emulator, region, &id, "cancelled").await,
                "UpdateTableMigration",
                case,
            );
            await_migration_state(emulator, region, &id, "cancelled", case).await;
            id
        }
        other => panic!("case {case:?}: no migration of this store rests in {other:?}"),
    }
}

/// The state a migration resting in `resting` moves to when it is asked for
/// `requested`, and `None` when its state does not admit that request at all.
///
/// The operation's own two rules: `queued` continues a migration "in the
/// pendingReview state", and `cancelled` cancels one "in the new, planning,
/// pendingReview, queued, or migrating state" — none of which a migration that
/// has ended is in — which moves it to `cancelling`, since a cancelled migration
/// "finishes the work in progress, and then ends in the cancelled state".
fn admitted_move(resting: &str, requested: &str) -> Option<&'static str> {
    match (resting, requested) {
        ("pendingReview", "queued") => Some("queued"),
        (resting, "cancelled") if !["succeeded", "failed", "cancelled"].contains(&resting) => {
            Some("cancelling")
        }
        _ => None,
    }
}

/// RULE: a `requestedState` the migration's current state does not admit is
/// refused as the modelled client-input error, with this service's one sentence
/// for that class — whichever state was asked for and whichever state the
/// migration rests in — and moves the migration nowhere; a pair the operation
/// does admit is served.
#[tokio::test]
async fn a_requested_state_the_migrations_state_does_not_admit_is_a_bad_request() {
    let region = "us-east-1";
    let emulator = Emulator::new();
    let bucket_arn = create_bucket(&emulator, region, "migration-update-classes").await;

    // The table spans every pair of a state a migration rests in and a state a
    // request can ask for: the two the operation documents a move for, and the
    // four it does not.
    let mut taken = 0usize;
    for resting in ["pendingReview", "succeeded", "cancelled"] {
        // One migration carries every REFUSED row of this resting state: a
        // refusal moves it nowhere, which the last assertion of each row is what
        // establishes.
        let mut refused_against: Option<String> = None;
        for requested in REQUESTED_STATES {
            let case = format!("{requested} asked of a migration resting in {resting}");
            let moves_to = admitted_move(resting, requested);
            let name = format!("orders_{taken}");
            if let Some(moved_to) = moves_to {
                // A pair the operation admits is served, and moves the migration
                // exactly where the operation documents.
                taken += 1;
                let migration_id =
                    resting_migration(&emulator, region, &bucket_arn, &name, resting, &case).await;
                let moved = served(
                    request_state(&emulator, region, &migration_id, requested).await,
                    "UpdateTableMigration",
                    &case,
                );
                assert_eq!(
                    moved.text("state"),
                    moved_to,
                    "case {case:?}: a state the migration admits moves it to {moved_to:?}, got \
                     {body}",
                    body = moved.body
                );
                continue;
            }

            let migration_id = match refused_against.clone() {
                Some(id) => id,
                None => {
                    taken += 1;
                    let id =
                        resting_migration(&emulator, region, &bucket_arn, &name, resting, &case)
                            .await;
                    refused_against = Some(id.clone());
                    id
                }
            };
            let refused = request_state(&emulator, region, &migration_id, requested).await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_code.clone(),
                    refused.message()
                ),
                (
                    400,
                    Some("BadRequestException".to_string()),
                    NOT_ALLOWED.to_string()
                ),
                "case {case:?}: expected the modelled client-input refusal stating \
                 {NOT_ALLOWED:?}, got {status} {code:?} {body}",
                status = refused.status,
                code = refused.error_code,
                body = refused.body
            );
            // The sentence names the class, never the migration it was asked
            // about or the states involved.
            assert!(
                !refused.message().contains(&migration_id)
                    && !refused.message().contains(requested)
                    && !refused.message().contains(resting),
                "case {case:?}: the sentence must take nothing from the request or the state, \
                 got {message:?}",
                message = refused.message()
            );
            // And the refusal moved the migration nowhere: the state it rests in
            // is still the state a read reports.
            let read = served(
                emulator
                    .get_table_migration(region, &[("migrationId", migration_id.clone())])
                    .await,
                "GetTableMigration",
                &case,
            );
            assert_eq!(
                read.text("state"),
                resting,
                "case {case:?}: a refused update moves the migration nowhere, got {body}",
                body = read.body
            );
        }
    }
}

/// RULE: a start whose destination names a table that already exists is refused
/// as the modelled conflict with this service's one sentence for that class —
/// however the name came to be taken and whatever form it takes — and creates no
/// migration.
#[tokio::test]
async fn a_start_into_a_name_a_table_stands_under_is_the_modelled_conflict() {
    let region = "eu-west-2";
    let emulator = Emulator::new();
    let bucket_arn = create_bucket(&emulator, region, "migration-destination-taken").await;

    // The rows differ along how the destination name came to be taken, and along
    // the form the name takes: `TableName` is `@length(1, 255)` with
    // `@pattern(^[0-9a-z_]*$)` (`smithy_query(query="shape", shape="TableName")`),
    // so the shortest and the longest published names are rows of their own.
    let longest = format!("v{}", "6".repeat(254));
    let rows: [(&str, &str, bool); 4] = [
        ("a table a create made", "orders", true),
        ("a table an earlier migration made", "invoices", false),
        ("the shortest published name", "z", true),
        ("the longest published name", longest.as_str(), true),
    ];
    for (case, name, by_create) in rows {
        if by_create {
            served(
                emulator
                    .create_table(
                        region,
                        &bucket_arn,
                        NAMESPACE,
                        &json!({ "name": name, "format": "ICEBERG" }),
                    )
                    .await,
                "CreateTable",
                case,
            );
        } else {
            start(&emulator, region, &bucket_arn, name, false, case).await;
        }

        let before = served(
            emulator
                .list_table_migrations(region, &[("tableBucketARN", bucket_arn.clone())])
                .await,
            "ListTableMigrations",
            case,
        )
        .list("migrations")
        .len();

        let refused = emulator
            .start_table_migration(region, &start_migration_request(&bucket_arn, NAMESPACE, name))
            .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.clone(),
                refused.message()
            ),
            (
                409,
                Some("ConflictException".to_string()),
                DESTINATION_EXISTS.to_string()
            ),
            "case {case:?}: expected the modelled conflict stating {DESTINATION_EXISTS:?}, got \
             {status} {code:?} {body}",
            status = refused.status,
            code = refused.error_code,
            body = refused.body
        );
        // The sentence names the class and the remedy, never the destination the
        // request asked for.
        assert!(
            !refused.message().contains(name)
                && !refused.message().contains(NAMESPACE)
                && !refused.message().contains(&bucket_arn),
            "case {case:?}: the sentence must take nothing from the request, got {message:?}",
            message = refused.message()
        );
        // A refused start records no migration.
        let after = served(
            emulator
                .list_table_migrations(region, &[("tableBucketARN", bucket_arn.clone())])
                .await,
            "ListTableMigrations",
            case,
        )
        .list("migrations")
        .len();
        assert_eq!(
            after, before,
            "case {case:?}: a refused start records no migration, got {after} after {before}"
        );
    }
}
