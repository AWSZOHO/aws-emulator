// SPDX-License-Identifier: CC0-1.0

//! When a Glue usage profile reports a last-modified instant, and what it reports.
//!
//! RULE — a usage profile's last-modified instant records a MODIFICATION rather than
//! restating the create: a profile no write has modified since it was created carries no
//! last-modified instant at all, and the member appears with the first `UpdateUsageProfile`,
//! carrying that write's instant — which is after the create's and moves again with every
//! later update, while the create instant never moves. `GetUsageProfile` and the profile's
//! `ListUsageProfiles` entry report it identically, because both project the one stored
//! record.
//!
//! The members the two answers share are the ones asserted to agree
//! (`smithy_query(query="shape", shape="UsageProfileDefinition")`): `Name`, `Description`,
//! `CreatedOn` and `LastModifiedOn`. `LastModifiedOn` is modelled optional and carries no
//! default, so an OMITTED member is what "nothing has modified this profile" looks like on
//! the wire, and a client reading the member's absence that way is answered.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows of each table differ along what the rule generalises over: which members the
//! create carried, the form and size of the configuration stored, which members the update
//! names, and how many writes have landed on the profile.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::ComAmazonawsGlueAwsglueState;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, emulator_on, ok};

/// The members a `UsageProfileDefinition` shares with the `GetUsageProfileResponse`, which
/// are the ones a listing entry must report identically to the single-profile read
/// (`smithy_query(query="shape", shape="UsageProfileDefinition")`). The listing's shape
/// carries no `Configuration`, so that member is not among them.
const SHARED_MEMBERS: [&str; 4] = ["Name", "Description", "CreatedOn", "LastModifiedOn"];

/// A whole epoch second well in the past, which the tables below park a profile's stored
/// instants at so the move an update owes the last-modified member is observable without
/// waiting on the clock's resolution. Any second of this era does.
const SEEDED_SECONDS: u64 = 1_700_000_000;

/// The page size the listing is walked in: inside `MaxResults`'s own range, "range 1..200"
/// (`smithy_query(query="operation", operation="ListUsageProfiles")`).
const PAGE_SIZE: i32 = 25;

/// The `GetUsageProfile` answer for `name`.
async fn get(router: &MultiServiceRouter, name: &str) -> Value {
    ok(router, "GetUsageProfile", &json!({ "Name": name })).await
}

/// The member `member` of `body`, with awsJson's `null` read as the member being absent.
fn reported<'a>(body: &'a Value, member: &str) -> Option<&'a Value> {
    body.get(member).filter(|value| !value.is_null())
}

/// The timestamp member `member` of `body`, as seconds since the epoch.
fn instant(case: &str, member: &str, body: &Value) -> f64 {
    reported(body, member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case}: {member} must be a timestamp, got {body}"))
}

/// The profile `name`'s `ListUsageProfiles` entry, found by walking the listing one page at
/// a time — so the entry asserted against is the one a paging client would hold.
async fn listed_entry(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({ "MaxResults": PAGE_SIZE });
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let page = ok(router, "ListUsageProfiles", &request).await;
        let profiles = page
            .get("Profiles")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: a page must carry Profiles, got {page}"))
            .clone();
        if let Some(entry) = profiles
            .into_iter()
            .find(|entry| entry.get("Name").and_then(Value::as_str) == Some(name))
        {
            return entry;
        }
        match page.get("NextToken").and_then(Value::as_str) {
            Some(cursor) => token = Some(cursor.to_string()),
            None => panic!("case {case}: the listing must report profile {name:?}, got {page}"),
        }
    }
}

/// Assert that the listing reports the profile exactly as the single-profile read does, over
/// every member the two shapes share.
async fn assert_listing_agrees(router: &MultiServiceRouter, case: &str, name: &str, read: &Value) {
    let entry = listed_entry(router, case, name).await;
    for member in SHARED_MEMBERS {
        assert_eq!(
            reported(&entry, member),
            reported(read, member),
            "case {case}: the listed {member} must be the one GetUsageProfile reports, got \
             {entry} against {read}"
        );
    }
}

/// Park the stored instants of profile `name` at `created_on` and `last_modified_on`, so a
/// write's move is observable against a fixed instant rather than against the clock's
/// resolution.
fn seed_instants(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    created_on: SystemTime,
    last_modified_on: Option<SystemTime>,
) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let profile = store
        .usage_profiles
        .get_mut(name)
        .unwrap_or_else(|| panic!("the store must hold usage profile {name:?}"));
    profile.created_on = created_on;
    profile.last_modified_on = last_modified_on;
}

