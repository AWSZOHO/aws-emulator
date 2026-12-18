// SPDX-License-Identifier: CC0-1.0

//! The shared `ChecksumAlgorithm` header member's modelled FORM is stated by ONE
//! declaration, so both operations that carry the member report the same form clauses for
//! the same header value.
//!
//! RULE: a header member that several operations bind to the SAME target shape is judged
//! against one declaration of that shape's modelled form, so the same header value earns the
//! same form clauses — the same requirements, the same echoed value and the same
//! lower-camelled path — from every operation that binds it, and an operation that opts into
//! a further modelled constraint adds that clause to those and changes none of them.
//! `PutSnapshotBlockRequest$ChecksumAlgorithm` and `CompleteSnapshotRequest$ChecksumAlgorithm`
//! both target `com.amazonaws.ebs#ChecksumAlgorithm`
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#ChecksumAlgorithm")`: `@length`
//! 0..32, `@pattern ^[A-Za-z0-9]+$` and the one enum value [`SUPPORTED_ALGORITHM`]) and both
//! take the member off the request boundary, so both read that form from the one module that
//! declares it; only `CompleteSnapshot` refuses a value outside the enum's set by that
//! modelled constraint, which is the one clause its report may add.
//!
//! Why it matters: a producer computes one `x-amz-Checksum-Algorithm` header and sends it to
//! whichever of the two operations it is writing or sealing with. A value one operation
//! refuses naming a requirement the other never mentions tells that producer its header is
//! malformed only on some calls.
//!
//! This suite asserts the clauses the two operations state AGAINST EACH OTHER rather than
//! against a restatement of the form, which is the rule itself: whatever the one declaration
//! says, both operations say it, so a trait added to the form on only one of the paths that
//! reads it fails here.
//!
//! Rows differ along what the rule generalises over: which modelled constraint the value
//! breaks (the pattern, the length maximum, both at once), which character class puts it
//! outside the pattern, how far past the length maximum it is (one character, far past the
//! ceiling a clause echoes), and — for the in-form rows — where inside the modelled form the
//! value sits (its shortest admitted value, a digit-only value, its maximum length, one
//! differing from the admitted value only in case).

use smithy_server_runtime::MultiServiceRouter;

// The clause, the envelope it travels in, the ceiling on how much of a rejected value it
// echoes and the one value the modelled enum declares are the ones the rest of this service's
// suites already state: one encoding per test binary, so no two suites can disagree about
// what the report looks like.
use crate::response_bodies_and_refusals::{
    clause, echoed, enum_requirement, MAX_ECHOED_VALUE, SUPPORTED_ALGORITHM,
};
use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot_with_algorithm, member, put_block_with_algorithm,
    router, start_snapshot, Reply, BLOCK_SIZE,
};

/// The path a clause states for either operation's `ChecksumAlgorithm` member: its Smithy
/// name, lower-camelled, which is the member NAME and so the same for both input shapes.
const ALGORITHM_PATH: &str = "checksumAlgorithm";

/// The modelled `@length` maximum of `com.amazonaws.ebs#ChecksumAlgorithm`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#ChecksumAlgorithm")` reports
/// `@length` 0..32), which is how far a row must reach to leave the form by its length.
const ALGORITHM_MAX_LENGTH: usize = 32;

