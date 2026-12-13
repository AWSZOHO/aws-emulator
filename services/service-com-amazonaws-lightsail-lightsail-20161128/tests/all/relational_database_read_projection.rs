// SPDX-License-Identifier: CC0-1.0

//! What a READ of a managed relational database publishes about its windows, its
//! restorable history, the modification set and where it lives — driven over the
//! wire through the same front door a client uses.
//!
//! The rules under test, each asserted over a SET of databases rather than over
//! one call:
//!
//! * the weekly maintenance window is kept and reported with its day names in
//!   LOWER CASE, whichever case the caller wrote them in, whether the window
//!   came from the create or from a later `UpdateRelationalDatabase` — so a
//!   caller comparing the window it set with the window reported sees one
//!   spelling rather than permanent drift — while the DAILY backup window, which
//!   names no day, is kept exactly as it was written;
//! * `pendingModifiedValues` is REPORTED whether anything is waiting or not: it
//!   is the set of values about to change, and that set is empty rather than
//!   unknown on a database with nothing mid-modification;
//! * a database that retains automated backups publishes the latest point in
//!   time it can be restored to, which is never before the database was created
//!   and never after the present, and which does not move backwards; and
//! * a database created without an `availabilityZone` is placed in its Region's
//!   DEFAULT zone — the first one that Region publishes — so the zone the read
//!   reports is one a caller finds in its Region's own zone list.
//!
//! The rows differ along what the rules generalise over: both engines the
//! service publishes blueprints for, standard and high-availability bundles,
//! four Regions, the case the caller wrote its window in, and whether the create
//! named a zone at all.
//!
//! The HTTP harness is the one `instance_lifecycle.rs` already has.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state::normalized_weekly_window;

use crate::instance_lifecycle::Emulator;

/// How long a case waits for the clock to settle a new database into
/// `available`: far longer than the span this service owes the transition in, so
/// a loaded host cannot turn a settled database into a failure.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a case looks again while waiting for that state.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One database a case creates and reads back.
struct Row {
    case: &'static str,
    name: &'static str,
    blueprint_id: &'static str,
    bundle_id: &'static str,
    region: &'static str,
    /// The zone the create names, or `None` to leave it out — which is what the
    /// default-zone rule is about.
    availability_zone: Option<&'static str>,
    /// The daily backup window the create names, in the modelled
    /// `hh24:mi-hh24:mi` form.
    backup_window: &'static str,
    /// The weekly maintenance window the create names, written in the case the
    /// row is about.
    maintenance_window: &'static str,
    /// A second weekly window a later update sets, written in another case.
    updated_maintenance_window: &'static str,
}

/// The databases every case here creates.
const ROWS: &[Row] = &[
    Row {
        case: "mysql, no zone named, capitalised days",
        name: "read-projection-mysql",
        blueprint_id: "mysql_8_4",
        bundle_id: "micro_1_0",
        region: "us-west-2",
        availability_zone: None,
        backup_window: "01:00-01:30",
        maintenance_window: "Tue:17:00-Tue:17:30",
        updated_maintenance_window: "Fri:09:30-Fri:10:00",
    },
    Row {
        case: "postgres, a zone named, days in upper case",
        name: "read-projection-postgres",
        blueprint_id: "postgres_17",
        bundle_id: "large_1_0",
        region: "eu-west-3",
        availability_zone: Some("eu-west-3b"),
        backup_window: "23:45-00:30",
        maintenance_window: "SUN:03:00-SUN:04:00",
        updated_maintenance_window: "wed:12:00-wed:13:30",
    },
    Row {
        case: "mysql on a high-availability bundle, no zone named, days already lower-cased",
        name: "read-projection-mysql-ha",
        blueprint_id: "mysql_8_4",
        bundle_id: "medium_ha_1_0",
        region: "ap-northeast-1",
        availability_zone: None,
        backup_window: "04:00-05:00",
        maintenance_window: "thu:22:30-thu:23:30",
        updated_maintenance_window: "Sat:23:45-Sun:00:30",
    },
    Row {
        case: "postgres on a high-availability bundle, a zone named, mixed case",
        name: "read-projection-postgres-ha",
        blueprint_id: "postgres_13",
        bundle_id: "micro_ha_1_0",
        region: "us-east-1",
        availability_zone: Some("us-east-1c"),
        backup_window: "12:00-12:30",
        maintenance_window: "mOn:00:00-mOn:00:30",
        updated_maintenance_window: "THU:08:00-THU:08:30",
    },
];