/// One job configuration that configures the capacity pair, which the service requires
/// defaulted together (`crate::usage_profile_job_worker_defaults`).
fn capacity_configuration(workers: &str) -> Value {
    json!({
        "JobConfiguration": {
            "numberOfWorkers": { "DefaultValue": workers, "MinValue": "1", "MaxValue": "10" },
            "workerType": { "DefaultValue": "G.1X" },
        },
    })
}

// ---------------------------------------------------------------------------
// Nothing has modified it yet
// ---------------------------------------------------------------------------

/// A profile straight from its create reports when it was created and NO last-modified
/// instant — in the single read and in the listing entry alike, and still after a second
/// read, because reading a profile does not modify it.
#[tokio::test]
async fn a_profile_no_write_has_modified_reports_no_modification_instant() {
    let router = emulator();

    // (case, the create request) — the rows differ in which optional members the create
    // carried and in the form and size of the configuration it stored.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a description and one job parameter",
            json!({
                "Name": "nightly-bounds",
                "Description": "worker bounds for nightly jobs",
                "Configuration": capacity_configuration("3"),
            }),
        ),
        (
            "no description at all",
            json!({
                "Name": "undescribed-profile",
                "Configuration": capacity_configuration("5"),
            }),
        ),
        (
            // `DescriptionString` has "len 0..2048", so the empty string is a description a
            // create may name.
            "the empty description",
            json!({
                "Name": "empty-description-profile",
                "Description": "",
                "Configuration": capacity_configuration("2"),
            }),
        ),
        (
            "a configuration that configures nothing",
            json!({ "Name": "bare-profile", "Configuration": {} }),
        ),
        (
            "a session parameter alone",
            json!({
                "Name": "session-profile",
                "Description": "sessions only",
                "Configuration": {
                    "SessionConfiguration": {
                        "idleTimeout": { "DefaultValue": "30", "MinValue": "1", "MaxValue": "60" },
                    },
                },
            }),
        ),
        (
            "both sections, several parameters, and tags",
            json!({
                "Name": "broad-profile",
                "Description": "job and session bounds",
                "Configuration": {
                    "JobConfiguration": {
                        "numberOfWorkers": {
                            "DefaultValue": "4",
                            "MinValue": "2",
                            "MaxValue": "8",
                        },
                        "workerType": { "DefaultValue": "G.2X" },
                        "maxCapacity": { "DefaultValue": "6", "MinValue": "2", "MaxValue": "8" },
                    },
                    "SessionConfiguration": {
                        "idleTimeout": { "DefaultValue": "15", "MinValue": "1", "MaxValue": "60" },
                        "timeout": { "DefaultValue": "60" },
                    },
                },
                "Tags": { "owner": "data-platform" },
            }),
        ),
    ];

    for (case, request) in &rows {
        let name = request["Name"].as_str().expect("the row carries a Name");
        ok(&router, "CreateUsageProfile", request).await;

        let read = get(&router, name).await;
        let created_on = instant(case, "CreatedOn", &read);
        assert!(
            created_on > 0.0,
            "case {case}: expected the create's instant, got {created_on}"
        );
        assert_eq!(
            reported(&read, "LastModifiedOn"),
            None,
            "case {case}: nothing has modified this profile, so GetUsageProfile must report \
             no LastModifiedOn, got {read}"
        );
        assert_listing_agrees(&router, case, name, &read).await;

        // Reading a profile is not a write to it: the member a read reported absent stays
        // absent, and the create instant stays where it was.
        let again = get(&router, name).await;
        assert_eq!(
            reported(&again, "LastModifiedOn"),
            None,
            "case {case}: a read must not stamp LastModifiedOn, got {again}"
        );
        assert_eq!(
            instant(case, "CreatedOn", &again),
            created_on,
            "case {case}: two reads must report one CreatedOn, got {read} then {again}"
        );
    }
}

/// A name whose profile was deleted and created again addresses a NEW record: the
/// modification instant the old record had carried is not reported for the new one.
#[tokio::test]
async fn a_recreated_profile_reports_no_modification_instant_again() {
    let router = emulator();
    let name = "rebuilt-profile";
    let create = json!({
        "Name": name,
        "Description": "the first record",
        "Configuration": capacity_configuration("3"),
    });

    ok(&router, "CreateUsageProfile", &create).await;
    ok(
        &router,
        "UpdateUsageProfile",
        &json!({ "Name": name, "Configuration": capacity_configuration("4") }),
    )
    .await;
    let modified = get(&router, name).await;
    assert!(
        reported(&modified, "LastModifiedOn").is_some(),
        "case the first record: the update must stamp LastModifiedOn, got {modified}"
    );

    ok(&router, "DeleteUsageProfile", &json!({ "Name": name })).await;
    ok(&router, "CreateUsageProfile", &create).await;

    let read = get(&router, name).await;
    assert_eq!(
        reported(&read, "LastModifiedOn"),
        None,
        "case the second record: a re-created profile has been modified by nothing, so it \
         must report no LastModifiedOn, got {read}"
    );
    assert_listing_agrees(&router, "the second record", name, &read).await;
}

