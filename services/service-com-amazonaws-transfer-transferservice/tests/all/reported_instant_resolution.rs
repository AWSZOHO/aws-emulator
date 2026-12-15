// SPDX-License-Identifier: CC0-1.0

//! The resolution this service reports a clock-derived instant at.
//!
//! RULE under test: a modelled `timestamp` travels on this service's protocol as an
//! epoch-seconds JSON number that carries at most MILLISECOND resolution, so every
//! instant the service reads off the host clock is recorded at that resolution — by the
//! write that dates the record, once — and no reader projects a finer fraction. An
//! instant a CALLER sends keeps the precision it was sent with: it is the caller's
//! value, not this clock's.
//!
//! The rows span what the rule generalises over: which write dates the record
//! (`ImportHostKey`, the host key `CreateServer` materialises for a server that named
//! none, `CreateUser` carrying a key body, `ImportSshPublicKey`), which resource carries
//! the instant (a server's host key, a user's SSH public key), and which reader projects
//! it (`DescribeHostKey`, `ListHostKeys`, `DescribeUser`). The truncation itself is
//! exercised directly over a table of fractions, from a whole second to one nanosecond
//! under the next millisecond.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_transfer_transferservice::state::reported_instant;

use crate::harness::{generated_host_key, member_of, unix_seconds, Emulator, ROLE, SSH_KEY};

/// How many nanoseconds one millisecond is — the unit a reported instant is a whole
/// number of.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// How far a reported epoch-seconds value may sit from a whole millisecond, in
/// milliseconds.
///
/// A `f64` holds an instant of this era to about a ten-thousandth of a millisecond, so
/// this admits the rounding of the wire's own number while still rejecting every
/// fraction finer than a millisecond (which sits up to half a millisecond off).
const MILLISECOND_TOLERANCE: f64 = 1e-2;

/// How far a reported instant may sit outside the window of the call that produced it,
/// in seconds: generous, because nothing here asserts on how long a call took — only
/// that the stamp is the clock's rather than a constant.
const CLOCK_SLACK_SECONDS: f64 = 300.0;

/// Assert `value` is an epoch-seconds timestamp of at most millisecond resolution.
fn assert_at_most_milliseconds(case: &str, member: &str, value: &Value) -> f64 {
    let seconds = value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to be an epoch-seconds number, got {value}")
    });
    let millis = seconds * 1e3;
    let whole = millis.round();
    assert!(
        (millis - whole).abs() < MILLISECOND_TOLERANCE,
        "case {case:?}: expected {member} at no finer than millisecond resolution, got \
         {seconds} ({millis} ms)"
    );
    seconds
}

/// Assert `seconds` falls inside the window the call that stored it ran in.
fn assert_inside_window(case: &str, member: &str, seconds: f64, before: f64, after: f64) {
    assert!(
        seconds >= before - CLOCK_SLACK_SECONDS && seconds <= after + CLOCK_SLACK_SECONDS,
        "case {case:?}: expected {member} inside the window of the call \
         [{before}, {after}], got {seconds}"
    );
}

// ---------------------------------------------------------------------------
// The truncation itself
// ---------------------------------------------------------------------------

/// RULE: an instant recorded for a reported member is the instant read, with every
/// fraction finer than a millisecond dropped — never rounded up, and never coarsened
/// further.
#[test]
fn an_instant_is_recorded_with_its_sub_millisecond_fraction_dropped() {
    // Rows: a whole second, one nanosecond into it, one nanosecond under the first
    // millisecond, exactly one millisecond, a millisecond and a half, and one
    // nanosecond under the next whole second — the fractions the rule generalises over.
    let rows: [(&str, u32, u32); 6] = [
        ("a whole second", 0, 0),
        ("one nanosecond", 1, 0),
        ("one nanosecond under a millisecond", 999_999, 0),
        ("exactly one millisecond", NANOS_PER_MILLISECOND, 1),
        ("a millisecond and a half", 1_500_000, 1),
        ("one nanosecond under the next second", 999_999_999, 999),
    ];

    for (case, nanos, expected_millis) in rows {
        let at = SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, nanos);
        let recorded = reported_instant(at);
        let since_epoch = recorded
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the Unix epoch");
        assert_eq!(
            since_epoch.subsec_nanos(),
            expected_millis * NANOS_PER_MILLISECOND,
            "case {case:?}: expected {expected_millis} whole milliseconds of fraction, got \
             {} nanoseconds",
            since_epoch.subsec_nanos()
        );
        assert_eq!(
            since_epoch.as_secs(),
            1_700_000_000,
            "case {case:?}: expected the second itself untouched, got {}",
            since_epoch.as_secs()
        );
        assert!(
            recorded <= at,
            "case {case:?}: expected the fraction dropped rather than rounded up, got \
             {recorded:?} from {at:?}"
        );
    }
}

/// RULE: an instant already at the reported resolution is recorded unchanged, so
/// recording one twice is the same as recording it once.
#[test]
fn recording_an_already_reportable_instant_changes_nothing() {
    for millis in [0_u64, 1, 37, 999, 1_000, 86_400_000] {
        let case = format!("an instant {millis} ms after the epoch");
        let at = SystemTime::UNIX_EPOCH + Duration::from_millis(millis);
        assert_eq!(
            reported_instant(at),
            at,
            "case {case:?}: expected a whole-millisecond instant to be recorded as read"
        );
        assert_eq!(
            reported_instant(reported_instant(at)),
            reported_instant(at),
            "case {case:?}: expected recording to be idempotent"
        );
    }
}

