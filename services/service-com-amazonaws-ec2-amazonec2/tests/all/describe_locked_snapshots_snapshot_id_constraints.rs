// SPDX-License-Identifier: CC0-1.0

//! The rule: `DescribeLockedSnapshots` holds every `SnapshotIds` member to the CONSTRAINTS THE
//! SERVICE PUBLISHES FOR THAT MEMBER and refuses a request that fails them in the
//! request-validation layer's own class — HTTP 400 `InvalidRequest` with the constraint WALK,
//! "1 validation error detected: Value '[<the members the request sent>]' at 'snapshotIds'
//! failed to satisfy constraint: Member must satisfy constraint: [Member must have length less
//! than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy
//! regular expression pattern: ^snap-[0-9a-f]+$]" — rather than with the snapshot-id
//! classification an id the account merely does not hold earns.
//!
//! The model declares no `@length` or `@pattern` on `SnapshotIdStringList`'s member
//! (`smithy_query(query="operation",operation="DescribeLockedSnapshots")`), so the member is
//! validated by the SERVICE and the walk is what a client branching on `InvalidRequest` reads.
//! The rows span what the rule generalises over: how the value fails (the wrong prefix, no
//! prefix at all, a non-hexadecimal digit, upper case, the prefix alone, a value one character
//! past the published maximum), where in the list the faulty member sits, and how many members
//! the request sent — plus the values the walk ADMITS, which are left to the lookup behind it:
//! the id forms EC2 issues and the shorter forms the published pattern still allows.
//!
//! Driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries
//! `Action=DescribeLockedSnapshots`, answered with XML.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The code the request-validation layer answers a member that fails its constraints with.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The clauses of the walk, spelled out here rather than imported from the crate under test, so
/// a wrong constant in the implementation cannot make these rows pass.
fn validation_walk(members: &[String]) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at 'snapshotIds' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must have length less than or \
         equal to 64, Member must have length greater than or equal to 1, Member must satisfy \
         regular expression pattern: ^snap-[0-9a-f]+$]",
        members.join(", "),
    )
}

/// One `DescribeLockedSnapshots` call carrying the members of `snapshot_ids`, numbered the way
/// an ec2Query body numbers a list parameter's entries.
async fn describe(router: &MultiServiceRouter, snapshot_ids: &[String]) -> (u16, String) {
    let params: Vec<Param> = snapshot_ids
        .iter()
        .enumerate()
        .map(|(position, value)| param(&format!("SnapshotId.{}", position + 1), value))
        .collect();
    super::ec2_query::call(router, REGION, "DescribeLockedSnapshots", &params).await
}

/// The members of one row, as the request sends them.
fn members(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// THE RULE: a member outside the published constraints is refused `InvalidRequest` with the
/// whole walk, which echoes every member the request sent.
#[tokio::test]
async fn a_snapshot_id_outside_the_published_constraints_is_an_invalid_request() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the members the request sends)
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "a value of no id form at all",
            members(&["not-a-real-snapshot-id"]),
        ),
        ("another resource family's id", members(&["vol-0123456789abcdef0"])),
        ("the prefix with no digits", members(&["snap-"])),
        ("a non-hexadecimal digit", members(&["snap-0123456789abcdefg"])),
        ("an upper-case digit", members(&["snap-0123456789ABCDEF0"])),
        (
            "a member one character past the published maximum",
            vec![format!("snap-{}", "0".repeat(60))],
        ),
        (
            "the faulty member second, behind a well-formed one",
            members(&["snap-0123456789abcdef0", "snap-nope"]),
        ),
        (
            "the faulty member first, ahead of a well-formed one",
            members(&["snap-nope", "snap-0123456789abcdef0"]),
        ),
    ];

    for (case, sent) in rows {
        let (status, body) = describe(&router, &sent).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST}, got {code:?} in {body}"
        );
        let expected = validation_walk(&sent);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// THE OTHER HALF: a member the walk ADMITS is left to the lookup behind it — the account holds
/// no snapshot for any of these, so each is answered about the SNAPSHOT rather than about the
/// request's shape.
#[tokio::test]
async fn a_snapshot_id_the_constraints_admit_is_answered_about_the_snapshot() {
    let (router, _engine) = super::ec2_query::emulator();

    // Both id lengths EC2 issues, and two shorter forms the published pattern still admits —
    // the walk bounds the LENGTH at 64 and the digits at one or more, not at the issued widths.
    for case in [
        "snap-0123456789abcdef0",
        "snap-0a1b2c3d",
        "snap-0",
        "snap-abcdef",
    ] {
        let (status, body) = describe(&router, &members(&[case])).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a snapshot the account does not hold, got \
             {status} with body {body}"
        );
        let code = error_code(&body);
        assert_ne!(
            code, INVALID_REQUEST,
            "case {case:?}: a member the constraints admit must not be refused as an invalid \
             request, got {body}"
        );
        assert!(
            code.starts_with("InvalidSnapshot"),
            "case {case:?}: expected a snapshot-id refusal, got {code:?} in {body}"
        );
    }
}

/// A request naming NO snapshot id at all is served: the walk is about the members a request
/// sends, so a request that sends none has nothing to fail.
#[tokio::test]
async fn a_request_naming_no_snapshot_id_is_served() {
    let (router, _engine) = super::ec2_query::emulator();
    let (status, body) = describe(&router, &[]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 for a request naming no snapshot id, got {status} with body {body}"
    );
    assert!(
        body.contains("snapshotSet"),
        "expected the body list field of the report, got {body}"
    );
}