/// The `CreateRelationalDatabase` body for `row`.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "relationalDatabaseName": row.name,
        "relationalDatabaseBlueprintId": row.blueprint_id,
        "relationalDatabaseBundleId": row.bundle_id,
        "masterDatabaseName": "appdb",
        "masterUsername": "dbadmin",
        "masterUserPassword": "Pw9#xZq!read",
        "preferredBackupWindow": row.backup_window,
        "preferredMaintenanceWindow": row.maintenance_window,
    });
    if let Some(zone) = row.availability_zone {
        body["availabilityZone"] = json!(zone);
    }
    body
}

/// Create `row`'s database and answer it once the clock has settled it into
/// `available`.
///
/// The wait is on the CONDITION — the state a read has to see — looked for again
/// until it holds or a deadline far longer than the span this service owes the
/// transition in has passed.
async fn available_database(emulator: &Emulator, row: &Row) -> Value {
    emulator
        .ok_at(None, Some(row.region), "CreateRelationalDatabase", create_body(row))
        .await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = read_database(emulator, row).await;
        if read["state"].as_str() == Some("available") {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {}: expected the database to reach available, last read {read:?}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `row`'s database, as `GetRelationalDatabase` reports it.
async fn read_database(emulator: &Emulator, row: &Row) -> Value {
    emulator
        .ok_at(
            None,
            Some(row.region),
            "GetRelationalDatabase",
            json!({"relationalDatabaseName": row.name}),
        )
        .await["relationalDatabase"]
        .clone()
}

/// The zones the Region `region` publishes, read through `GetRegions` rather
/// than written here, so no case keeps a second copy of the catalog.
///
/// A Lightsail endpoint is regional and reports the zones of its OWN Region, so
/// the read is made in `region`.
async fn zones_of(emulator: &Emulator, region: &str) -> Vec<String> {
    let body = emulator
        .ok_at(
            None,
            Some(region),
            "GetRegions",
            json!({"includeAvailabilityZones": true}),
        )
        .await;
    body["regions"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a regions array, got {body:?}"))
        .iter()
        .find(|entry| entry["name"].as_str() == Some(region))
        .unwrap_or_else(|| panic!("expected {region} in the published catalog, got {body:?}"))
        ["availabilityZones"]
        .as_array()
        .unwrap_or_else(|| panic!("expected the zones of {region}, got {body:?}"))
        .iter()
        .filter_map(|zone| zone["zoneName"].as_str().map(str::to_string))
        .collect()
}

/// RULE: the weekly maintenance window a database carries reads back with its
/// day names lower-cased, whichever case the caller wrote them in — from the
/// create and from a later update alike — while the daily backup window, which
/// names no day, reads back exactly as it was written.
#[tokio::test]
async fn the_weekly_window_reads_back_with_lower_case_day_names() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let database = available_database(&emulator, row).await;
        assert_eq!(
            database["preferredMaintenanceWindow"].as_str(),
            Some(normalized_weekly_window(row.maintenance_window).as_str()),
            "case {case}: expected the window the create named, with its days lower-cased, \
             got {database:?}"
        );
        assert_eq!(
            database["preferredBackupWindow"].as_str(),
            Some(row.backup_window),
            "case {case}: a daily window names no day, so it is kept verbatim, got {database:?}"
        );

        // The same rule on the write path a caller drives repeatedly: the window
        // it sets is the window it reads, so the comparison settles.
        emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateRelationalDatabase",
                json!({
                    "relationalDatabaseName": row.name,
                    "preferredMaintenanceWindow": row.updated_maintenance_window,
                    "applyImmediately": true,
                }),
            )
            .await;
        let updated = read_database(&emulator, row).await;
        let want = normalized_weekly_window(row.updated_maintenance_window);
        assert_eq!(
            updated["preferredMaintenanceWindow"].as_str(),
            Some(want.as_str()),
            "case {case}: expected the window the update set, with its days lower-cased, \
             got {updated:?}"
        );
        // Setting the window the read reported changes nothing, which is what
        // makes a client's compare-and-set terminate.
        emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateRelationalDatabase",
                json!({
                    "relationalDatabaseName": row.name,
                    "preferredMaintenanceWindow": want,
                    "applyImmediately": true,
                }),
            )
            .await;
        let again = read_database(&emulator, row).await;
        assert_eq!(
            again["preferredMaintenanceWindow"].as_str(),
            Some(want.as_str()),
            "case {case}: setting the reported window must report that window, got {again:?}"
        );
    }
}

