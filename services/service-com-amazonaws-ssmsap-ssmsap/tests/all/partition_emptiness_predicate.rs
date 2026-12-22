// SPDX-License-Identifier: CC0-1.0

//! What makes a Region partition EMPTY — the predicate the store reclaims a partition by
//! — driven over the wire.
//!
//! RULE under test: a Region partition holds nothing, and is therefore reclaimed by the
//! next request, exactly when NONE of the things it holds is left: no application, no
//! operation record of either kind, no tag set and no resource permission grant. Ending
//! the registrations of a Region does not by itself get it there. A deregistration takes
//! the application and what was held FOR it — its tags, the permissions granted on its
//! resources — and leaves the records of the calls already made, since those are the
//! history each reader resolves by the ids the calls handed out. So a Region whose LAST
//! application has been deregistered still holds something and keeps its partition; only
//! once its record stores are empty too does the next request reclaim it, and reclaiming
//! it changes no answer.
//!
//! The rows span what the rule generalises over: what the Region held besides its
//! registration records when the last application went away (nothing, the tags the
//! registration carried, a resource permission granted on its database, a configuration
//! check run started against it), and how many applications the Region held (one, two).
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Two things are done through `crate::state`: COUNTING what the
//! partition holds, which no response reports, and EMPTYING its record stores — the one
//! state no API of this service reaches, since a record leaves a store only by eviction
//! once it passes `MAX_RETAINED_OPERATIONS`, which no suite can drive in reasonable time.

use serde_json::{json, Value};

use service_com_amazonaws_ssmsap_ssmsap::ops::types::PERMISSION_ACTION_TYPE_VALUES;

use crate::application_lifecycle::{rendered, settle, Emulator, Reply, REGION};
use crate::configuration_checks::{started, string_field};
use crate::resource_permissions::put;
use crate::resource_tags::{database_arn, registration};

/// The SAP HANA database name every registration of this suite declares a credential for,
/// so the database a grant targets is one the Region really holds.
const DATABASE: &str = "HDB";

/// One row: what the Region holds when its last application is deregistered.
struct Case {
    label: &'static str,
    /// The applications registered in the Region, every one of them deregistered before
    /// the assertions are made.
    applications: &'static [&'static str],
    /// The tags each registration carries, held for its ARN until it is deregistered.
    tags: &'static [(&'static str, &'static str)],
    /// Whether a resource permission is granted on each application's HANA database.
    grant: bool,
    /// Whether a configuration check run is started against each application.
    check: bool,
}

/// The rows.
const CASES: &[Case] = &[
    Case {
        label: "one registration and nothing else",
        applications: &["empty-one"],
        tags: &[],
        grant: false,
        check: false,
    },
    Case {
        label: "a registration carrying tags",
        applications: &["empty-tagged"],
        tags: &[("env", "dev"), ("tier", "1")],
        grant: false,
        check: false,
    },
    Case {
        label: "a registration with a grant on its database",
        applications: &["empty-granted"],
        tags: &[],
        grant: true,
        check: false,
    },
    Case {
        label: "a registration with a configuration check run",
        applications: &["empty-checked"],
        tags: &[],
        grant: false,
        check: true,
    },
    Case {
        label: "two registrations, both deregistered",
        applications: &["empty-first", "empty-second"],
        tags: &[("owner", "sap-team")],
        grant: false,
        check: false,
    },
];

/// What the Region's partition holds, store by store, plus the predicate the store
/// reclaims it by.
#[derive(Debug, PartialEq, Eq)]
struct Held {
    applications: usize,
    operations: usize,
    configuration_checks: usize,
    tagged_resources: usize,
    permission_targets: usize,
    /// `RegionState::is_empty` — what `settle` reclaims a partition on.
    empty: bool,
    /// Whether the store holds a partition for the Region at all.
    partition: bool,
    /// How many partitions the whole store holds.
    partitions: usize,
}

/// Read what the Region's partition holds. No response reports any of it.
fn held(emulator: &Emulator) -> Held {
    let mut held = Held {
        applications: 0,
        operations: 0,
        configuration_checks: 0,
        tagged_resources: 0,
        permission_targets: 0,
        empty: true,
        partition: false,
        partitions: 0,
    };
    emulator.with_state(|state| {
        let region = state.region(REGION);
        held = Held {
            applications: region.applications.len(),
            operations: region.operations.len(),
            configuration_checks: region.configuration_check_operations.len(),
            tagged_resources: region.tags_by_arn.len(),
            permission_targets: region.resource_permissions.len(),
            empty: region.is_empty(),
            partition: state.holds_region(REGION),
            partitions: state.region_count(),
        };
    });
    held
}

/// Empty both record stores of the Region's partition — what eviction above
/// `MAX_RETAINED_OPERATIONS` does to them, and the only way they ever empty, so it is
/// planted here rather than driven through ten thousand calls.
fn forget_records(emulator: &Emulator) {
    emulator.with_state(|state| {
        let region = state.region_entry(REGION);
        region.operations.clear();
        region.configuration_check_operations.clear();
    });
}

