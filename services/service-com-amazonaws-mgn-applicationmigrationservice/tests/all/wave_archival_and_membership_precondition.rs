// SPDX-License-Identifier: CC0-1.0

//! The membership precondition `DisassociateApplications` reads, across a wave's ARCHIVAL
//! cycles, end to end over HTTP.
//!
//! THE RULE UNDER TEST: wave membership is a single-valued property of the APPLICATION
//! record, and a wave's archival status is a property of the WAVE record, so archiving and
//! unarchiving a wave neither grants nor withdraws any membership — the precondition
//! `DisassociateApplications` reads is therefore exactly the same after any number of
//! archival cycles as before them. A call naming a (wave, application) pair the wave does
//! not hold is refused whole with the modelled `ConflictException` (HTTP 409, the sentence
//! naming the two ids the request paired and no `errors` entry) and writes nothing, however
//! the pair came to be unassociated and however often the wave was archived and unarchived
//! in between; a call naming a pair the wave DOES hold is served the modelled empty success
//! across the same cycles.
//!
//! The rows differ along what the rule generalises over: HOW the pair came to be
//! unassociated (never associated, associated and then disassociated, placed in another
//! wave), HOW MANY archival cycles the wave went through (none, one, two), HOW MANY
//! applications the one call names (one, two, three) and WHETHER the list repeats an id or
//! mixes a pair the wave holds with one it does not. The recorded sequence — associate,
//! disassociate, archive, unarchive, disassociate again — is ONE row.
//!
//! Membership is read back through this service's own operations (`ListApplications`'
//! `waveID` and the `totalApplications` a wave counts), so what is asserted is the state a
//! later caller sees. Every call goes through the router's `dispatch`, so it exercises the
//! same restJson1 deserialize → handle → serialize path a client drives. The harness
//! (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines and the membership
//! helpers are the ones `wave_application_membership.rs` defines.

use serde_json::json;

use crate::application_lifecycle::{error_code, Mgn};
use crate::wave_application_membership::{
    associate, create_application, create_wave, disassociate, last_modified, total_applications,
    wave_of,
};

/// The status the model states for the archival operations
/// (`smithy_query(query="operation",operation="ArchiveWave")` and `…="UnarchiveWave"`:
/// `http.code` 200).
const ARCHIVAL_STATUS: u16 = 200;

/// The listing status, which every read-back here goes through.
const LIST_STATUS: u16 = 200;

/// The modelled refusal for a request that conflicts with a resource's current state, and
/// its status (`smithy_query(query="operation",operation="DisassociateApplications")`:
/// `ConflictException`, `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// One row: how the applications the call names came to stand where they stand, how many
/// archival cycles the wave went through before the call, and which applications the call
/// names.
struct Case {
    case: &'static str,
    /// How many applications the account holds in this row.
    applications: usize,
    /// The applications that first JOINED the wave and then LEFT it, so the wave once held
    /// them and holds them no longer.
    joined_and_left: &'static [usize],
    /// The applications placed in the OTHER wave, so they belong to a wave — just not this
    /// one.
    in_other_wave: &'static [usize],
    /// The applications that are in the wave when the call is made.
    stays_in_wave: &'static [usize],
    /// How often the wave is archived and unarchived before the call.
    archival_cycles: usize,
    /// The applications the one `DisassociateApplications` call names, in order, repeats
    /// allowed.
    named: &'static [usize],
}

/// The class the rule spans. Each row leaves at least one named application outside the
/// wave, which is what the refusal is about.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "never associated, no archival cycle",
            applications: 1,
            joined_and_left: &[],
            in_other_wave: &[],
            stays_in_wave: &[],
            archival_cycles: 0,
            named: &[0],
        },
        Case {
            case: "associated, disassociated, archived and unarchived",
            applications: 1,
            joined_and_left: &[0],
            in_other_wave: &[],
            stays_in_wave: &[],
            archival_cycles: 1,
            named: &[0],
        },
        Case {
            case: "associated, disassociated, then two archival cycles",
            applications: 1,
            joined_and_left: &[0],
            in_other_wave: &[],
            stays_in_wave: &[],
            archival_cycles: 2,
            named: &[0],
        },
        Case {
            case: "the application belongs to another wave, one archival cycle",
            applications: 1,
            joined_and_left: &[],
            in_other_wave: &[0],
            stays_in_wave: &[],
            archival_cycles: 1,
            named: &[0],
        },
        Case {
            case: "three applications, all of them left the wave",
            applications: 3,
            joined_and_left: &[0, 1, 2],
            in_other_wave: &[],
            stays_in_wave: &[],
            archival_cycles: 1,
            named: &[0, 1, 2],
        },
        Case {
            case: "two named, the first one still in the wave",
            applications: 2,
            joined_and_left: &[],
            in_other_wave: &[],
            stays_in_wave: &[0],
            archival_cycles: 1,
            named: &[0, 1],
        },
        Case {
            case: "two named, the first one in another wave",
            applications: 2,
            joined_and_left: &[1],
            in_other_wave: &[0],
            stays_in_wave: &[],
            archival_cycles: 1,
            named: &[0, 1],
        },
        Case {
            case: "the same unassociated application twice in one list",
            applications: 1,
            joined_and_left: &[0],
            in_other_wave: &[],
            stays_in_wave: &[],
            archival_cycles: 1,
            named: &[0, 0],
        },
    ]
}

