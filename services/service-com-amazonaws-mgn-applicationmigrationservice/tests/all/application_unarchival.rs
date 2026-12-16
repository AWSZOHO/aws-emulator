// SPDX-License-Identifier: CC0-1.0

//! `UnarchiveApplication` end to end over HTTP: which applications it can restore, what
//! unarchiving WRITES, and which requests it refuses.
//!
//! THE RULE UNDER TEST: `UnarchiveApplication` acts on one of the account's applications,
//! resolved by its `applicationID` alone, and records that one application as no longer
//! archived — the status is written on the stored record, every other member of the record
//! stays as it stood, and the answer is the record every later reader reports, so the
//! application is listed as active again, is addressable by its id (a further archive of it
//! is served) and once more accepts the requests an archived application refuses. An
//! `applicationID` that names no application of the account — nothing at all, or an
//! application another account holds — is the modelled `ResourceNotFoundException` (404)
//! with nothing written; an application that is NOT archived is one the account holds, so
//! the call is served and leaves the record exactly as it stands (archiving is the mirror
//! operation but NOT the mirror rule: it takes an application out of the account's active
//! inventory, so it resolves only one still in it); and an account this service holds no
//! initialization of is told about the ACCOUNT ahead of the application
//! (`UninitializedAccountException`, 400).
//!
//! The rows differ along what the rule generalises over: what the application carries (name
//! only, a description, tags, the modelled maximum lengths, a single-character name), whether
//! it is in a wave while archived, whether the request names the served account explicitly,
//! and how many archive/unarchive cycles the same application goes through. The recorded
//! `UnarchiveApplication(applicationID=<one id>)` on an application an `ArchiveApplication`
//! had just archived is one row.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the application is read back
//! through this service's own `ListApplications`. The harness (`Mgn`) and the creation
//! helpers are the ones `application_lifecycle.rs` and `wave_application_membership.rs`
//! define.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::Application;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::wave_application_membership::{associate, create_application, create_wave};

/// The status the model states for `UnarchiveApplication`
/// (`smithy_query(query="operation",operation="UnarchiveApplication")`: `http.code` 200),
/// which is `ArchiveApplication`'s and `UpdateApplication`'s too.
const UNARCHIVE_STATUS: u16 = 200;
const ARCHIVE_STATUS: u16 = 200;
const UPDATE_STATUS: u16 = 200;

/// `AssociateApplications`' modelled success status
/// (`smithy_query(query="operation",operation="AssociateApplications")`: `http.code` 200).
const ASSOCIATE_STATUS: u16 = 200;

/// `CreateApplication`'s modelled success status.
const CREATE_STATUS: u16 = 201;

/// `ListApplications`' modelled success status.
const LIST_STATUS: u16 = 200;

/// The modelled refusal for an id the account holds no record of
/// (`ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for a request that conflicts with a resource's current state
/// (`ConflictException`, `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The modelled refusal for an account this service is not initialized in
/// (`UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;

/// The `resourceType` an application refusal names: the modelled resource shape
/// `com.amazonaws.mgn#ApplicationResource` without the `Resource` suffix.
const APPLICATION_RESOURCE_TYPE: &str = "Application";

/// An `applicationID` in the modelled shape (`^app-[0-9a-zA-Z]{17}$`) that no application
/// holds.
const ABSENT_APPLICATION_ID: &str = "app-YYYYYYYYYYYYYYYYY";

/// The `ApplicationProgressStatus` an archived application's aggregated status reports —
/// archiving an application is the end of migrating it — and the one bringing it back leaves,
/// which is the progress its source servers imply while nothing has started migrating one
/// (`smithy_query(query="shape",shape="ApplicationProgressStatus")`).
const ARCHIVED_PROGRESS: &str = "COMPLETED";
const RESTORED_PROGRESS: &str = "NOT_STARTED";

/// One unarchival case: the `CreateApplication` body the record comes from, whether the
/// application is in a wave while it is archived, whether the unarchive call names the served
/// account, and how many archive/unarchive cycles the application goes through.
struct Case {
    case: &'static str,
    create: Value,
    in_a_wave: bool,
    names_the_account: bool,
    cycles: usize,
}

