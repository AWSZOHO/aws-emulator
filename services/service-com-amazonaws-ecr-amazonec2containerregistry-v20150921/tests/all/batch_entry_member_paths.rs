// SPDX-License-Identifier: CC0-1.0

//! WHICH member a refusal names when the offending value sits inside an ENTRY of a batch.
//!
//! A request addresses one image through an image identifier, and where it carries a single
//! one that identifier is spelled THROUGH: a refusal about it names the identifier's own
//! member (`imageTag`), because that is the parameter the API gives the caller. A request
//! that carries a LIST of identifiers has no such parameter — the entry has a POSITION, and
//! the position is the only thing that tells a caller WHICH entry of the batch to fix — so
//! the clause names the path the validating walk descended, indexed step included
//! (`imageIds.1.member.imageTag`), and states the constraint in the walk's own `Member must
//! …` wording rather than in ECR's.
//!
//! The rows span the class rather than the one request that showed it: every operation that
//! batches over identifiers, every position in the batch from the first to the last, and the
//! single-identifier half of the rule beside them.
//!
//! The wire harness is `crate::wire`'s: every case goes through the router, so each row
//! exercises routing, deserialization and the refusal seam — the path a client takes.

use serde_json::{json, Value};

use crate::wire::{call, emulator};

/// The error code ECR states an input it will not accept with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The template every refused parameter of this service is stated in, spelled out here
/// rather than imported so a wrong frame in the implementation fails these tests.
fn clause(parameter: &str, constraint: &str) -> String {
    format!("Invalid parameter at '{parameter}' failed to satisfy constraint: '{constraint}'")
}

/// The published maximum of the TAG an image is addressed by
/// (`smithy_query(query="shape", shape="ImageTag")`: `@length(min: 1, max: 300)`, and no
/// `@pattern`).
const MAX_TAG: usize = 300;

/// A repository name this registry would accept, so the identifier is the only member at
/// fault.
const REPOSITORY: &str = "platform/batched";

/// An identifier addressing an image by a tag of `size` characters.
fn identifier(size: usize) -> Value {
    json!({ "imageTag": "t".repeat(size) })
}

/// The clause an entry at `position` of `imageIds` is refused with: the path the walk
/// descended, and the bound in the walk's own wording.
fn entry_clause(position: usize) -> String {
    clause(
        &format!("imageIds.{position}.member.imageTag"),
        &format!("Member must have length less than or equal to {MAX_TAG}"),
    )
}

/// A batch of `count` identifiers whose entry at `offending` (1-based) carries an over-long
/// tag and whose every other entry is well formed.
fn batch(count: usize, offending: usize) -> Value {
    Value::Array(
        (1..=count)
            .map(|position| {
                if position == offending {
                    identifier(MAX_TAG + 1)
                } else {
                    json!({ "imageTag": format!("release-{position}") })
                }
            })
            .collect(),
    )
}

/// The refusal message for one call, asserted to be this service's client-input refusal.
async fn refusal(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let answer = call(router, operation, request).await;
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER} from {operation}, got {:?}",
        answer.body
    );
    answer.message().to_string()
}

/// A member inside an entry of a batch is named by the path the walk descended to it, with
/// the entry's position in it — on every operation that batches over identifiers.
///
/// The rows differ along what the rule generalises over: which entry of the batch offends
/// (the only one, the first of several, one in the middle, the last), how many entries the
/// batch carries, and which operation carries the list.
#[tokio::test]
async fn a_member_inside_a_batch_entry_is_named_by_its_position() {
    // (case, operation, how many entries, which entry offends)
    let rows: Vec<(&str, &str, usize, usize)> = vec![
        ("the only entry of a delete", "BatchDeleteImage", 1, 1),
        ("the second entry of a delete", "BatchDeleteImage", 3, 2),
        ("the last entry of a delete", "BatchDeleteImage", 3, 3),
        ("the only entry of a read", "BatchGetImage", 1, 1),
        ("the second entry of a read", "BatchGetImage", 2, 2),
        ("the first entry of a listing", "DescribeImages", 4, 1),
        ("the fourth entry of a listing", "DescribeImages", 4, 4),
    ];

    let router = emulator();
    for (case, operation, count, offending) in rows {
        let expected = entry_clause(offending);
        let message = refusal(
            &router,
            case,
            operation,
            &json!({ "repositoryName": REPOSITORY, "imageIds": batch(count, offending) }),
        )
        .await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the indexed clause {expected:?}, got {message:?}"
        );
    }
}

/// The other half of the rule: where the request carries ONE identifier there is no position
/// to name, so the clause names the identifier's own member and states the grammar ECR
/// publishes for the tag — and a tag the request carries as a parameter of its own reads the
/// same way.
///
/// The rows differ along which operation carries the single identifier and whether the tag is
/// a member of that identifier or a top-level parameter.
#[tokio::test]
async fn a_single_identifier_is_still_spelled_through() {
    /// The grammar ECR publishes for the tag class, which carries the bound inline.
    const TAG_EXPRESSION: &str = "^[a-zA-Z0-9-_.]{1,300}$";

    let expected = clause(
        "imageTag",
        &format!("must satisfy regular expression '{TAG_EXPRESSION}'"),
    );

    // (case, operation, request)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the single identifier a replication read takes",
            "DescribeImageReplicationStatus",
            json!({ "repositoryName": REPOSITORY, "imageId": identifier(MAX_TAG + 1) }),
        ),
        (
            "the single identifier a storage-class write takes",
            "UpdateImageStorageClass",
            json!({
                "repositoryName": REPOSITORY,
                "imageId": identifier(MAX_TAG + 1),
                "targetStorageClass": "ARCHIVE",
            }),
        ),
        (
            "the tag a push carries as a parameter of its own",
            "PutImage",
            json!({
                "repositoryName": REPOSITORY,
                "imageManifest": "{}",
                "imageTag": "t".repeat(MAX_TAG + 1),
            }),
        ),
    ];

    let router = emulator();
    for (case, operation, request) in rows {
        let message = refusal(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the identifier's own clause {expected:?}, got {message:?}"
        );
    }
}
