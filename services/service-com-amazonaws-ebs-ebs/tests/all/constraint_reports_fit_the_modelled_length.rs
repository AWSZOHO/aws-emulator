// SPDX-License-Identifier: CC0-1.0

//! The framework's constraint report, raised by an operation for a member it judges itself,
//! fits the `Message` member that carries it.
//!
//! RULE: a refusal whose `Message` quotes a value the request carried is held to the
//! `@length` maximum of the member that carries it — `ValidationException$Message` targets
//! `ErrorMessage`, which the model constrains to `@length` 0..256
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#ErrorMessage")`) — so what ONE
//! clause of a constraint report quotes is held to what that clause's own prose leaves of
//! that maximum, keeping the marker naming how much was sent. The report's prose is the
//! MODEL's (the count, the member path, the requirement sentence), so no request can size
//! the `Message`.
//!
//! Why it matters: the members these operations judge for themselves carry
//! `skip_validation`, so no bound at the request boundary holds their values by the time a
//! clause quotes one, and the framework's own clause quotes up to 256 characters of a
//! rejected value — as much as the whole `Message` member admits — before the report's own
//! prose is counted. A 300-character header would otherwise draw a 400-character `Message`
//! out of one clause alone.
//!
//! Rows differ along what the rule generalises over: which operation raises the report
//! (`GetSnapshotBlock`, `PutSnapshotBlock`, `CompleteSnapshot`), which member the value
//! arrived in (`blockToken`, `checksum`, `checksumAlgorithm`), which modelled constraint it
//! breaks (a `@length` maximum, a `@pattern`), how many constraints one value breaks at once,
//! and how long the value is — inside what the clause leaves, at it, one past it, and far
//! past it.
//!
//! The sentences the SERVICE words for itself are held to the same maximum by the suite that
//! owns them (`crate::refusal_messages_fit_the_modelled_length`); this one owns the reports
//! the framework words.

use crate::declared_block_inputs::assert_validation;
use crate::refusal_messages_fit_the_modelled_length::ERROR_MESSAGE_MAX_LENGTH;
// The clause, the envelope it travels in and the requirement sentences are the ones every
// other suite of this service states: one encoding per test binary, so no two suites can
// disagree about what a report looks like. `clause` is also where the hold is computed
// independently of the service.
use crate::response_bodies_and_refusals::{
    assert_constraint_refusal, clause, constraint_report, enum_requirement,
    max_length_requirement, min_value_requirement, pattern_requirement, CHANGED_BLOCKS_COUNT_MIN,
    CHECKSUM_PATTERN, CONSTRAINT_REFUSAL_REASON, SUPPORTED_ALGORITHM,
};
use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot_with_algorithm, get_block, member, put_block,
    put_block_with_algorithm, router, send, start_snapshot, write_snapshot, Reply, BLOCK_SIZE,
};

/// The modelled `@length` maxima of the shapes the judged members target, each from the
/// shape the member binds: `com.amazonaws.ebs#BlockToken` 0..256,
/// `com.amazonaws.ebs#Checksum` 0..64 and `com.amazonaws.ebs#ChecksumAlgorithm` 0..32
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#BlockToken")` and its siblings).
const BLOCK_TOKEN_MAX_LENGTH: usize = 256;
const CHECKSUM_MAX_LENGTH: usize = 64;
const ALGORITHM_MAX_LENGTH: usize = 32;

/// The expression `GetSnapshotBlock` enforces on a `blockToken`, which is also the one its
/// report states (mirrors `crate::state::BLOCK_TOKEN_PATTERN`).
const BLOCK_TOKEN_PATTERN: &str = "^[A-Za-z0-9+/=_-]+$";