/// The class a restorable application spans: what the application carries, whether it is in a
/// wave, whether the request names the served account, and how often the same application is
/// archived and restored.
fn unarchival_cases() -> Vec<Case> {
    vec![
        Case {
            case: "name only",
            create: json!({"name": "billing-app"}),
            in_a_wave: false,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "name, description and tags",
            create: json!({
                "name": "inventory",
                "description": "demo",
                "tags": {"env": "dev", "team": "migration"},
            }),
            in_a_wave: false,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "an application that is in a wave",
            create: json!({"name": "SAP ERP  prod (wave 1)", "description": "line one"}),
            in_a_wave: true,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "the unarchive request names the served account",
            create: json!({"name": "explicit-account"}),
            in_a_wave: false,
            names_the_account: true,
            cycles: 1,
        },
        Case {
            // The modelled maxima: `name` @length 1..256, `description` @length 0..600
            // (`smithy_query(query="operation",operation="UnarchiveApplication")`).
            case: "the modelled maximum name and description",
            create: json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
            in_a_wave: false,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "a single-character name and an empty description",
            create: json!({"name": "a", "description": ""}),
            in_a_wave: false,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "three archive/unarchive cycles of one application",
            create: json!({"name": "cycled-app", "tags": {"tier": "billing"}}),
            in_a_wave: false,
            names_the_account: false,
            cycles: 3,
        },
    ]
}

/// `CreateApplication` with `request`, answering the `applicationID` of the created record.
async fn create_application_from(mgn: &Mgn, case: &str, request: &Value) -> String {
    let (status, created) = mgn.call("CreateApplication", request).await;
    assert_eq!(
        status, CREATE_STATUS,
        "case {case:?}: CreateApplication expected {CREATE_STATUS}, got {status} with {created:?}"
    );
    created["applicationID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no applicationID in {created:?}"))
        .to_string()
}

/// `ArchiveApplication`, asserting the modelled success and an archived record.
async fn archive(mgn: &Mgn, case: &str, request: &Value) -> Value {
    let (status, archived) = mgn.call("ArchiveApplication", request).await;
    assert_eq!(
        (status, archived["isArchived"].as_bool()),
        (ARCHIVE_STATUS, Some(true)),
        "case {case:?}: ArchiveApplication({request:?}) expected {ARCHIVE_STATUS} and an archived \
         record, got {status} with {archived:?}"
    );
    archived
}

/// `UnarchiveApplication` for `request`, answering the status and the parsed body.
async fn unarchive(mgn: &Mgn, request: &Value) -> (u16, Value) {
    mgn.call("UnarchiveApplication", request).await
}

/// The one application `application_id` names, as `ListApplications` reports it.
async fn listed(mgn: &Mgn, case: &str, application_id: &str) -> Value {
    let (status, body) = mgn
        .call(
            "ListApplications",
            &json!({"filters": {"applicationIDs": [application_id]}}),
        )
        .await;
    assert_eq!(
        status, LIST_STATUS,
        "case {case:?}: ListApplications expected {LIST_STATUS}, got {status} with {body:?}"
    );
    let items = body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: ListApplications must report exactly {application_id:?}, got {body:?}"
    );
    items[0].clone()
}