// ---------------------------------------------------------------------------
// Every reader of a clock-dated member
// ---------------------------------------------------------------------------

/// RULE: `DateImported` on a host key — whichever write dated it — is reported at no
/// finer than millisecond resolution, by every reader of that record.
#[tokio::test]
async fn every_host_key_reader_reports_date_imported_at_the_reported_resolution() {
    // Rows: the key a create materialises for a server that named none, and a key an
    // import adds to that server; both end up in the one host-key map the two readers
    // project.
    let emulator = Emulator::new();
    let before = unix_seconds(SystemTime::now());
    let server_id = emulator.create_server(json!({})).await;

    let (material, _) = generated_host_key();
    let imported = emulator
        .call(
            "ImportHostKey",
            json!({
                "ServerId": &server_id,
                "HostKeyBody": material,
                "Description": "the key this row imported",
            }),
        )
        .await;
    assert_eq!(
        imported.status, 200,
        "expected ImportHostKey 200, got {} with body {}",
        imported.status, imported.body
    );
    let after = unix_seconds(SystemTime::now());

    let listed = emulator
        .call("ListHostKeys", json!({"ServerId": &server_id}))
        .await;
    assert_eq!(
        listed.status, 200,
        "expected ListHostKeys 200, got {} with body {}",
        listed.status, listed.body
    );
    let keys = member_of(&listed.body, "HostKeys")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        keys.len(),
        2,
        "expected the server's own key and the imported one, got {}",
        listed.body
    );

    for entry in keys {
        let host_key_id = member_of(&entry, "HostKeyId")
            .as_str()
            .unwrap_or_else(|| panic!("expected a HostKeyId, got {entry}"))
            .to_string();
        let case = format!("host key {host_key_id} of {server_id}");

        let listed_member = "$.HostKeys[*].DateImported";
        let listed_stamp = assert_at_most_milliseconds(
            &case,
            listed_member,
            member_of(&entry, "DateImported"),
        );
        assert_inside_window(&case, listed_member, listed_stamp, before, after);

        let described = emulator
            .call(
                "DescribeHostKey",
                json!({"ServerId": &server_id, "HostKeyId": &host_key_id}),
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeHostKey 200, got {} with body {}",
            described.status, described.body
        );
        let record = described.get("HostKey").clone();
        let described_stamp = assert_at_most_milliseconds(
            &case,
            "$.HostKey.DateImported",
            member_of(&record, "DateImported"),
        );
        assert_eq!(
            member_of(&record, "DateImported"),
            member_of(&entry, "DateImported"),
            "case {case:?}: expected both readers to project the one stored instant, got \
             {described_stamp} and {listed_stamp}"
        );
    }
}

/// RULE: `DateImported` on a user's SSH public key follows the same rule, whichever
/// write added the key.
#[tokio::test]
async fn a_users_ssh_public_keys_report_date_imported_at_the_reported_resolution() {
    // A second body, so the create's key and the import's key are two distinct records
    // of the one user. `SshPublicKeyBody`'s modelled pattern admits the Ed25519 form as
    // well as the RSA one [`SSH_KEY`] carries.
    const SECOND_KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAbCdEfGhIjKlMnOpQrStUvWxYz0123456789ab";

    let emulator = Emulator::new();
    let before = unix_seconds(SystemTime::now());
    let server_id = emulator.create_server(json!({})).await;
    let user_name = "keyholder";

    let created = emulator
        .call(
            "CreateUser",
            json!({
                "ServerId": &server_id,
                "UserName": user_name,
                "Role": ROLE,
                "SshPublicKeyBody": SSH_KEY,
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected CreateUser 200, got {} with body {}",
        created.status, created.body
    );

    let imported = emulator
        .call(
            "ImportSshPublicKey",
            json!({
                "ServerId": &server_id,
                "UserName": user_name,
                "SshPublicKeyBody": SECOND_KEY,
            }),
        )
        .await;
    assert_eq!(
        imported.status, 200,
        "expected ImportSshPublicKey 200, got {} with body {}",
        imported.status, imported.body
    );
    let after = unix_seconds(SystemTime::now());

    let described = emulator
        .call(
            "DescribeUser",
            json!({"ServerId": &server_id, "UserName": user_name}),
        )
        .await;
    assert_eq!(
        described.status, 200,
        "expected DescribeUser 200, got {} with body {}",
        described.status, described.body
    );
    let keys = member_of(described.get("User"), "SshPublicKeys")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        keys.len(),
        2,
        "expected the create's key and the import's key, got {}",
        described.body
    );

    for key in keys {
        let key_id = member_of(&key, "SshPublicKeyId")
            .as_str()
            .unwrap_or_else(|| panic!("expected an SshPublicKeyId, got {key}"))
            .to_string();
        let case = format!("ssh public key {key_id} of {user_name}");
        let stamp = assert_at_most_milliseconds(
            &case,
            "$.User.SshPublicKeys[*].DateImported",
            member_of(&key, "DateImported"),
        );
        assert_inside_window(
            &case,
            "$.User.SshPublicKeys[*].DateImported",
            stamp,
            before,
            after,
        );
    }
}
