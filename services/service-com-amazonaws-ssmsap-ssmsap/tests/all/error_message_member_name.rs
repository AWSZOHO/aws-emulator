// SPDX-License-Identifier: CC0-1.0

//! Which member name a refusal of this service states its text under, driven over the wire.
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns, and the storeless one `tests/all/tagging_error_channel.rs` owns for the branch no
//! shared engine can reach), so the restJson1 routing, the handler and the error
//! serialization all run exactly as they do in the emulator binary.
//!
//! The rule under test: every error body this service serializes from an error SHAPE
//! states its text under the member name this service's model declares on each of its
//! error shapes — `Message` — so a client reads one member name whichever refusal of this
//! service it got. The member name is what the wire carries here: restJson1 keys a struct
//! member by the member's own name, and an `@xmlName` redirects the XML protocols alone.
//!
//! The table spans the CHANNELS a refusal arrives on rather than one route: the two
//! synthetic shapes the ARN-addressed tagging routes reach — the not-found class those
//! routes carry, and the cross-service server fault an operation whose model declares no
//! server-fault shape reports an emulator failure with — crossed with all three of those
//! routes, plus the modelled shapes the other operations answer (`ConflictException`,
//! `ValidationException`). The one refusal outside the rule is the framework's
//! pre-dispatch envelope: a request the boundary constraint walk refuses never reaches a
//! handler, and that body is rendered by the vendored runtime rather than from a shape of
//! this crate.

use serde_json::{json, Value};

use crate::application_lifecycle::{dispatch, valid_registration, Emulator, Reply};
use crate::resource_tags::{application_arn, database_arn, register, registration};
use crate::tagging_error_channel::{storeless_router, TAGGING_OPERATIONS};

/// The region every case signs for; it is the region each expected ARN carries.
const REGION: &str = "us-east-1";

/// The member name every error shape this service's model declares states its text under
/// (`smithy_query(query="shape", shape="ValidationException,ConflictException,
/// ResourceNotFoundException,InternalServerException,UnauthorizedException")`: the single
/// member `Message` on every one of them).
const MODELLED_MESSAGE_MEMBER: &str = "Message";

/// The spelling a body of this service must NOT carry: the Rust field's own name, which is
/// what a shape whose member schema was spelled in that casing renders on the JSON wire.
const OTHER_MESSAGE_MEMBER: &str = "message";

/// The status the tagging routes' own not-found class carries, and the status a fault of
/// the emulator itself is reported with.
const NOT_FOUND_STATUS: u16 = 404;
const INTERNAL_FAILURE_STATUS: u16 = 500;

/// The statuses the modelled refusals below carry (`smithy_query(query="shape",
/// shape="ConflictException,ValidationException")`: `@httpError 409` and `@httpError 400`).
const CONFLICT_STATUS: u16 = 409;
const VALIDATION_STATUS: u16 = 400;

/// The calls that resolve an `OperationId` against the operation records of this account
/// and Region, each of which refuses an id naming no record with the modelled
/// `ValidationException` (`smithy_query(query="digest")`: `GetOperation` and
/// `ListOperationEvents` are the two).
const OPERATION_RECORD_CALLS: &[&str] = &["/get-operation", "/list-operation-events"];

/// An `OperationId` that satisfies the modelled pattern and names no record any case here
/// filed.
const UNFILED_OPERATION_ID: &str = "ef3dabaa-b0d6-445e-ae78-e9a29f8d81f4";

/// Assert the refusal states its text under the one member name, and under no other.
fn assert_message_member(case: &str, reply: &Reply) {
    let stated = reply
        .body
        .get(MODELLED_MESSAGE_MEMBER)
        .and_then(Value::as_str);
    assert!(
        stated.is_some_and(|text| !text.is_empty()),
        "case {case:?}: expected the refusal's text under {MODELLED_MESSAGE_MEMBER:?}, got \
         {reply:?}"
    );
    assert!(
        reply.body.get(OTHER_MESSAGE_MEMBER).is_none(),
        "case {case:?}: expected no {OTHER_MESSAGE_MEMBER:?} member beside \
         {MODELLED_MESSAGE_MEMBER:?}, got {reply:?}"
    );
}