/// The `applicationID`s `ListApplications` selects with the `isArchived` filter set to
/// `archived`.
async fn ids_archived(mgn: &Mgn, case: &str, archived: bool) -> Vec<String> {
    let (status, body) = mgn
        .call(
            "ListApplications",
            &json!({"filters": {"isArchived": archived}}),
        )
        .await;
    assert_eq!(
        status, LIST_STATUS,
        "case {case:?}: ListApplications expected {LIST_STATUS}, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["applicationID"].as_str().map(ToString::to_string))
        .collect()
}

/// Whether the stored application `application_id` names in `account` is archived, read
/// straight off the store for a case whose refusal leaves no operation able to report it.
fn stored_is_archived(mgn: &Mgn, case: &str, account: &str, application_id: &str) -> bool {
    mgn.store()
        .lock()
        .application_of(account, application_id)
        .unwrap_or_else(|| panic!("case {case:?}: {application_id:?} is in the store"))
        .is_archived()
}

/// RULE: an archived application is restored — the status is recorded on the stored record,
/// nothing else about it moves, and every reader of the application reports what the
/// unarchive answered.
#[tokio::test]
async fn unarchiving_records_the_status_on_the_record_every_reader_reports() {
    for Case {
        case,
        create: request,
        in_a_wave,
        names_the_account,
        cycles,
    } in unarchival_cases()
    {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let id = create_application_from(&mgn, case, &request).await;
        if in_a_wave {
            let wave_id = create_wave(&mgn, case, "cutover-wave").await;
            associate(
                &mgn,
                case,
                &json!({"waveID": wave_id, "applicationIDs": [id.clone()]}),
            )
            .await;
        }
        let unarchive_request = if names_the_account {
            json!({"applicationID": id, "accountID": EMULATOR_ACCOUNT})
        } else {
            json!({"applicationID": id})
        };

        for cycle in 0..cycles {
            archive(&mgn, case, &json!({"applicationID": id})).await;
            let archived = listed(&mgn, case, &id).await;

            let (status, restored) = unarchive(&mgn, &unarchive_request).await;
            assert_eq!(
                status, UNARCHIVE_STATUS,
                "case {case:?} cycle {cycle}: UnarchiveApplication expected {UNARCHIVE_STATUS}, \
                 got {status} with {restored:?}"
            );
            assert_eq!(
                restored["isArchived"],
                json!(false),
                "case {case:?} cycle {cycle}: the restored record reports isArchived false, got \
                 {restored:?}"
            );

            // Only the archival status, the instant the record was last modified and the
            // progress the archival implies move — the wave the application belongs to, and
            // the health and the source-server count of its aggregated status, included.
            for member in [
                "applicationID",
                "arn",
                "name",
                "description",
                "tags",
                "waveID",
                "creationDateTime",
            ] {
                assert_eq!(
                    restored.get(member),
                    archived.get(member),
                    "case {case:?} cycle {cycle}: unarchiving must leave {member} as it stood \
                     ({:?}), got {:?}",
                    archived.get(member),
                    restored.get(member)
                );
            }
            // Bringing an application back makes its aggregated progress again the one its
            // source servers imply — a source server starts migrating only when something
            // starts it — where archiving it had left that progress complete; everything else
            // the aggregated status reports stands as it did.
            let archived_status = &archived["applicationAggregatedStatus"];
            let restored_status = &restored["applicationAggregatedStatus"];
            assert_eq!(
                (
                    archived_status["progressStatus"].as_str(),
                    restored_status["progressStatus"].as_str()
                ),
                (Some(ARCHIVED_PROGRESS), Some(RESTORED_PROGRESS)),
                "case {case:?} cycle {cycle}: the archived record's progress is \
                 {ARCHIVED_PROGRESS} and the restored one's {RESTORED_PROGRESS}, got \
                 {archived_status:?} then {restored_status:?}"
            );
            for member in ["healthStatus", "totalSourceServers"] {
                assert_eq!(
                    restored_status.get(member),
                    archived_status.get(member),
                    "case {case:?} cycle {cycle}: unarchiving must leave the aggregated \
                     {member} as it stood ({:?}), got {:?}",
                    archived_status.get(member),
                    restored_status.get(member)
                );
            }
            let status_updated = restored_status["lastUpdateDateTime"]
                .as_str()
                .unwrap_or("<absent>")
                .to_string();
            let status_was_updated = archived_status["lastUpdateDateTime"]
                .as_str()
                .unwrap_or("<absent>");
            assert!(
                status_updated.as_str() >= status_was_updated,
                "case {case:?} cycle {cycle}: the aggregated status records when the progress \
                 moved, no earlier than the archive {status_was_updated:?}, got \
                 {status_updated:?}"
            );
            // The model's `ISO8601DatetimeString`: 19..32 characters ending in `Z`. The
            // fraction is padded to a fixed width, so these strings order as their instants
            // do and the record was last modified no earlier than it was archived.
            let last_modified = restored["lastModifiedDateTime"]
                .as_str()
                .unwrap_or("<absent>")
                .to_string();
            assert!(
                (19..=32).contains(&last_modified.len()) && last_modified.ends_with('Z'),
                "case {case:?} cycle {cycle}: lastModifiedDateTime must be an ISO8601 ...Z string \
                 of 19..32 characters, got {last_modified:?}"
            );
            let archived_at = archived["lastModifiedDateTime"]
                .as_str()
                .unwrap_or("<absent>");
            assert!(
                last_modified.as_str() >= archived_at,
                "case {case:?} cycle {cycle}: the unarchive records when it happened, no earlier \
                 than the archive {archived_at:?}, got {last_modified:?}"
            );

            // Every reader agrees with the record the unarchive answered.
            let after = listed(&mgn, case, &id).await;
            assert_eq!(
                after, restored,
                "case {case:?} cycle {cycle}: ListApplications must report the record \
                 UnarchiveApplication answered ({restored:?}), got {after:?}"
            );
            let archived_ids = ids_archived(&mgn, case, true).await;
            let unarchived_ids = ids_archived(&mgn, case, false).await;
            assert!(
                unarchived_ids.contains(&id),
                "case {case:?} cycle {cycle}: the isArchived=false filter must select {id:?}, got \
                 {unarchived_ids:?}"
            );
            assert!(
                !archived_ids.contains(&id),
                "case {case:?} cycle {cycle}: the isArchived=true filter must not select {id:?}, \
                 got {archived_ids:?}"
            );
        }
    }
}

/// One request that asks an application to change: the operation, the body it is built from
/// (the application's id and a wave's id), and the status the model states for its success.
struct ChangeRow {
    row: &'static str,
    operation: &'static str,
    body: fn(&str, &str) -> Value,
    success_status: u16,
}

/// The requests an ARCHIVED application refuses with the modelled conflict, so a restored one
/// must serve each of them: the members `UpdateApplication` can move, and a wave membership
/// change.
fn change_rows() -> Vec<ChangeRow> {
    vec![
        ChangeRow {
            row: "a rename",
            operation: "UpdateApplication",
            body: |id, _wave| json!({"applicationID": id, "name": format!("{id}-renamed")}),
            success_status: UPDATE_STATUS,
        },
        ChangeRow {
            row: "a new description",
            operation: "UpdateApplication",
            body: |id, _wave| json!({"applicationID": id, "description": "re-opened"}),
            success_status: UPDATE_STATUS,
        },
        ChangeRow {
            row: "joining a wave",
            operation: "AssociateApplications",
            body: |id, wave| json!({"waveID": wave, "applicationIDs": [id]}),
            success_status: ASSOCIATE_STATUS,
        },
    ]
}

/// RULE: a restored application once more accepts every request an archived application
/// refuses — the archived record refuses the change with the modelled conflict, and the same
/// request is served after the unarchive.
#[tokio::test]
async fn a_restored_application_accepts_the_changes_an_archived_one_refuses() {
    let case = "restored application accepts changes";
    let mgn = Mgn::new();
    mgn.initialize().await;

    let wave_id = create_wave(&mgn, case, "cutover-wave").await;

    for ChangeRow {
        row,
        operation,
        body,
        success_status,
    } in change_rows()
    {
        let id = create_application(&mgn, row, &format!("{row} subject")).await;
        archive(&mgn, row, &json!({"applicationID": id})).await;
        let archived_record = listed(&mgn, row, &id).await;

        // While archived: the modelled conflict, and nothing written.
        let request = body(&id, &wave_id);
        let (status, answer) = mgn.call(operation, &request).await;
        assert_eq!(
            (status, error_code(&answer)),
            (CONFLICT_STATUS, CONFLICT),
            "case {row:?}: {operation} on an archived application expected {CONFLICT_STATUS} \
             {CONFLICT}, got {status} with {answer:?}"
        );
        assert_eq!(
            listed(&mgn, row, &id).await,
            archived_record,
            "case {row:?}: a refused request must leave the record exactly as it was"
        );

        // Restored, the very same request is served.
        let (status, restored) = unarchive(&mgn, &json!({"applicationID": id})).await;
        assert_eq!(
            (status, restored["isArchived"].as_bool()),
            (UNARCHIVE_STATUS, Some(false)),
            "case {row:?}: UnarchiveApplication expected {UNARCHIVE_STATUS} and an active record, \
             got {status} with {restored:?}"
        );
        let (status, answer) = mgn.call(operation, &request).await;
        assert_eq!(
            status, success_status,
            "case {row:?}: {operation} on a restored application expected {success_status}, got \
             {status} with {answer:?}"
        );
        // The change reached the store: the record every later reader reports carries it.
        let after = listed(&mgn, row, &id).await;
        if operation == "UpdateApplication" {
            for (member, expected) in [("name", "name"), ("description", "description")] {
                if let Some(asked) = request.get(expected) {
                    assert_eq!(
                        after.get(member),
                        Some(asked),
                        "case {row:?}: the restored application's {member} is what the update \
                         asked for ({asked:?}), got {:?}",
                        after.get(member)
                    );
                }
            }
        } else {
            assert_eq!(
                after["waveID"].as_str(),
                Some(wave_id.as_str()),
                "case {row:?}: the restored application joined {wave_id:?}, got {:?}",
                after["waveID"]
            );
        }
    }
}

/// RULE: unarchiving an application the account holds is served whatever archival status the
/// record already carries — recording the status the record already has changes nothing, so
/// an application that was never archived, and one this operation has just restored, are both
/// answered with their record exactly as it stands.
#[tokio::test]
async fn unarchiving_an_application_that_is_not_archived_changes_nothing() {
    // The rows differ along what the rule generalises over: what the application carries,
    // whether it was ever archived at all, whether the request names the served account, and
    // how many unarchives in a row it takes.
    let rows: Vec<(&str, Value, bool, bool, usize)> = vec![
        (
            "an application that was never archived",
            json!({"name": "billing-app"}),
            false,
            false,
            1,
        ),
        (
            "a tagged application that was never archived, unarchived twice",
            json!({"name": "inventory", "description": "demo", "tags": {"env": "dev"}}),
            false,
            false,
            2,
        ),
        (
            "an application this operation has just restored",
            json!({"name": "cycled-app", "tags": {"tier": "billing"}}),
            true,
            false,
            2,
        ),
        (
            "the repeat names the served account",
            json!({"name": "explicit-account"}),
            true,
            true,
            2,
        ),
    ];

    for (row, request, archived_first, names_the_account, unarchives) in rows {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let id = create_application_from(&mgn, row, &request).await;
        if archived_first {
            archive(&mgn, row, &json!({"applicationID": id})).await;
        }

        let mut first: Option<Value> = None;
        for attempt in 1..=unarchives {
            let mut unarchive_request = json!({"applicationID": id});
            if names_the_account {
                unarchive_request["accountID"] = json!(EMULATOR_ACCOUNT);
            }
            let (status, answer) = unarchive(&mgn, &unarchive_request).await;
            assert_eq!(
                (status, answer["isArchived"].as_bool()),
                (UNARCHIVE_STATUS, Some(false)),
                "case {row:?} unarchive {attempt}: expected {UNARCHIVE_STATUS} and an active \
                 record, got {status} with {answer:?}"
            );
            if let Some(expected) = first.as_ref() {
                assert_eq!(
                    &answer, expected,
                    "case {row:?} unarchive {attempt}: a repeat must answer the record the first \
                     unarchive left ({expected:?}), got {answer:?}"
                );
            } else {
                first = Some(answer);
            }
        }

        let expected = first.unwrap_or_default();
        assert_eq!(
            listed(&mgn, row, &id).await,
            expected,
            "case {row:?}: every later reader reports the record the unarchive answered"
        );
        assert!(
            !stored_is_archived(&mgn, row, EMULATOR_ACCOUNT, &id),
            "case {row:?}: the stored application must stay active"
        );
    }
}

/// RULE: an `applicationID` that names no application of the account is the modelled
/// missing-resource refusal, and the store is left exactly as it was: an id nothing holds and
/// an application another account holds are the same refusal.
#[tokio::test]
async fn an_id_naming_no_application_of_the_account_is_refused() {
    let case = "no application of the account";
    let mgn = Mgn::new();
    mgn.initialize().await;

    // One application restored through the operation under test, so a refused row cannot be
    // read as "the store held nothing at all".
    let restored_id = create_application(&mgn, case, "restored").await;
    archive(&mgn, case, &json!({"applicationID": restored_id})).await;
    let (status, restored) = unarchive(&mgn, &json!({"applicationID": restored_id})).await;
    assert_eq!(
        (status, restored["isArchived"].as_bool()),
        (UNARCHIVE_STATUS, Some(false)),
        "case {case:?}: the first UnarchiveApplication expected {UNARCHIVE_STATUS} and an active \
         record, got {status} with {restored:?}"
    );
    let restored_record = listed(&mgn, case, &restored_id).await;

    // An application that was never archived at all.
    let never_archived_id = create_application(&mgn, case, "never archived").await;
    let never_archived_record = listed(&mgn, case, &never_archived_id).await;

    // An ARCHIVED application of ANOTHER account is not this account's to restore, exactly as
    // an id nothing holds is not. No sequence of calls can put it there, so it is seeded.
    let other_account_application = "app-00000000000000003";
    {
        let store = mgn.store();
        let mut state = store.lock();
        let stored = state.insert_application(Application {
            application_id: other_account_application.to_string(),
            arn: format!(
                "arn:aws:mgn:{REGION}:{OTHER_ACCOUNT}:application/{other_account_application}"
            ),
            name: "another account's application".to_string(),
            // The stored archival status, which `Application::is_archived` reads: the seeded
            // record is one the other account has archived.
            archival_status: Some(true),
            account_id: OTHER_ACCOUNT.to_string(),
            ..Application::default()
        });
        assert!(
            stored,
            "seeding the other account's application must store it"
        );
    }

    let rows: Vec<(&str, &str)> = vec![
        ("an applicationID nothing holds", ABSENT_APPLICATION_ID),
        (
            "an archived application another account holds",
            other_account_application,
        ),
    ];

    for (row, requested) in rows {
        let (status, error_type, answer) = mgn
            .call_reporting_error_type(
                "UnarchiveApplication",
                &json!({"applicationID": requested}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {row:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type.as_deref().map(|value| value
                .rsplit_once('#')
                .map_or(value, |(_namespace, name)| name)
                .to_string()),
            Some(NOT_FOUND.to_string()),
            "case {row:?}: the answer's error type header must name {NOT_FOUND}, got \
             {error_type:?}"
        );
        // The refusal names the kind and the id the request asked for.
        assert_eq!(
            answer["message"].as_str(),
            Some(format!("Application with Id: '{requested}' was not found").as_str()),
            "case {row:?}: the refusal names the kind and the requested id, got {:?}",
            answer["message"]
        );
        assert_eq!(
            (
                answer["resourceId"].as_str(),
                answer["resourceType"].as_str()
            ),
            (Some(requested), Some(APPLICATION_RESOURCE_TYPE)),
            "case {row:?}: the refusal names the requested id and its kind, got {answer:?}"
        );
    }

    // Refused whole: each record is exactly what it was, timestamp included, and the other
    // account's application is still archived.
    assert_eq!(
        listed(&mgn, case, &restored_id).await,
        restored_record,
        "case {case:?}: a refused unarchive must leave the record exactly as it was"
    );
    assert_eq!(
        listed(&mgn, case, &never_archived_id).await,
        never_archived_record,
        "case {case:?}: a refused unarchive must leave a never-archived record exactly as it was"
    );
    assert!(
        stored_is_archived(&mgn, case, OTHER_ACCOUNT, other_account_application),
        "case {case:?}: a refused unarchive must not restore another account's application"
    );
}

/// RULE: the account gate is read ahead of the record — an account this service is not
/// initialized in is told so, whichever `applicationID` the request names, and nothing is
/// restored.
#[tokio::test]
async fn an_uninitialized_account_is_refused_before_the_application_is_read() {
    let case = "account gate";
    let mgn = Mgn::new();
    mgn.initialize().await;
    let id = create_application(&mgn, case, "known").await;
    archive(&mgn, case, &json!({"applicationID": id})).await;

    // An account this emulator does not serve has nothing initialized for it.
    let (status, answer) = unarchive(
        &mgn,
        &json!({"applicationID": id, "accountID": OTHER_ACCOUNT}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answer)),
        (UNINITIALIZED_STATUS, UNINITIALIZED),
        "case {case:?}: an account this emulator does not serve must be refused by the gate, got \
         {status} with {answer:?}"
    );

    // Taking the served account's initialization back out closes the gate for it too, and the
    // gate answers ahead of the id: even a request naming nothing refused for the id.
    mgn.withdraw_initialization();
    for (row, requested) in [
        ("an archived application the account holds", id.as_str()),
        ("an applicationID nothing holds", ABSENT_APPLICATION_ID),
    ] {
        let (status, answer) = unarchive(&mgn, &json!({"applicationID": requested})).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {row:?}: expected {UNINITIALIZED_STATUS} {UNINITIALIZED}, got {status} with \
             {answer:?}"
        );
    }
    assert!(
        stored_is_archived(&mgn, case, EMULATOR_ACCOUNT, &id),
        "case {case:?}: a request the account gate refused must restore nothing"
    );
}