/// A pending snapshot of one GiB, which takes a write and can be completed.
async fn pending_snapshot(router: &smithy_server_runtime::MultiServiceRouter) -> String {
    let started = start_snapshot(router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "the fixture snapshot must start, got {} with body {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    member(&started, "SnapshotId")
}

/// `CompleteSnapshot` with `x-amz-Checksum` set to `checksum_value`, whatever it is: the
/// member this operation judges itself, beside the count it always carries.
async fn complete_with_checksum(
    router: &smithy_server_runtime::MultiServiceRouter,
    snapshot_id: &str,
    changed_blocks_count: i32,
    checksum_value: &str,
) -> Reply {
    send(
        router,
        "POST",
        &format!("/snapshots/completion/{snapshot_id}"),
        &[
            (
                "x-amz-ChangedBlocksCount",
                changed_blocks_count.to_string(),
            ),
            ("x-amz-Checksum", checksum_value.to_string()),
        ],
        Vec::new(),
    )
    .await
}

/// `PutSnapshotBlock` carrying `checksum_value` in `x-amz-Checksum`, with a full block and
/// the supported algorithm, so nothing but that header can be refused.
async fn put_with_checksum(
    router: &smithy_server_runtime::MultiServiceRouter,
    snapshot_id: &str,
    checksum_value: &str,
) -> Reply {
    put_block_with_algorithm(
        router,
        snapshot_id,
        0,
        block_bytes(23),
        BLOCK_SIZE,
        checksum_value,
        SUPPORTED_ALGORITHM,
    )
    .await
}

/// `PutSnapshotBlock` carrying `algorithm`, with a full block and the checksum of the bytes
/// it sends, so nothing but that header can be refused.
async fn put_with_algorithm(
    router: &smithy_server_runtime::MultiServiceRouter,
    snapshot_id: &str,
    algorithm: &str,
) -> Reply {
    let data = block_bytes(23);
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

/// The clauses a reply's `Message` states, in the order it states them: what follows
/// `detected: `, separated by `; ` (no value a row below sends carries that separator).
fn report_clauses(reply: &Reply) -> Vec<String> {
    match member(reply, "Message").split_once("detected: ") {
        Some((_, clauses)) => clauses.split("; ").map(str::to_string).collect(),
        None => Vec::new(),
    }
}

/// Assert every clause of `reply`'s report is held to what it leaves of the maximum: the
/// report stating that clause ALONE fits the member that carries it. The bound is a property
/// of the clause, so it holds whatever else the same request broke.
fn assert_clauses_are_held(case: &str, reply: &Reply) {
    let clauses = report_clauses(reply);
    assert!(
        !clauses.is_empty(),
        "case {case:?}: expected a constraint report, got {:?}",
        member(reply, "Message")
    );
    for stated in &clauses {
        let alone = constraint_report(::std::slice::from_ref(stated));
        assert!(
            alone.chars().count() <= ERROR_MESSAGE_MAX_LENGTH,
            "case {case:?}: a clause must be held to what it leaves of the {ERROR_MESSAGE_MAX_LENGTH} \
             characters the Message member admits, but stating it alone takes {} characters: \
             {alone:?}",
            alone.chars().count()
        );
    }
}

/// Assert the clause at `at` quotes a value held with the marker naming `submitted` bytes,
/// and still states its member path and requirement whole.
fn assert_quotes_the_submitted_size(
    case: &str,
    reply: &Reply,
    at: usize,
    submitted: usize,
    member_path: &str,
    requirement: &str,
) {
    let clauses = report_clauses(reply);
    let stated = clauses.get(at).cloned().unwrap_or_default();
    assert!(
        stated.contains(&format!("... [{submitted} bytes]")),
        "case {case:?}: a held quote must still report how much was sent, got {stated:?}"
    );
    assert!(
        stated.ends_with(&format!("at '{member_path}' failed to satisfy constraint: {requirement}")),
        "case {case:?}: the clause must name its member and requirement whole, got {stated:?}"
    );
}

/// One row of the one-clause table: a request whose only broken constraint is the one named,
/// at a value of the given length.
struct OneClause {
    case: &'static str,
    /// What the request carries in the member the clause is about.
    value: String,
    member_path: &'static str,
    requirement: String,
    /// Whether the value is long enough that the quote has to be held, so the row also
    /// asserts the marker naming the submitted size.
    held: bool,
}

/// RULE: a constraint report stating ONE clause fits the `Message` member that carries it,
/// whatever the request sent — asserted on each operation that raises a report and each
/// member it judges, at values inside what the clause leaves, at it, one past it and far
/// past it.
#[tokio::test]
async fn a_one_clause_constraint_report_fits_the_modelled_message_length() {
    let router = router();
    let pending = pending_snapshot(&router).await;
    let readable = write_snapshot(&router, "a readable snapshot", 1, &[(0, 41)]).await;

    // `blockToken`: a value the expression the service enforces admits, past the member's own
    // modelled maximum, so the length clause is the only one.
    let token_requirement = max_length_requirement(BLOCK_TOKEN_MAX_LENGTH);
    for length in [
        BLOCK_TOKEN_MAX_LENGTH + 1,
        BLOCK_TOKEN_MAX_LENGTH * 2,
        10_000,
    ] {
        let case = format!("GetSnapshotBlock with a blockToken of {length} characters");
        let token = "A".repeat(length);
        let reply = get_block(&router, &readable, 0, &token).await;
        assert_validation(
            &case,
            &reply,
            CONSTRAINT_REFUSAL_REASON,
            &constraint_report(&[clause(&token, "blockToken", &token_requirement)]),
        );
        assert_message_fits(&case, &reply);
        assert_clauses_are_held(&case, &reply);
        assert_quotes_the_submitted_size(
            &case,
            &reply,
            0,
            length,
            "blockToken",
            &token_requirement,
        );
    }

    // A `blockToken` the expression admits no value of, short enough that nothing is held:
    // the other constraint class, and the control that the hold leaves a quote alone when the
    // clause has room for it.
    let malformed = "AB*CD";
    let case = "GetSnapshotBlock with a blockToken outside the enforced expression";
    let reply = get_block(&router, &readable, 0, malformed).await;
    assert_validation(
        case,
        &reply,
        CONSTRAINT_REFUSAL_REASON,
        &constraint_report(&[clause(
            malformed,
            "blockToken",
            &pattern_requirement(BLOCK_TOKEN_PATTERN),
        )]),
    );
    assert_message_fits(case, &reply);
    assert!(
        member(&reply, "Message").contains(&format!("Value '{malformed}'")),
        "case {case:?}: a quote the clause has room for must be stated whole, got {:?}",
        member(&reply, "Message")
    );

    // `checksum` and `checksumAlgorithm`, on each operation that judges them: values the
    // member's `@pattern` admits, past its `@length` maximum, so each report states one
    // clause.
    let rows: Vec<OneClause> = vec![
        OneClause {
            case: "a checksum one character past its modelled maximum",
            value: "A".repeat(CHECKSUM_MAX_LENGTH + 1),
            member_path: "checksum",
            requirement: max_length_requirement(CHECKSUM_MAX_LENGTH),
            held: false,
        },
        OneClause {
            case: "a checksum far past its modelled maximum",
            value: "A".repeat(600),
            member_path: "checksum",
            requirement: max_length_requirement(CHECKSUM_MAX_LENGTH),
            held: true,
        },
        OneClause {
            case: "a checksum of ten thousand characters",
            value: "A".repeat(10_000),
            member_path: "checksum",
            requirement: max_length_requirement(CHECKSUM_MAX_LENGTH),
            held: true,
        },
        OneClause {
            case: "an algorithm one character past its modelled maximum",
            value: "A".repeat(ALGORITHM_MAX_LENGTH + 1),
            member_path: "checksumAlgorithm",
            requirement: max_length_requirement(ALGORITHM_MAX_LENGTH),
            held: false,
        },
        OneClause {
            case: "an algorithm far past its modelled maximum",
            value: "A".repeat(300),
            member_path: "checksumAlgorithm",
            requirement: max_length_requirement(ALGORITHM_MAX_LENGTH),
            held: true,
        },
    ];

    for row in &rows {
        let expected = constraint_report(&[clause(
            &row.value,
            row.member_path,
            &row.requirement,
        )]);
        // Every operation that judges this member, each in the envelope its own refusals
        // travel in: `PutSnapshotBlock` carries the report beside a `Reason`,
        // `CompleteSnapshot` carries the report alone.
        let replies: Vec<(String, Reply)> = match row.member_path {
            "checksum" => vec![
                (
                    format!("PutSnapshotBlock with {}", row.case),
                    put_with_checksum(&router, &pending, &row.value).await,
                ),
                (
                    format!("CompleteSnapshot with {}", row.case),
                    complete_with_checksum(&router, &pending, 0, &row.value).await,
                ),
            ],
            _ => vec![(
                format!("PutSnapshotBlock with {}", row.case),
                put_with_algorithm(&router, &pending, &row.value).await,
            )],
        };
        for (case, reply) in &replies {
            if case.starts_with("CompleteSnapshot") {
                assert_constraint_refusal(case, reply, &expected);
            } else {
                assert_validation(case, reply, CONSTRAINT_REFUSAL_REASON, &expected);
            }
            assert_message_fits(case, reply);
            assert_clauses_are_held(case, reply);
            if row.held {
                assert_quotes_the_submitted_size(
                    case,
                    reply,
                    0,
                    row.value.len(),
                    row.member_path,
                    &row.requirement,
                );
            }
        }
    }
}

/// Assert `reply`'s `Message` fits the maximum the model declares for the member carrying it.
fn assert_message_fits(case: &str, reply: &Reply) {
    let message = member(reply, "Message");
    assert!(
        message.chars().count() <= ERROR_MESSAGE_MAX_LENGTH,
        "case {case:?}: expected a Message of at most {ERROR_MESSAGE_MAX_LENGTH} characters, got \
         {} characters: {message:?}",
        message.chars().count()
    );
}

/// RULE, applied where ONE value breaks several of the constraints the operation judges it
/// against: a clause is stated for each — none is dropped, since a clause the caller has to
/// act on is worse lost than stated — and each is held to what IT leaves of the maximum, so
/// the report is sized by the model's clauses and not by the value. Asserted on
/// `GetSnapshotBlock`'s `blockToken`, whose modelled `@length` maximum is the whole budget
/// the `Message` carrying the report has, at values far past that maximum and outside the
/// expression the operation enforces, so both constraints are broken at once.
///
/// The hold is per clause because nothing else can be: these two clauses' own prose — the
/// count, the member path twice and the two requirement sentences, every one of them the
/// MODEL's — already takes more than the `Message` member admits with the values EMPTY, so
/// the only way to hold the whole report would be to drop a clause. What a request controls
/// is the quoted value, and that is what is held: the rows below send a value a hundred times
/// longer and the report does not grow by it.
#[tokio::test]
async fn a_block_token_breaking_two_constraints_states_a_held_clause_for_each() {
    let router = router();
    let readable = write_snapshot(&router, "a readable snapshot", 1, &[(0, 41)]).await;

    // The order is the walk's: a leaf's `@length` is judged before its `@pattern`
    // (`aws_smithy_schema_server::constraints`, `run_leaf_traits`).
    let length_requirement = max_length_requirement(BLOCK_TOKEN_MAX_LENGTH);
    let expression_requirement = pattern_requirement(BLOCK_TOKEN_PATTERN);
    let mut stated: Vec<(usize, String)> = Vec::new();
    for length in [300_usize, 3_000, 30_000] {
        let case = format!(
            "GetSnapshotBlock with a blockToken of {length} characters outside the enforced \
             expression"
        );
        // Outside the expression whatever its length, and past the modelled maximum: one
        // value, two clauses.
        let token = ".".repeat(length);
        let reply = get_block(&router, &readable, 0, &token).await;
        assert_validation(
            &case,
            &reply,
            CONSTRAINT_REFUSAL_REASON,
            &constraint_report(&[
                clause(&token, "blockToken", &length_requirement),
                clause(&token, "blockToken", &expression_requirement),
            ]),
        );
        assert_clauses_are_held(&case, &reply);
        // The size the request really sent, in each clause that quotes the value.
        for (at, requirement) in [
            (0, length_requirement.clone()),
            (1, expression_requirement.clone()),
        ] {
            assert_quotes_the_submitted_size(&case, &reply, at, length, "blockToken", &requirement);
        }
        stated.push((length, member(&reply, "Message")));
    }

    // The report is the model's clauses, not the request's value: a value a hundred times
    // longer adds only the digits of the size each clause names.
    let (shortest, baseline) = stated.first().cloned().expect("a reported message");
    for (length, message) in &stated {
        let extra_digits = length.to_string().len() - shortest.to_string().len();
        // Both clauses quote the value, so each states that size once.
        let allowance = baseline.chars().count() + 2 * extra_digits;
        assert!(
            message.chars().count() <= allowance,
            "case \"a blockToken of {length} characters\": the report must not be sized by the \
             value, expected at most {allowance} characters, got {}: {message:?}",
            message.chars().count()
        );
    }

    // The control: a token inside the enforced expression and inside the member's own
    // modelled maximum draws no constraint report at all — it reaches token resolution, whose
    // sentence the suite that owns it pins — so each refusal above was about the value the row
    // carried, and the fit takes nothing from a request that breaks no constraint.
    let case = "GetSnapshotBlock with a well-formed token the service never minted";
    let well_formed = "A".repeat(BLOCK_TOKEN_MAX_LENGTH);
    let reply = get_block(&router, &readable, 0, &well_formed).await;
    assert_eq!(
        member(&reply, "Reason"),
        "INVALID_BLOCK_TOKEN",
        "case {case:?}: expected the token-resolution refusal, got {}",
        reply.json()
    );
    assert_message_fits(case, &reply);
}

/// RULE, applied where a request breaks several constraints at once: every clause of the
/// report is held to what IT leaves of the maximum, so the report is sized by the model's own
/// clauses — a value ten times longer lengthens it only by the digits of the sizes it names,
/// and never by the value.
#[tokio::test]
async fn no_request_can_size_a_constraint_report() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    // A `ChecksumAlgorithm` past its `@length` maximum is outside the value set its enum
    // declares as well, so `CompleteSnapshot` states two clauses about one value; sending a
    // count below its `@range` minimum alongside it adds a third about another member.
    let lengths = [300_usize, 3_000, 30_000];
    let mut stated: Vec<(usize, String)> = Vec::new();
    for length in lengths {
        let case = format!("CompleteSnapshot with an algorithm of {length} characters");
        let algorithm = "A".repeat(length);
        let reply =
            complete_snapshot_with_algorithm(&router, &snapshot_id, -1, &algorithm).await;
        assert_constraint_refusal(
            &case,
            &reply,
            &constraint_report(&[
                clause(
                    "-1",
                    "changedBlocksCount",
                    &min_value_requirement(CHANGED_BLOCKS_COUNT_MIN),
                ),
                clause(
                    &algorithm,
                    "checksumAlgorithm",
                    &max_length_requirement(ALGORITHM_MAX_LENGTH),
                ),
                clause(
                    &algorithm,
                    "checksumAlgorithm",
                    &enum_requirement(&[SUPPORTED_ALGORITHM]),
                ),
            ]),
        );
        assert_clauses_are_held(&case, &reply);
        // The size the request really sent, in each of the two clauses that quote the value.
        for (at, requirement) in [
            (1, max_length_requirement(ALGORITHM_MAX_LENGTH)),
            (2, enum_requirement(&[SUPPORTED_ALGORITHM])),
        ] {
            assert_quotes_the_submitted_size(
                &case,
                &reply,
                at,
                length,
                "checksumAlgorithm",
                &requirement,
            );
        }
        stated.push((length, member(&reply, "Message")));
    }

    // The report is the model's clauses, not the request's values: the only thing a longer
    // value adds is the digits of the size each clause names.
    let (shortest, baseline) = stated.first().cloned().expect("a reported message");
    for (length, message) in &stated {
        let extra_digits = length.to_string().len() - shortest.to_string().len();
        // Two of the three clauses quote the value, so each states that size once.
        let allowance = baseline.chars().count() + 2 * extra_digits;
        assert!(
            message.chars().count() <= allowance,
            "case \"an algorithm of {length} characters\": the report must not be sized by the \
             value, expected at most {allowance} characters, got {}: {message:?}",
            message.chars().count()
        );
    }

    // The control: the same request with every judged member inside its form is accepted, so
    // each refusal above was about the values the row carried.
    let data = block_bytes(31);
    let digest = checksum(&data);
    let stored = put_block(&router, &snapshot_id, 0, data, BLOCK_SIZE, &digest).await;
    assert_eq!(
        stored.status, 201,
        "case \"every judged member inside its form\": PutSnapshotBlock must answer 201, got {} \
         with body {}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
    let sealed =
        complete_snapshot_with_algorithm(&router, &snapshot_id, 1, SUPPORTED_ALGORITHM).await;
    assert_eq!(
        sealed.status, 202,
        "case \"every judged member inside its form\": CompleteSnapshot must answer 202, got {} \
         with body {}",
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );
}

/// RULE, the other half: a report whose clause has room for the value quotes it WHOLE, so the
/// hold takes nothing from a refusal that fits — asserted over the lengths that bracket what
/// one clause leaves (inside it, exactly at it, one past it).
#[tokio::test]
async fn a_quote_the_clause_has_room_for_is_stated_whole() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    // What the `checksum` length clause leaves for its value: the report stating that clause
    // with an empty value, subtracted from the maximum the Message member declares.
    let requirement = max_length_requirement(CHECKSUM_MAX_LENGTH);
    let prose = constraint_report(&[clause("", "checksum", &requirement)])
        .chars()
        .count();
    let budget = ERROR_MESSAGE_MAX_LENGTH - prose;

    for length in [
        CHECKSUM_MAX_LENGTH + 1,
        budget - 1,
        budget,
        budget + 1,
        budget * 2,
    ] {
        let case = format!("a checksum of {length} characters");
        // Inside the member's `@pattern`, so its `@length` maximum is the only constraint the
        // value breaks and the report states one clause.
        let value = "A".repeat(length);
        let reply = put_with_checksum(&router, &snapshot_id, &value).await;
        assert_validation(
            &case,
            &reply,
            CONSTRAINT_REFUSAL_REASON,
            &constraint_report(&[clause(&value, "checksum", &requirement)]),
        );
        assert_message_fits(&case, &reply);
        let message = member(&reply, "Message");
        if length <= budget {
            assert!(
                message.contains(&format!("Value '{value}'")),
                "case {case:?}: a value the clause has room for must be quoted whole, got \
                 {message:?}"
            );
        } else {
            assert!(
                message.contains(&format!("... [{length} bytes]")),
                "case {case:?}: a held quote must report how much was sent, got {message:?}"
            );
        }
    }

    // The expression stays the member's own: a value the `@pattern` admits no form of is
    // reported against that expression whatever its length, so the rows above are about the
    // length and not about the alphabet.
    let case = "a checksum outside its modelled pattern";
    let outside = "not*a*checksum";
    let reply = put_with_checksum(&router, &snapshot_id, outside).await;
    assert_validation(
        case,
        &reply,
        CONSTRAINT_REFUSAL_REASON,
        &constraint_report(&[clause(
            outside,
            "checksum",
            &pattern_requirement(CHECKSUM_PATTERN),
        )]),
    );
    assert_message_fits(case, &reply);
}
