// SPDX-License-Identifier: CC0-1.0

//! A request value the modelled member it is bound to cannot be READ from, driven over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: reading a request into an operation's input shape and WEIGHING the
//! values it read are two layers, and they refuse a request as two different error classes.
//! A value whose JSON class the modelled type of its member cannot be read from never became
//! a value at all, so it is refused at the DESERIALIZATION layer under the protocol's own
//! `SerializationException`, whose sentence names the CLASS of value sent and the modelled
//! type it could not be read as, carried under the capitalised `Message` member. A value
//! that WAS read and then broke a rule the model declares is the constraint layer's
//! `ValidationException`, under the lowercase `message`.
//!
//! The rows span what the rule generalises over: the class of value sent, the modelled type
//! of the member it is bound to, the DEPTH that member sits at (a member of the request, a
//! member of a structure nested in it, a member of a list's element) and the operation the
//! request is sent to — including members no recording of this API reaches. The sentence
//! states the target with its grammatical article, with the one pair this front end is
//! recorded wording its own way: a QUOTED LITERAL bound to a boolean member.
//!
//! The harness (`Emulator`, `error_code`) is the one `state_machine_lifecycle` builds;
//! `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, error_code, string, Emulator, HELLO_DEFINITION, ROLE_ARN,
};

/// The error code the DESERIALIZATION layer refuses under, without its namespace — what
/// [`error_code`] reads off the body's `__type`.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The member such a refusal carries its sentence under: the capitalised one, unlike the
/// lowercase `message` of this service's modelled errors.
const MESSAGE_MEMBER: &str = "Message";

/// A value the modelled member it is bound to cannot be read from is refused as the
/// protocol's own marshalling failure, whatever depth it sits at.
#[tokio::test]
async fn an_unreadable_value_is_refused_by_the_deserialization_layer() {
    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "unreadable-values", HELLO_DEFINITION).await;

    // (case, the operation, the request body, the sentence the refusal states)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a quoted literal bound to a nested boolean member",
            "UpdateStateMachine",
            json!({ "stateMachineArn": &machine, "tracingConfiguration": { "enabled": "true" } }),
            "STRING_VALUE can not be converted to an Boolean",
        ),
        (
            "a number bound to that same nested boolean member",
            "UpdateStateMachine",
            json!({ "stateMachineArn": &machine, "tracingConfiguration": { "enabled": 1 } }),
            "NUMBER_VALUE can not be converted to a Boolean",
        ),
        (
            "an object bound to that same nested boolean member",
            "UpdateStateMachine",
            json!({ "stateMachineArn": &machine, "tracingConfiguration": { "enabled": {} } }),
            "OBJECT_VALUE can not be converted to a Boolean",
        ),
        (
            "a quoted literal bound to a boolean member of the request",
            "UpdateStateMachine",
            json!({ "stateMachineArn": &machine, "publish": "true" }),
            "STRING_VALUE can not be converted to an Boolean",
        ),
        (
            "a list where a structure is modelled",
            "UpdateStateMachine",
            json!({ "stateMachineArn": &machine, "tracingConfiguration": [true] }),
            "ARRAY_VALUE can not be converted to a Structure",
        ),
        (
            "a number bound to a string member",
            "DescribeStateMachine",
            json!({ "stateMachineArn": 7 }),
            "NUMBER_VALUE can not be converted to a String",
        ),
        (
            "a flag bound to a string member",
            "CreateStateMachine",
            json!({ "name": true, "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
            "BOOLEAN_VALUE can not be converted to a String",
        ),
        (
            "text where a list is modelled",
            "TagResource",
            json!({ "resourceArn": &machine, "tags": "team" }),
            "STRING_VALUE can not be converted to a List",
        ),
        (
            "a number bound to a string member of a list's element",
            "TagResource",
            json!({ "resourceArn": &machine, "tags": [{ "key": 7, "value": "x" }] }),
            "NUMBER_VALUE can not be converted to a String",
        ),
        (
            "a number bound to a string member of another operation",
            "ListExecutions",
            json!({ "stateMachineArn": &machine, "statusFilter": 7 }),
            "NUMBER_VALUE can not be converted to a String",
        ),
    ];

    for (case, operation, body, sentence) in rows {
        let (status, answer) = emulator.call(operation, &body).await;
        assert_eq!(
            (
                status,
                error_code(&answer).as_str(),
                answer.get(MESSAGE_MEMBER).and_then(Value::as_str),
            ),
            (400, SERIALIZATION_EXCEPTION, Some(sentence)),
            "case {case:?}: expected 400 {SERIALIZATION_EXCEPTION} {sentence:?} under \
             {MESSAGE_MEMBER:?}, got {status} with {answer:?}"
        );
    }
}

/// The other layer still answers its own class: a value that WAS read and then broke a rule
/// the model declares is a constraint refusal, and a request whose every value reads is
/// served.
#[tokio::test]
async fn a_value_that_reads_is_left_to_the_layers_behind_it() {
    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "readable-values", HELLO_DEFINITION).await;

    // Read and then refused by a rule the model declares: the constraint layer's class,
    // under the lowercase member.
    let (status, answer) = emulator
        .call(
            "CreateStateMachine",
            &json!({ "name": "", "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answer).as_str()),
        (400, "ValidationException"),
        "case \"a value outside its modelled bound\": expected the constraint layer's class, \
         got {status} with {answer:?}"
    );
    assert!(
        answer.get("message").and_then(Value::as_str).is_some()
            && answer.get(MESSAGE_MEMBER).is_none(),
        "case \"a value outside its modelled bound\": expected the clause under the lowercase \
         member alone, got {answer:?}"
    );

    // Read and served: the same nested member carrying the boolean it is modelled as.
    let updated = emulator
        .ok(
            "UpdateStateMachine",
            &json!({ "stateMachineArn": &machine, "tracingConfiguration": { "enabled": true } }),
        )
        .await;
    assert!(
        updated.get("updateDate").is_some(),
        "case \"a flag bound to the nested boolean member\": expected the update to be served, \
         got {updated:?}"
    );

    // And what it stored is what the read reports back.
    let described = emulator
        .ok(
            "DescribeStateMachine",
            &json!({ "stateMachineArn": &machine }),
        )
        .await;
    assert_eq!(
        described["tracingConfiguration"]["enabled"],
        Value::Bool(true),
        "case \"the tracing configuration read back\": expected the stored flag, got \
         {described:?}"
    );
    assert_eq!(
        string(&described, "stateMachineArn"),
        machine,
        "case \"the state machine read back\": expected {machine:?}, got {described:?}"
    );
}
