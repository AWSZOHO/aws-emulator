// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESOLUTION every instant this service reports carries.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a
//! client sees, not what a handler returns. The harness comes from
//! [`super::domain_lifecycle`] and the package helpers from
//! [`super::package_associations`] and [`super::package_association_state`]; this
//! suite adds no second copy of either.
//!
//! The rule under test, over a SET of answers rather than one recorded call: a
//! timestamp this service's answers carry is published at the resolution the service
//! reports one at — millisecond, the granularity its recorded answers carry — and never
//! at the finer resolution the host clock reads. Asserted over every epoch-second
//! number in the whole answer of seven operations spanning the package, the association
//! and the domain surfaces, of the three the OpenSearch UI application surface publishes
//! an instant through, and of the listing and the saved-object-migration reads beside
//! them, because one encoder writes them all — the `Timestamp` members of the application
//! surface and the `UpdateTimestamp` ones of the migration surface alike — and over an
//! instant the CLOCK owed (the one a settled status move stamps) as well as one a call
//! minted.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::MIGRATION_STATUS_PENDING;

use super::application_updates::{create_application, get_application, update_application};
use super::domain_lifecycle::{
    create_baseline, poll_until, string_member, Answer, Emulator, PREFIX,
};
use super::migration_listing::list_migrations;
use super::package_association_state::{content_in_place, in_place};
use super::package_associations::{
    create_package, package_key, PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES,
};
use super::package_dissociation::{dissociate_one, domains_of_package, packages_of_domain};
use super::saved_object_migrations::{application_with_source, get_migration, start_migration};

/// Above this many seconds since the epoch a number in one of these answers is an
/// instant: 2001-09-09, long before any instant this emulator can report, and far above
/// every counted or sized value these shapes carry.
const EARLIEST_INSTANT: f64 = 1_000_000_000.0;

/// How many digits after the decimal point an instant at millisecond resolution carries.
const MILLISECOND_DIGITS: usize = 3;

/// Every epoch-second instant `value` carries, with the path it sits at and the TEXT the
/// answer carried it as — the text, rather than a scaled double, is what says how many
/// digits were published, and a failure names the member that carried it.
fn instants(value: &Value, path: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Number(number) => {
            if number.as_f64().is_some_and(|seconds| seconds >= EARLIEST_INSTANT) {
                found.push((path.to_string(), number.to_string()));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                instants(item, &format!("{path}[{index}]"), found);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                instants(member, &format!("{path}.{name}"), found);
            }
        }
        _ => {}
    }
}

/// Assert every instant `body` carries sits on a whole millisecond, and that it carries
/// at least one — so a row cannot pass by reporting no instant at all.
fn reports_whole_milliseconds(body: &Value, case: &str) {
    let mut found: Vec<(String, String)> = Vec::new();
    instants(body, "$", &mut found);
    assert!(
        !found.is_empty(),
        "case {case}: expected the answer to carry an instant, got {body:?}"
    );
    for (path, seconds) in found {
        // The shortest rendering that round-trips the published double, so an instant
        // written at millisecond resolution renders with at most three decimals and one
        // carrying the host clock's finer precision renders with more.
        let decimals = seconds
            .split_once('.')
            .map(|(_, fraction)| fraction.len())
            .unwrap_or_default();
        assert!(
            decimals <= MILLISECOND_DIGITS,
            "case {case}: expected {path} at millisecond resolution (at most \
             {MILLISECOND_DIGITS} decimals), got {seconds}"
        );
    }
}

/// `CreatePackage`: `POST /2021-01-01/packages`, answered in full — the sibling helper
/// answers only the id the create minted, and this suite asserts over the whole body.
async fn created_package(emulator: &Emulator, name: &str, package_type: &str) -> Answer {
    emulator.given_object(PACKAGE_BUCKET, &package_key(name), PACKAGE_CONTENT);
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages"),
            Some(json!({
                "PackageName": name,
                "PackageType": package_type,
                "PackageSource": {
                    "S3BucketName": PACKAGE_BUCKET,
                    "S3Key": package_key(name),
                },
            })),
        )
        .await
}