// ---------------------------------------------------------------------------
// A write has modified it
// ---------------------------------------------------------------------------

/// The first `UpdateUsageProfile` stamps the last-modified instant, at a point after the
/// create's, and leaves the create's where it was — reported the same way by the read and by
/// the listing entry.
#[tokio::test]
async fn an_update_stamps_the_modification_instant_and_keeps_the_create_instant() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let seeded = SystemTime::UNIX_EPOCH + Duration::from_secs(SEEDED_SECONDS);
    let seeded_epoch = SEEDED_SECONDS as f64;

    // (case, the create request, the update request) — the rows differ in which optional
    // members each write carries and in the configuration the update stores.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "an update naming a revised description",
            json!({
                "Name": "revised-profile",
                "Description": "worker bounds for nightly jobs",
                "Configuration": capacity_configuration("3"),
            }),
            json!({
                "Name": "revised-profile",
                "Description": "worker bounds for nightly and hourly jobs",
                "Configuration": capacity_configuration("3"),
            }),
        ),
        (
            "an update naming no description, over a profile created without one",
            json!({
                "Name": "undescribed-update",
                "Configuration": capacity_configuration("5"),
            }),
            json!({
                "Name": "undescribed-update",
                "Configuration": {
                    "SessionConfiguration": {
                        "idleTimeout": { "DefaultValue": "20", "MinValue": "1", "MaxValue": "60" },
                    },
                },
            }),
        ),
        (
            "an update that stores the very configuration the create did",
            json!({
                "Name": "unchanged-configuration",
                "Description": "unchanged",
                "Configuration": capacity_configuration("4"),
            }),
            json!({
                "Name": "unchanged-configuration",
                "Configuration": capacity_configuration("4"),
            }),
        ),
        (
            "an update that empties the configuration",
            json!({
                "Name": "emptied-configuration",
                "Description": "had both sections",
                "Configuration": capacity_configuration("6"),
            }),
            json!({ "Name": "emptied-configuration", "Configuration": {} }),
        ),
    ];

    for (case, create, update) in &rows {
        let name = create["Name"].as_str().expect("the row carries a Name");
        ok(&router, "CreateUsageProfile", create).await;
        // Park the create instant in the past, so the instant the update stamps is after it
        // whatever resolution the host clock reports.
        seed_instants(&engine, name, seeded, None);

        ok(&router, "UpdateUsageProfile", update).await;

        let read = get(&router, name).await;
        assert_eq!(
            instant(case, "CreatedOn", &read),
            seeded_epoch,
            "case {case}: an update must not move CreatedOn, got {read}"
        );
        let last_modified_on = instant(case, "LastModifiedOn", &read);
        assert!(
            last_modified_on > seeded_epoch,
            "case {case}: expected a LastModifiedOn after the create's {seeded_epoch}, got \
             {last_modified_on}"
        );
        assert_listing_agrees(&router, case, name, &read).await;
    }
}

/// Every later update moves the instant forward again: the member is the instant of the LAST
/// write to the profile, not of the first one.
#[tokio::test]
async fn every_later_update_moves_the_modification_instant_forward() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    let name = "repeatedly-updated";
    let created = SystemTime::UNIX_EPOCH + Duration::from_secs(SEEDED_SECONDS);

    ok(
        &router,
        "CreateUsageProfile",
        &json!({
            "Name": name,
            "Description": "the first configuration",
            "Configuration": capacity_configuration("2"),
        }),
    )
    .await;

    // Each round parks the stored instants one minute further on than the last and then
    // writes: the instant the write stamps must be after the parked one every time, and the
    // create instant must stay where the create put it.
    let mut previous = created;
    for round in 0..3u64 {
        let case = format!("update {round}");
        seed_instants(&engine, name, created, Some(previous));
        ok(
            &router,
            "UpdateUsageProfile",
            &json!({
                "Name": name,
                "Description": format!("configuration {round}"),
                "Configuration": capacity_configuration("3"),
            }),
        )
        .await;

        let read = get(&router, name).await;
        assert_eq!(
            instant(&case, "CreatedOn", &read),
            SEEDED_SECONDS as f64,
            "case {case}: an update must not move CreatedOn, got {read}"
        );
        let parked = previous
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the parked instant is after the epoch")
            .as_secs_f64();
        let last_modified_on = instant(&case, "LastModifiedOn", &read);
        assert!(
            last_modified_on > parked,
            "case {case}: expected a LastModifiedOn after the parked {parked}, got \
             {last_modified_on}"
        );
        assert_listing_agrees(&router, &case, name, &read).await;
        previous = created + Duration::from_secs(60 * (round + 1));
    }
}