/// `ArchiveWave`, asserting the modelled status and that the wave it answers is archived.
async fn archive(mgn: &Mgn, case: &str, wave_id: &str) {
    let (status, answer) = mgn.call("ArchiveWave", &json!({"waveID": wave_id})).await;
    assert_eq!(
        (status, answer["isArchived"].as_bool()),
        (ARCHIVAL_STATUS, Some(true)),
        "case {case:?}: ArchiveWave expected {ARCHIVAL_STATUS} and an archived wave, got \
         {status} with {answer:?}"
    );
}

/// `UnarchiveWave`, asserting the modelled status and that the wave it answers is active
/// again.
async fn unarchive(mgn: &Mgn, case: &str, wave_id: &str) {
    let (status, answer) = mgn.call("UnarchiveWave", &json!({"waveID": wave_id})).await;
    assert_eq!(
        (status, answer["isArchived"].as_bool()),
        (ARCHIVAL_STATUS, Some(false)),
        "case {case:?}: UnarchiveWave expected {ARCHIVAL_STATUS} and an active wave, got \
         {status} with {answer:?}"
    );
}

/// `named` with repeats dropped, keeping the order the request listed them in: the same id
/// twice names ONE application, and the first named application the wave does not hold is
/// the one the refusal is about.
fn distinct(named: &[usize]) -> Vec<usize> {
    let mut seen: Vec<usize> = Vec::with_capacity(named.len());
    for index in named {
        if !seen.contains(index) {
            seen.push(*index);
        }
    }
    seen
}

/// Every application's membership and `lastModifiedDateTime`, as this service's own listing
/// reports them — the state a later caller sees, snapshotted so a refused call can be shown
/// to have written nothing.
async fn membership_snapshot(
    mgn: &Mgn,
    case: &str,
    applications: &[String],
) -> Vec<(Option<String>, String)> {
    let mut snapshot = Vec::with_capacity(applications.len());
    for application_id in applications {
        snapshot.push((
            wave_of(mgn, case, application_id).await,
            last_modified(mgn, case, application_id).await,
        ));
    }
    snapshot
}

/// RULE: a wave's archival status is no part of the membership precondition
/// `DisassociateApplications` reads, so a pair the wave does not hold is refused with the
/// modelled conflict — naming the two ids the request paired — however the pair came to be
/// unassociated and however many archival cycles the wave went through, and the refused call
/// writes nothing.
#[tokio::test]
async fn a_pair_the_wave_does_not_hold_is_refused_across_the_waves_archival_cycles() {
    for row in cases() {
        let Case {
            case,
            applications: application_count,
            joined_and_left,
            in_other_wave,
            stays_in_wave,
            archival_cycles,
            named,
        } = row;
        let mgn = Mgn::new();
        mgn.initialize().await;

        let wave_id = create_wave(&mgn, case, "cutover-wave").await;
        let other_wave_id = create_wave(&mgn, case, "bystander-wave").await;
        let mut applications = Vec::with_capacity(application_count);
        for index in 0..application_count {
            applications.push(create_application(&mgn, case, &format!("payroll-{index}")).await);
        }
        let request_for = |wave: &str, indices: &[usize]| {
            let ids: Vec<&str> = indices
                .iter()
                .map(|index| applications[*index].as_str())
                .collect();
            json!({"waveID": wave, "applicationIDs": ids})
        };

        // The applications that once belonged to the wave and left it again: after this the
        // wave holds nothing, which is the position the recorded sequence archives from.
        for index in joined_and_left {
            let one = [*index];
            associate(&mgn, case, &request_for(&wave_id, &one)).await;
            disassociate(&mgn, case, &request_for(&wave_id, &one)).await;
        }

        // The archival cycles themselves, each a round trip of the wave's own record.
        for cycle in 0..archival_cycles {
            let cycle_case = format!("{case} (archival cycle {cycle})");
            archive(&mgn, &cycle_case, &wave_id).await;
            unarchive(&mgn, &cycle_case, &wave_id).await;
        }

        // What the wave and its bystander hold when the call is made.
        for index in in_other_wave {
            associate(&mgn, case, &request_for(&other_wave_id, &[*index])).await;
        }
        for index in stays_in_wave {
            associate(&mgn, case, &request_for(&wave_id, &[*index])).await;
        }

        let before = membership_snapshot(&mgn, case, &applications).await;
        let counts_before = (
            total_applications(&mgn, case, &wave_id).await,
            total_applications(&mgn, case, &other_wave_id).await,
        );
        assert_eq!(
            counts_before.0,
            stays_in_wave.len() as i64,
            "case {case:?}: the wave must hold exactly the applications the setup left in it, \
             got {}",
            counts_before.0
        );

        // The rule: the refusal is about the FIRST named application, repeats dropped, that
        // the wave does not hold.
        let expected_index = distinct(named)
            .into_iter()
            .find(|index| !stays_in_wave.contains(index))
            .unwrap_or_else(|| panic!("case {case:?}: every row names a pair the wave lacks"));
        let expected_message = format!(
            "Application {} is not associated with wave {wave_id}.",
            applications[expected_index]
        );

        let (status, error_type, refused) = mgn
            .call_reporting_error_type("DisassociateApplications", &request_for(&wave_id, named))
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with {refused:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some(CONFLICT),
            "case {case:?}: the header must name the bare shape {CONFLICT:?}, got {error_type:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            refused["message"]
        );
        assert!(
            refused["errors"].is_null(),
            "case {case:?}: the condition is about the pair, not about one resource, so the \
             refusal carries no errors entry, got {:?}",
            refused["errors"]
        );

        // A refused call writes nothing: neither a membership nor a record's own timestamp.
        let after = membership_snapshot(&mgn, case, &applications).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused disassociation must leave every application exactly as \
             it was, expected {before:?}, got {after:?}"
        );
        let counts_after = (
            total_applications(&mgn, case, &wave_id).await,
            total_applications(&mgn, case, &other_wave_id).await,
        );
        assert_eq!(
            counts_after, counts_before,
            "case {case:?}: a refused disassociation must leave both waves' counts alone, \
             expected {counts_before:?}, got {counts_after:?}"
        );
    }
}