#[tokio::test]
async fn every_reported_instant_sits_on_a_whole_millisecond() {
    let emulator = Emulator::new();
    let domain = "instant-resolution";
    create_baseline(&emulator, domain).await;

    // The create's own answer, which carries the two instants a package record keeps.
    let created = created_package(&emulator, "instant-package", PACKAGE_TYPES[0]).await;
    assert_eq!(
        created.status, 200,
        "case CreatePackage: expected 200, got {} with {:?}",
        created.status, created.body
    );
    reports_whole_milliseconds(&created.body, "CreatePackage");
    let package_id = created.body["PackageDetails"]["PackageID"]
        .as_str()
        .expect("the create answers with the id it minted")
        .to_string();
    content_in_place(&emulator, &package_id, "CreatePackage").await;

    // A second package, so the read of the whole set reports more than one row.
    let other = create_package(&emulator, "instant-other", PACKAGE_TYPES[1]).await;
    content_in_place(&emulator, &other, "the second package").await;

    let described = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({})),
        )
        .await;
    reports_whole_milliseconds(&described.body, "DescribePackages");

    let history = emulator
        .call(
            "GET",
            &format!("{PREFIX}/packages/{package_id}/history"),
            None,
        )
        .await;
    reports_whole_milliseconds(&history.body, "GetPackageVersionHistory");

    // The association's own answer, and then each of the two listings that report it.
    let associated = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
            Some(json!({})),
        )
        .await;
    reports_whole_milliseconds(&associated.body, "AssociatePackage");

    // Once the association is in place, each of the two listings reports it — and the
    // removal below is a change the domain can take, the one it started having landed.
    in_place(&emulator, domain, &package_id, "the association landing").await;

    let for_package = domains_of_package(&emulator, &package_id, "ListDomainsForPackage").await;
    reports_whole_milliseconds(&json!(for_package), "ListDomainsForPackage");

    let for_domain = packages_of_domain(&emulator, domain, "ListPackagesForDomain").await;
    reports_whole_milliseconds(&json!(for_domain), "ListPackagesForDomain");

    // The removal's answer carries the instant the association was last touched at, so
    // the rule holds for the call that takes a package off a domain as well.
    let removed = dissociate_one(&emulator, domain, &package_id).await;
    reports_whole_milliseconds(&removed.body, "DissociatePackage");

    // And a read of the domain itself, whose own records carry instants of their own.
    let read = emulator.describe(domain).await;
    reports_whole_milliseconds(&read.body, "DescribeDomain");
}

/// One application to create, so the rule is asserted over answers that differ in what
/// the create carried beside the instants they publish.
struct ApplicationRow {
    /// What the row is, named in every failure it can produce.
    case: &'static str,
    /// The `CreateApplication` request body.
    body: fn() -> Value,
    /// The `UpdateApplication` request body sent afterwards, which is what moves the
    /// application's last-updated instant away from the instant it was created at.
    update: fn() -> Value,
}

#[tokio::test]
async fn every_reported_application_instant_sits_on_a_whole_millisecond() {
    let emulator = Emulator::new();

    // Rows differ along what a create carries — its name alone, a tagged create under a
    // client token, and one carrying an application configuration — because the rule is
    // about the resolution of the instants the answer publishes and holds whatever else
    // the record carries.
    let rows = [
        ApplicationRow {
            case: "an application created with its name alone",
            body: || json!({ "name": "instant-app-plain" }),
            update: || json!({}),
        },
        ApplicationRow {
            case: "a tagged application created under a client token",
            body: || {
                json!({
                    "name": "instant-app-tagged",
                    "clientToken": "instant-app-token",
                    "tagList": [{ "Key": "team", "Value": "search" }],
                })
            },
            update: || json!({ "dataSources": [{ "dataSourceArn": "arn:aws:s3:::instants" }] }),
        },
        ApplicationRow {
            case: "an application created with a data source",
            body: || {
                json!({
                    "name": "instant-app-sourced",
                    "dataSources": [{ "dataSourceArn": "arn:aws:s3:::instants-created" }],
                })
            },
            update: || json!({ "dataSources": [] }),
        },
    ];

    for row in rows {
        let created = create_application(&emulator, (row.body)()).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected 200, got {} with {:?}",
            row.case, created.status, created.body
        );
        reports_whole_milliseconds(&created.body, row.case);
        let id = string_member(&created.body, "id", row.case);

        // The read reports the instant the application was created at AND the instant it
        // was last changed at, so both go through the rule.
        let read = get_application(&emulator, &id).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected GetApplication to answer 200, got {} with {:?}",
            row.case, read.status, read.body
        );
        reports_whole_milliseconds(&read.body, row.case);

        // An update moves the last-updated instant to one the create did not publish,
        // which is the instant a client's change detection compares — so it is asserted
        // on the update's own answer and on the read that follows it.
        let updated = update_application(&emulator, &id, (row.update)()).await;
        assert_eq!(
            updated.status, 200,
            "case {}: expected UpdateApplication to answer 200, got {} with {:?}",
            row.case, updated.status, updated.body
        );
        reports_whole_milliseconds(&updated.body, row.case);
        reports_whole_milliseconds(&get_application(&emulator, &id).await.body, row.case);
    }

    // And the LISTING of the applications this account holds, whose rows carry the same
    // two instants the single read above reports them by.
    let listing = emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/list-applications"),
            None,
        )
        .await;
    assert_eq!(
        listing.status, 200,
        "case ListApplications: expected 200, got {} with {:?}",
        listing.status, listing.body
    );
    reports_whole_milliseconds(&listing.body, "ListApplications");
}