/// RULE: the synthetic shapes the tagging routes answer with state their text under the
/// same member name the model declares on its own error shapes — the server fault reported
/// when this service's store is out of reach, and the not-found class those routes carry
/// for an ARN that names no resource here.
#[tokio::test]
async fn the_tagging_routes_state_every_refusal_under_the_modelled_member_name() {
    // The emulator's own fault: a service mounted on an engine holding no store for it,
    // which is the only way that branch is reachable.
    let storeless = storeless_router();

    // Rows: the forms a `resourceArn` the modelled `@pattern` admits can take — this
    // service's own application and database ARNs, and another service's resource.
    let arns: Vec<(&str, String)> = vec![
        (
            "an application ARN",
            application_arn(REGION, "member-name-no-store"),
        ),
        (
            "a database ARN",
            database_arn(REGION, "member-name-no-store", "HDB"),
        ),
        (
            "another service's resource",
            "arn:aws:s3:::a-bucket/an-object".to_string(),
        ),
    ];

    for op in TAGGING_OPERATIONS {
        for (label, arn) in &arns {
            let case = format!("{}/a store out of reach/{label}", op.operation);
            let (path, body) = (op.request)(arn);
            let reply = dispatch(&storeless, op.method, REGION, &path, body).await;

            assert_eq!(
                reply.status, INTERNAL_FAILURE_STATUS,
                "case {case:?}: expected HTTP {INTERNAL_FAILURE_STATUS}, got {reply:?}"
            );
            assert_message_member(&case, &reply);
        }
    }

    // The same three routes with their store in reach, naming resources that are not here.
    let emulator = Emulator::new();
    register(
        &emulator,
        "a registered application",
        registration("member-name", &[], Some(&["HDB"])),
    )
    .await;

    let absent: Vec<(&str, String)> = vec![
        (
            "an application never registered",
            application_arn(REGION, "member-name-absent"),
        ),
        (
            "a database the registration never named",
            database_arn(REGION, "member-name", "NOPE"),
        ),
        (
            "another service's resource",
            "arn:aws:s3:::a-bucket/an-object".to_string(),
        ),
    ];

    for op in TAGGING_OPERATIONS {
        for (label, arn) in &absent {
            let case = format!("{}/an ARN naming nothing here/{label}", op.operation);
            let (path, body) = (op.request)(arn);
            let reply = emulator.send_request(op.method, REGION, &path, body).await;

            assert_eq!(
                reply.status, NOT_FOUND_STATUS,
                "case {case:?}: expected HTTP {NOT_FOUND_STATUS}, got {reply:?}"
            );
            assert_message_member(&case, &reply);
        }
    }
}

/// RULE: the same member name carries a modelled refusal's text, so the synthetic channels
/// above and the shapes the model declares read alike — a duplicate registration's
/// `ConflictException` and the `ValidationException` an unresolvable operation reference is
/// refused with.
#[tokio::test]
async fn a_modelled_refusal_states_its_text_under_the_same_member_name() {
    let emulator = Emulator::new();
    register(
        &emulator,
        "a registered application",
        registration("member-name-dup", &[], None),
    )
    .await;

    let duplicate = emulator
        .send(
            "/register-application",
            valid_registration("member-name-dup", "HANA"),
        )
        .await;
    assert_eq!(
        duplicate.status, CONFLICT_STATUS,
        "case \"RegisterApplication/an application id already registered\": expected HTTP \
         {CONFLICT_STATUS}, got {duplicate:?}"
    );
    assert_message_member(
        "RegisterApplication/an application id already registered",
        &duplicate,
    );

    for path in OPERATION_RECORD_CALLS {
        let case = format!("{path}/an operation id naming no record");
        let reply = emulator
            .send(path, json!({ "OperationId": UNFILED_OPERATION_ID }))
            .await;

        assert_eq!(
            reply.status, VALIDATION_STATUS,
            "case {case:?}: expected HTTP {VALIDATION_STATUS}, got {reply:?}"
        );
        assert_message_member(&case, &reply);
    }
}