/// RULE, from the other side: an archival cycle withdraws no membership either, so a pair
/// the wave DOES hold is still served the modelled empty success after the wave has been
/// archived and unarchived — and only then is the repeat the conflict.
///
/// The wave is archived while it holds nothing, because a wave that still holds an ACTIVE
/// application cannot be archived at all; the membership is put back afterwards, which is
/// what makes the served call below cross the cycle.
#[tokio::test]
async fn a_pair_the_wave_holds_is_still_served_after_an_archival_cycle() {
    // The rows differ along how many applications the served call names and how many
    // archival cycles the wave went through before it.
    for (case, application_count, archival_cycles) in [
        ("one application, one archival cycle", 1usize, 1usize),
        ("two applications, one archival cycle", 2, 1),
        ("two applications, three archival cycles", 2, 3),
    ] {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let wave_id = create_wave(&mgn, case, "cutover-wave").await;
        let mut applications = Vec::with_capacity(application_count);
        for index in 0..application_count {
            applications.push(create_application(&mgn, case, &format!("billing-{index}")).await);
        }
        for cycle in 0..archival_cycles {
            let cycle_case = format!("{case} (archival cycle {cycle})");
            archive(&mgn, &cycle_case, &wave_id).await;
            unarchive(&mgn, &cycle_case, &wave_id).await;
        }

        let request = json!({"waveID": wave_id, "applicationIDs": applications});
        associate(&mgn, case, &request).await;
        assert_eq!(
            total_applications(&mgn, case, &wave_id).await,
            application_count as i64,
            "case {case:?}: the wave must count the applications the association placed in it"
        );

        disassociate(&mgn, case, &request).await;
        for application_id in &applications {
            assert_eq!(
                wave_of(&mgn, case, application_id).await,
                None,
                "case {case:?}: application {application_id:?} must be in no wave after the \
                 disassociation"
            );
        }
        assert_eq!(
            total_applications(&mgn, case, &wave_id).await,
            0,
            "case {case:?}: the wave holds no application after the disassociation"
        );

        // Only now is there nothing left to clear, which is the conflict.
        let (status, refused) = mgn.call("DisassociateApplications", &request).await;
        assert_eq!(
            (status, error_code(&refused)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: the repeat expected {CONFLICT_STATUS} {CONFLICT}, got {status} with \
             {refused:?}"
        );
        let expected_message = format!(
            "Application {} is not associated with wave {wave_id}.",
            applications[0]
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            refused["message"]
        );

        // The listing a client reads membership from is unchanged by the refusal.
        let (status, listed) = mgn
            .call(
                "ListApplications",
                &json!({"filters": {"waveIDs": [wave_id]}}),
            )
            .await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::len)),
            (LIST_STATUS, Some(0)),
            "case {case:?}: the waveIDs filter must select nothing, got {status} with {listed:?}"
        );
    }
}