/// RULE: `pendingModifiedValues` is the SET of values about to change, so a
/// database with nothing mid-modification reports it EMPTY rather than leaving
/// it out — and a database that retains automated backups publishes the latest
/// point in time it can be restored to, which lies between its creation and the
/// present and never moves backwards.
#[tokio::test]
async fn a_read_publishes_an_empty_modification_set_and_a_restorable_point() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let database = available_database(&emulator, row).await;
        assert_eq!(
            database["pendingModifiedValues"],
            json!({}),
            "case {case}: nothing is waiting, so the modification set is reported empty, \
             got {database:?}"
        );
        assert_eq!(
            database["backupRetentionEnabled"].as_bool(),
            Some(true),
            "case {case}: a new database retains automated backups, got {database:?}"
        );
        let created_at = database["createdAt"].as_f64().unwrap_or_else(|| {
            panic!("case {case}: expected a creation time, got {database:?}")
        });
        let restorable = database["latestRestorableTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case}: expected a latest restorable time, got {database:?}")
        });
        assert!(
            restorable >= created_at,
            "case {case}: the restorable history starts when the database does, expected a \
             point at or after {created_at}, got {restorable}"
        );

        // A read is a read: the point does not move backwards, and the second
        // read reports the same database.
        let again = read_database(&emulator, row).await;
        let then = again["latestRestorableTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case}: expected a latest restorable time, got {again:?}")
        });
        assert!(
            then >= restorable,
            "case {case}: expected the restorable point not to move backwards, got {then} \
             after {restorable}"
        );

        // Turning automated backup retention OFF takes the restorable history
        // with it: there is then no point in time to restore to.
        emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateRelationalDatabase",
                json!({
                    "relationalDatabaseName": row.name,
                    "disableBackupRetention": true,
                    "applyImmediately": true,
                }),
            )
            .await;
        let without_backups = read_database(&emulator, row).await;
        assert_eq!(
            without_backups["backupRetentionEnabled"].as_bool(),
            Some(false),
            "case {case}: expected retention to be off, got {without_backups:?}"
        );
        assert!(
            without_backups["latestRestorableTime"].is_null(),
            "case {case}: a database that keeps no automated backup can be restored to no \
             point at all, got {without_backups:?}"
        );
    }
}

/// RULE: a database created without an `availabilityZone` is placed in its
/// Region's DEFAULT zone — the first zone that Region publishes — and one
/// created WITH a zone is placed in the zone the request named; either way the
/// zone the read reports is one of that Region's published zones.
#[tokio::test]
async fn a_database_lands_in_its_regions_default_zone_when_the_request_names_none() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let database = available_database(&emulator, row).await;
        let published = zones_of(&emulator, row.region).await;
        let reported = database["location"]["availabilityZone"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a zone, got {database:?}"))
            .to_string();
        assert_eq!(
            database["location"]["regionName"].as_str(),
            Some(row.region),
            "case {case}: expected the Region the request was signed for, got {database:?}"
        );
        assert!(
            published.contains(&reported),
            "case {case}: expected one of the zones {published:?} its Region publishes, \
             got {reported:?}"
        );
        let want = match row.availability_zone {
            Some(zone) => zone.to_string(),
            None => published
                .first()
                .cloned()
                .unwrap_or_else(|| panic!("case {case}: expected {} to publish a zone", row.region)),
        };
        assert_eq!(
            reported, want,
            "case {case}: expected the zone the request named, or its Region's default zone \
             when it named none, got {database:?}"
        );
    }
}
