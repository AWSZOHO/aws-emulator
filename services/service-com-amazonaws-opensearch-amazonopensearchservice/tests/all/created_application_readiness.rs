// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the status an OpenSearch UI application reports to the reads that
//! FOLLOW its create.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`],
//! the create and the single read from [`super::data_source_attachments`] and
//! [`super::application_updates`], and the listing from [`super::application_listing`];
//! this suite adds no second copy of any of them.
//!
//! ONE rule:
//!
//! > an application is up when its create answers. `CreateApplicationResponse` declares no
//! > `status` member at all, so the create reports the application rather than a lifecycle
//! > it is still in, and every read taken after it — `GetApplication`, the
//! > `ListApplications` summary and the `statuses` filter that selects on the same member
//! > — reports `ApplicationStatus` `ACTIVE`, and the stored record carries no status move
//! > for the clock to land afterwards.
//!
//! What a client does with it is why it matters: the documented way to wait for an
//! application is to poll `GetApplication` (or to look for the application in
//! `ListApplications`) until it reports a settled status, so an application that reports a
//! transient status to the reads that follow its create leaves that poll with nothing to
//! terminate on, and the operations gated on the application being `ACTIVE` unreachable.
//!
//! The rows differ along what the rule generalises over: what the create CARRIES — the
//! linked data sources, the configuration settings, the Identity Center settings, a
//! customer-managed key, tags — and the shape and length of the name, both published
//! bounds included.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::APPLICATION_STATUS_VALUES;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    APPLICATION_STATUS_ACTIVE, APPLICATION_STATUS_CREATING,
};

use super::application_listing::listed_ids;
use super::application_updates::get_application;
use super::domain_lifecycle::{error_code, string_member, Answer, Emulator, PREFIX};
use super::saved_object_migrations::start_migration;

/// A customer-managed key ARN satisfying `KmsKeyArn`'s own pattern, for the row that names
/// one.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// The search COLLECTION a migration exports saved objects from — the shape
/// `StartMigration` validates its source against — held by the account this emulator serves
/// (`engine::emulator_account_id`).
const MIGRATION_SOURCE: &str = "arn:aws:aoss:us-east-1:000000000000:collection/savedobjects";

/// `CreateApplication`: `POST /2021-01-01/opensearch/application`.
async fn create_application(emulator: &Emulator, body: Value) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/application"),
            Some(body),
        )
        .await
}

/// `ListApplications`: `GET /2021-01-01/opensearch/list-applications`, carrying whatever
/// query the case asks for.
async fn list_applications(emulator: &Emulator, query: &str) -> Answer {
    let uri = if query.is_empty() {
        format!("{PREFIX}/opensearch/list-applications")
    } else {
        format!("{PREFIX}/opensearch/list-applications?{query}")
    };
    emulator.call("GET", &uri, None).await
}

/// The creates the rule is asserted over: what each one carries differs, the status every
/// read of it reports does not.
fn creates() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a name at the three-character lower bound",
            json!({ "name": "ui1" }),
        ),
        (
            "a name at the published upper bound",
            json!({ "name": "abcdefghij-klmnopqrst-uvwxyz12" }),
        ),
        (
            "a create linking data sources",
            json!({
                "name": "sourced-ui",
                "dataSources": [{
                    "dataSourceArn": "arn:aws:es:us-east-1:123456789012:domain/logs",
                    "dataSourceDescription": "the logs domain",
                }],
            }),
        ),
        (
            "a create carrying configuration settings and tags",
            json!({
                "name": "configured-ui",
                "appConfigs": [{
                    "key": "opensearchDashboards.dashboardAdmin.groups",
                    "value": "operators",
                }],
                "tagList": [{ "Key": "team", "Value": "search" }],
            }),
        ),
        (
            "a create naming Identity Center and a customer-managed key",
            json!({
                "name": "keyed-ui",
                "iamIdentityCenterOptions": { "enabled": true },
                "kmsKeyArn": KMS_KEY,
            }),
        ),
        (
            "a create whose lists are explicitly empty",
            json!({ "name": "empty9", "dataSources": [], "appConfigs": [] }),
        ),
    ]
}