/// The `OperationId` a reply handed out.
fn operation_id(label: &str, reply: &Reply) -> String {
    reply
        .member("OperationId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {label:?}: expected an OperationId, got {reply:?}"))
        .to_string()
}

/// A `RegisterApplication` body for `id` carrying `tags` and declaring [`DATABASE`].
fn body(id: &str, tags: &[(&str, &str)]) -> Value {
    let owned: Vec<(String, String)> = tags
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    registration(id, &owned, Some(&[DATABASE]))
}

#[tokio::test]
async fn a_deregistered_region_still_holds_the_records_of_its_calls_and_keeps_its_partition() {
    for case in CASES {
        let label = case.label;
        let emulator = Emulator::new();

        // What a listing answers for a Region nothing was ever written in, and the fact
        // that answering it minted no partition.
        let baseline = rendered(&emulator.send("/list-applications", json!({})).await);
        assert_eq!(
            held(&emulator).partitions,
            0,
            "case {label:?}: a read must mint no partition, got {:?}",
            held(&emulator)
        );

        let mut records: Vec<String> = Vec::new();
        for id in case.applications {
            let reply = emulator.send("/register-application", body(id, case.tags)).await;
            assert_eq!(
                reply.status, 200,
                "case {label:?}: expected 200 from RegisterApplication for {id:?}, got {reply:?}"
            );
            records.push(operation_id(label, &reply));
        }

        // A grant targets a database, and a check run is started against an application
        // whose registration has completed, so both rows wait out the clock first.
        if case.grant || case.check {
            settle().await;
        }
        if case.grant {
            for id in case.applications {
                let target = database_arn(REGION, id, DATABASE);
                let source = database_arn(REGION, "empty-source", DATABASE);
                let reply = put(
                    &emulator,
                    &target,
                    PERMISSION_ACTION_TYPE_VALUES[0],
                    &source,
                )
                .await;
                assert_eq!(
                    reply.status, 200,
                    "case {label:?}: expected 200 from PutResourcePermission on {target}, got \
                     {reply:?}"
                );
            }
        }
        let mut runs: Vec<String> = Vec::new();
        if case.check {
            for id in case.applications {
                let reply = emulator.start_checks(json!({ "ApplicationId": id })).await;
                assert_eq!(
                    reply.status, 200,
                    "case {label:?}: expected 200 from StartConfigurationChecks for {id:?}, got \
                     {reply:?}"
                );
                runs.extend(started(&reply).iter().map(|run| string_field(run, "Id")));
            }
            assert!(
                !runs.is_empty(),
                "case {label:?}: a start files at least one run"
            );
        }

        // Every registration of the Region ends here.
        for id in case.applications {
            let reply = emulator
                .send("/deregister-application", json!({ "ApplicationId": id }))
                .await;
            assert_eq!(
                reply.status, 200,
                "case {label:?}: expected 200 from DeregisterApplication for {id:?}, got {reply:?}"
            );
        }

        // What the Region holds now: no application, nothing held FOR a registration —
        // and the records of the calls already made, which is something, so the partition
        // is NOT empty and the next request keeps it.
        let after = held(&emulator);
        assert_eq!(
            (
                after.applications,
                after.tagged_resources,
                after.permission_targets
            ),
            (0, 0, 0),
            "case {label:?}: a deregistration takes the application and what was held for it, \
             got {after:?}"
        );
        assert_eq!(
            after.operations,
            records.len(),
            "case {label:?}: expected the {} registration records to stay, got {after:?}",
            records.len()
        );
        assert_eq!(
            after.configuration_checks > 0,
            case.check,
            "case {label:?}: expected check runs held only where the row started some, got \
             {after:?}"
        );
        assert!(
            !after.empty && after.partition && after.partitions == 1,
            "case {label:?}: a Region still holding the records of its calls is not empty and \
             keeps its partition, got {after:?}"
        );

        // And those records are observable: every id the calls handed out still resolves.
        for record in &records {
            let reply = emulator
                .send("/get-operation", json!({ "OperationId": record }))
                .await;
            assert_eq!(
                reply.status, 200,
                "case {label:?}: the record {record:?} of a call already made still resolves, got \
                 {reply:?}"
            );
        }
        for run in &runs {
            let reply = emulator.get_check(run).await;
            assert_eq!(
                reply.status, 200,
                "case {label:?}: the check run {run:?} still resolves, got {reply:?}"
            );
        }

        // Once the records leave the store as well, the partition holds nothing at all —
        // and THAT is the state the next request reclaims it from, whatever operation that
        // request is, without changing the answer it gives.
        forget_records(&emulator);
        let emptied = held(&emulator);
        assert!(
            emptied.empty && emptied.partition,
            "case {label:?}: with its records gone the partition holds nothing, got {emptied:?}"
        );
        let reply = emulator.send("/list-applications", json!({})).await;
        assert_eq!(
            rendered(&reply),
            baseline,
            "case {label:?}: an emptied partition must change no response, expected {baseline:?}, \
             got {:?}",
            rendered(&reply)
        );
        let reclaimed = held(&emulator);
        assert!(
            !reclaimed.partition && reclaimed.partitions == 0,
            "case {label:?}: the emptied partition must be reclaimed, got {reclaimed:?}"
        );
    }
}