/// The data source the migrations below export their saved objects from: the search
/// COLLECTION shape `StartMigration` validates a source ARN against, held by the account
/// this emulator serves.
const MIGRATION_SOURCE: &str = "arn:aws:aoss:us-east-1:000000000000:collection/instantobjects";

/// The same rule on the saved-object-migration surface, whose instants the model types
/// `UpdateTimestamp` where the application surface above types them `Timestamp`: one
/// encoder writes both, so neither carries the host clock's finer precision.
///
/// The last two reads are taken once the clock has moved the job off the status the start
/// left it in, so the rule is asserted over an instant this service COMPUTED (the one a
/// status move fell due at) as well as over one it read off the clock.
#[tokio::test]
async fn every_reported_migration_instant_sits_on_a_whole_millisecond() {
    let emulator = Emulator::new();

    // An ACTIVE application holding the source the start below exports from: a job is
    // started INTO an application's workspace, out of a data source that application
    // holds.
    let application =
        application_with_source(&emulator, "instant-migrations", MIGRATION_SOURCE).await;

    let started = start_migration(
        &emulator,
        json!({
            "applicationId": application,
            "migrationOptions": {
                "source": { "datasourceArn": MIGRATION_SOURCE },
                "workspace": { "workspaceId": "ws-instants" },
            },
        }),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case StartMigration: expected 200, got {} with {:?}",
        started.status, started.body
    );
    let migration = string_member(&started.body, "migrationId", "StartMigration");

    // The job as it stands the instant the start returned, read on its own and as a row
    // of the listing of its application's jobs.
    let job = get_migration(&emulator, &migration).await;
    assert_eq!(
        job.status, 200,
        "case GetMigration: expected 200, got {} with {:?}",
        job.status, job.body
    );
    reports_whole_milliseconds(&job.body, "GetMigration");

    let jobs = list_migrations(&emulator, &application, "").await;
    assert_eq!(
        jobs.status, 200,
        "case ListMigrations: expected 200, got {} with {:?}",
        jobs.status, jobs.body
    );
    reports_whole_milliseconds(&jobs.body, "ListMigrations");

    // Once the clock has moved the job OFF the status it was started in, `updatedAt` is the
    // instant that move FELL DUE rather than one a reader read off the clock — an instant
    // this service computed, published at the same resolution as one it took from the clock.
    // The condition is "no longer the status the start left it in" rather than the one step
    // that follows: the job walks a chain of moves, so waiting for one named step would race
    // the window that step is held for on a loaded host.
    let waiting = format!("the job {migration} moving off {MIGRATION_STATUS_PENDING}");
    poll_until(&waiting, || async {
        get_migration(&emulator, &migration).await.body["status"].as_str()
            != Some(MIGRATION_STATUS_PENDING)
    })
    .await;

    let moved = get_migration(&emulator, &migration).await;
    reports_whole_milliseconds(&moved.body, "GetMigration once the clock had moved the job on");

    let moved_rows = list_migrations(&emulator, &application, "").await;
    reports_whole_milliseconds(
        &moved_rows.body,
        "ListMigrations once the clock had moved the job on",
    );
}