/// RULE: an application is up when its create answers, so the first read after the create
/// — and every later one — reports `ACTIVE`, whatever the create carried.
#[tokio::test]
async fn every_read_after_a_create_reports_the_application_up() {
    let emulator = Emulator::new();
    let mut created: Vec<(&str, String)> = Vec::new();

    for (case, body) in creates() {
        let answer = create_application(&emulator, body.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from CreateApplication({body}), got {} with {:?}",
            answer.status, answer.body
        );
        let id = string_member(&answer.body, "id", case);

        // The FIRST read taken after the create — no wait, no second look — reports the
        // settled status.
        let read = get_application(&emulator, &id).await;
        let status = string_member(&read.body, "status", case);
        assert_eq!(
            status, APPLICATION_STATUS_ACTIVE,
            "case {case:?}: expected the read after the create to report the application up, got \
             {status:?}"
        );
        assert!(
            APPLICATION_STATUS_VALUES.contains(&status.as_str()),
            "case {case:?}: expected one of the modelled {APPLICATION_STATUS_VALUES:?}, got \
             {status:?}"
        );
        created.push((case, id));
    }

    // The listing answers from the same stored record, so its summary reports the same
    // status for every application the account holds.
    let listed = list_applications(&emulator, "").await;
    assert_eq!(
        listed.status, 200,
        "case the listing: expected 200 from ListApplications, got {} with {:?}",
        listed.status, listed.body
    );
    for row in listed.body["ApplicationSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case the listing: expected summaries, got {:?}", listed.body))
    {
        let id = string_member(row, "id", "the listing");
        let status = string_member(row, "status", "the listing");
        assert_eq!(
            status, APPLICATION_STATUS_ACTIVE,
            "case the listing: expected the row for {id} to report the application up, got \
             {status:?}"
        );
    }

    // And the filter that selects on that member selects exactly those applications: the
    // settled status selects all of them, the transient one none.
    let ids: Vec<String> = created.iter().map(|(_, id)| id.clone()).collect();
    for (case, query, expected) in [
        (
            "the settled status",
            format!("statuses={APPLICATION_STATUS_ACTIVE}"),
            ids.clone(),
        ),
        (
            "the status a create does not leave an application in",
            format!("statuses={APPLICATION_STATUS_CREATING}"),
            Vec::new(),
        ),
    ] {
        let answer = list_applications(&emulator, &query).await;
        assert_eq!(
            listed_ids(&answer, case),
            expected,
            "case {case:?}: expected the applications {query:?} selects, got {:?}",
            answer.body
        );
    }

    // And nothing is owed on it either: the record the create stored carries no status move
    // for the clock to land, so a later read cannot report a different status. Read exactly
    // as a handler reads it, because no operation reports what a record is OWED.
    for (case, id) in &created {
        let store = emulator.store();
        let guard = store.lock();
        let application = guard
            .applications
            .get(id)
            .unwrap_or_else(|| panic!("case {case:?}: the store holds the application {id}"));
        assert_eq!(
            (application.status.as_str(), application.owed.is_some()),
            (APPLICATION_STATUS_ACTIVE, false),
            "case {case:?}: expected a settled application with no move owed, got {:?} owing \
             {:?}",
            application.status,
            application.owed
        );
    }

    // A read changes nothing a later caller sees: a second read reports the same status.
    for (case, id) in &created {
        let read = get_application(&emulator, id).await;
        let status = string_member(&read.body, "status", case);
        assert_eq!(
            status, APPLICATION_STATUS_ACTIVE,
            "case {case:?}: expected a second read to report the application up, got {status:?}"
        );
    }
}

/// RULE, the half a client acts on: because the application is up when the create answers,
/// a call taken only on an `ACTIVE` application — `StartMigration`, which imports saved
/// objects INTO an application's workspace — is served straight after that create rather
/// than refused while a transient status stands.
#[tokio::test]
async fn a_call_taken_only_on_an_active_application_is_served_straight_after_the_create() {
    let emulator = Emulator::new();

    // One row per shape of create, so what is asserted is the gate rather than one create.
    for (case, name) in [
        ("a create naming nothing but the name and its source", "migrating-ui"),
        ("a create carrying a configuration setting too", "migrating-configured-ui"),
    ] {
        let mut body = json!({
            "name": name,
            "dataSources": [{ "dataSourceArn": MIGRATION_SOURCE }],
        });
        if name.contains("configured") {
            body["appConfigs"] = json!([{
                "key": "opensearchDashboards.dashboardAdmin.users",
                "value": "arn:aws:iam::123456789012:user/ana",
            }]);
        }
        let created = create_application(&emulator, body.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateApplication, got {} with {:?}",
            created.status, created.body
        );
        let id = string_member(&created.body, "id", case);

        // No wait in between: an application reported in a status other than `ACTIVE` is
        // refused this call, so a create that left one behind fails here.
        let started = start_migration(
            &emulator,
            json!({
                "applicationId": id,
                "migrationOptions": {
                    "source": { "datasourceArn": MIGRATION_SOURCE },
                    "workspace": { "workspaceId": "ws-straight-after" },
                    "exportOptions": {
                        "objects": [{ "type": "dashboard", "id": "sales" }],
                    },
                },
            }),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: expected 200 from StartMigration straight after the create, got {} \
             with {:?} (error code {:?})",
            started.status,
            started.body,
            error_code(&started)
        );
    }
}