/// A pending snapshot of one GiB, which takes a write and can be completed.
async fn pending_snapshot(router: &MultiServiceRouter) -> String {
    let started = start_snapshot(router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "the fixture snapshot must start, got {} with body {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    member(&started, "SnapshotId")
}

/// `PutSnapshotBlock` carrying `algorithm`, with a full block and the checksum of the bytes
/// it sends, so nothing but the algorithm can be refused.
async fn put_with_algorithm(
    router: &MultiServiceRouter,
    snapshot_id: &str,
    algorithm: &str,
) -> Reply {
    let data = block_bytes(29);
    let digest = checksum(&data);
    put_block_with_algorithm(
        router,
        snapshot_id,
        0,
        data,
        BLOCK_SIZE,
        &digest,
        algorithm,
    )
    .await
}

/// The clauses a reply's `Message` states, in the order it states them: a constraint report
/// is the envelope `crate::response_bodies_and_refusals` states, so its clauses are what
/// follows `detected: `, separated by `; `. A `Message` that is not a constraint report —
/// the sentence one operation words for an algorithm it does not support — states none.
fn report_clauses(reply: &Reply) -> Vec<String> {
    match member(reply, "Message").split_once("detected: ") {
        Some((_, clauses)) => clauses.split("; ").map(str::to_string).collect(),
        None => Vec::new(),
    }
}

/// The clauses a reply states about the member's FORM: every clause of its report except the
/// one naming the enum value set, which is the one constraint only one of the two operations
/// opts into.
fn form_clauses(reply: &Reply) -> Vec<String> {
    let value_set = enum_requirement(&[SUPPORTED_ALGORITHM]);
    report_clauses(reply)
        .into_iter()
        .filter(|stated| !stated.ends_with(&value_set))
        .collect()
}

/// The clause a value outside the enum's value set earns, which is the whole of what the
/// operation opting into that constraint may state beyond the form.
fn value_set_clause(algorithm: &str) -> String {
    clause(
        &echoed(algorithm),
        ALGORITHM_PATH,
        &enum_requirement(&[SUPPORTED_ALGORITHM]),
    )
}

#[tokio::test]
async fn the_same_algorithm_outside_the_form_earns_the_same_form_clauses_from_both_operations() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    let one_past = "A".repeat(ALGORITHM_MAX_LENGTH + 1);
    let far_past = "A".repeat(MAX_ECHOED_VALUE + 7);
    let long_and_malformed = format!("{} ", "A".repeat(ALGORITHM_MAX_LENGTH));

    let outside: Vec<(&str, String)> = vec![
        (
            "an empty algorithm, which the modelled pattern admits no value of",
            String::new(),
        ),
        ("an algorithm carrying a space", "SHA 256".to_string()),
        ("an algorithm carrying a hyphen", "SHA-256".to_string()),
        ("an algorithm carrying an underscore", "SHA_256".to_string()),
        ("an algorithm carrying punctuation", "SHA256!".to_string()),
        (
            "an algorithm one character past the modelled maximum length",
            one_past,
        ),
        (
            "an algorithm far past the modelled maximum length, echoed to the ceiling",
            far_past,
        ),
        (
            "an algorithm past the modelled maximum length AND outside the pattern",
            long_and_malformed,
        ),
    ];

    for (case, algorithm) in &outside {
        let put = put_with_algorithm(&router, &snapshot_id, algorithm).await;
        let completed =
            complete_snapshot_with_algorithm(&router, &snapshot_id, 0, algorithm).await;

        for (operation, reply) in [("PutSnapshotBlock", &put), ("CompleteSnapshot", &completed)] {
            assert_eq!(
                reply.status, 400,
                "case {case:?}: {operation} must refuse a value outside the member's modelled \
                 form, got {} with body {}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
        }

        let by_form = form_clauses(&put);
        assert!(
            !by_form.is_empty(),
            "case {case:?}: PutSnapshotBlock must state at least one form clause, got {:?}",
            member(&put, "Message")
        );

        // The rule itself: one declaration of the form, so one set of clauses about it.
        assert_eq!(
            by_form,
            form_clauses(&completed),
            "case {case:?}: both operations read this member's form from one declaration, so \
             they must state the same clauses about it; PutSnapshotBlock stated {:?} and \
             CompleteSnapshot stated {:?}",
            by_form,
            form_clauses(&completed)
        );

        // And the opt-in is only an addition: the operation that judges the enum's value set
        // too states those same clauses and then the one clause that set earns.
        let mut with_value_set = by_form.clone();
        with_value_set.push(value_set_clause(algorithm));
        assert_eq!(
            report_clauses(&completed),
            with_value_set,
            "case {case:?}: CompleteSnapshot must state the form's clauses plus the value-set \
             clause and nothing else, got {:?}",
            member(&completed, "Message")
        );
    }
}

#[tokio::test]
async fn an_algorithm_inside_the_form_earns_no_form_clause_from_either_operation() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    // Inside the modelled form on every axis the shape constrains, and outside the one value
    // its enum admits: what each operation then says about the value is its own business, and
    // all the rule claims is that the one declaration of the FORM admitted it.
    let at_maximum = "A".repeat(ALGORITHM_MAX_LENGTH);
    let inside: Vec<(&str, &str)> = vec![
        ("the shortest value the modelled pattern admits", "0"),
        ("a letters-only algorithm name", "MD5"),
        (
            "a value differing from the admitted one only in case",
            "sha256",
        ),
        ("a value at the modelled maximum length", &at_maximum),
    ];

    for (case, algorithm) in &inside {
        let put = put_with_algorithm(&router, &snapshot_id, algorithm).await;
        let completed =
            complete_snapshot_with_algorithm(&router, &snapshot_id, 0, algorithm).await;

        for (operation, reply) in [("PutSnapshotBlock", &put), ("CompleteSnapshot", &completed)] {
            assert!(
                form_clauses(reply).is_empty(),
                "case {case:?}: {operation} must state no form clause for a value the one \
                 declaration of the form admits, got {:?}",
                member(reply, "Message")
            );
        }

        // The value set is the whole of what the operation opting into it has to say.
        assert_eq!(
            report_clauses(&completed),
            vec![value_set_clause(algorithm)],
            "case {case:?}: CompleteSnapshot must state the value-set clause alone, got {:?}",
            member(&completed, "Message")
        );
    }

    // The control that makes those rows mean something: with the one value the modelled enum
    // declares, the same write is stored and the same completion accepted, so every refusal
    // above was about the value the row carried.
    let written = put_with_algorithm(&router, &snapshot_id, SUPPORTED_ALGORITHM).await;
    assert_eq!(
        written.status, 201,
        "case \"the admitted algorithm\": PutSnapshotBlock must answer 201, got {} with body {}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );
    let sealed =
        complete_snapshot_with_algorithm(&router, &snapshot_id, 1, SUPPORTED_ALGORITHM).await;
    assert_eq!(
        sealed.status, 202,
        "case \"the admitted algorithm\": CompleteSnapshot must answer 202, got {} with body {}",
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );
}
