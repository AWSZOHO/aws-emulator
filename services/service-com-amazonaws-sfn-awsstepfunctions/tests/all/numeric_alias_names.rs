// SPDX-License-Identifier: CC0-1.0

//! A state machine ALIAS name that reads as a NUMBER, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! The rule under test: an alias is addressed by a qualified ARN whose qualifier is either
//! its name or a published VERSION number, so a name that reads as a number is refused with
//! the modelled `InvalidName` — and, because nothing is stored for a refused create, the
//! aliases a later `ListStateMachineAliases` reports are exactly the ones that were created.
//!
//! The rows span the forms a number is written in (a signed whole number, a fraction, an
//! exponent, a leading point) against the names the rule must NOT refuse (a name merely
//! carrying digits, a version-like suffix, letters), including forms no recording of this
//! API reaches.
//!
//! The harness (`Emulator`, `error_code`) is the one `state_machine_lifecycle` builds;
//! `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, error_code, string, Emulator, HELLO_DEFINITION,
};

/// A published version of one state machine, which is what an alias's routing configuration
/// points at — so a refusal of the row's `name` is about the name alone.
async fn published_version(emulator: &Emulator, named: &str) -> String {
    let machine = create_machine(emulator, named, HELLO_DEFINITION).await;
    let published = emulator
        .ok(
            "PublishStateMachineVersion",
            &json!({ "stateMachineArn": machine }),
        )
        .await;
    string(&published, "stateMachineVersionArn")
}

/// Create an alias named `name` on `version` and answer `(status, body)`.
async fn create_alias(emulator: &Emulator, version: &str, name: &str) -> (u16, Value) {
    emulator
        .call(
            "CreateStateMachineAlias",
            &json!({
                "name": name,
                "routingConfiguration": [{ "stateMachineVersionArn": version, "weight": 100 }],
            }),
        )
        .await
}

/// A name that reads as a number is refused with `InvalidName` and the sentence naming it;
/// a name that merely carries digits is created.
#[tokio::test]
async fn a_numeric_alias_name_is_refused_and_a_merely_digited_one_is_not() {
    let emulator = Emulator::new();
    let version = published_version(&emulator, "numeric-alias-names").await;

    // (case, the name, whether the create is refused as numeric)
    let rows: [(&str, &str, bool); 10] = [
        ("a signed whole number", "-1", true),
        ("a fraction", "1.5", true),
        ("an exponent", "1e3", true),
        ("an upper-case exponent", "2E8", true),
        ("a negative exponent", "1e-3", true),
        ("a leading point", ".5", true),
        // Names the rule must not refuse: each carries digits and reads as no number.
        ("a name ending in a version-like suffix", "live-1.0", false),
        ("a name opening on digits", "1prod", false),
        ("a dotted name", "blue.green", false),
        ("a name of letters", "PROD", false),
    ];

    for (case, name, refused) in rows {
        let (status, answer) = create_alias(&emulator, &version, name).await;
        if refused {
            let expected = format!("Failed to create alias because the name {name} is numeric.");
            assert_eq!(
                (
                    status,
                    error_code(&answer).as_str(),
                    answer.get("message").and_then(Value::as_str),
                ),
                (400, "InvalidName", Some(expected.as_str())),
                "case {case:?}: expected 400 InvalidName {expected:?}, got {status} with \
                 {answer:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the alias to be created, got {status} with {answer:?}"
            );
            let arn = string(&answer, "stateMachineAliasArn");
            assert!(
                arn.ends_with(&format!(":{name}")),
                "case {case:?}: expected the alias ARN to end in the name, got {arn:?}"
            );
        }
    }
}

/// A refused create stores nothing, so the listing reports exactly the aliases that were
/// created, in the order they were created in — and a numeric name is readable through none
/// of the alias reads.
#[tokio::test]
async fn a_refused_create_leaves_no_alias_to_list() {
    let emulator = Emulator::new();
    let version = published_version(&emulator, "refused-alias-listing").await;

    // The refused creates first, so a listing that reported them would report them AHEAD of
    // the valid one.
    for numeric in ["-1", "1.5", "1e3"] {
        let (status, answer) = create_alias(&emulator, &version, numeric).await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "InvalidName"),
            "case {numeric:?}: expected the create to be refused, got {status} with {answer:?}"
        );
    }
    let created = create_alias(&emulator, &version, "probe-alias").await;
    assert_eq!(
        created.0, 200,
        "case \"the validly named alias\": expected 200, got {} with {:?}",
        created.0, created.1
    );
    let alias_arn = string(&created.1, "stateMachineAliasArn");

    let machine_arn = alias_arn
        .rsplit_once(':')
        .map(|(machine, _)| machine.to_string())
        .expect("an alias ARN carries its state machine's ARN and the alias name");
    let listed = emulator
        .ok(
            "ListStateMachineAliases",
            &json!({ "stateMachineArn": &machine_arn }),
        )
        .await;
    let aliases: Vec<String> = listed["stateMachineAliases"]
        .as_array()
        .expect("the listing carries the required alias list")
        .iter()
        .map(|entry| string(entry, "stateMachineAliasArn"))
        .collect();
    assert_eq!(
        aliases,
        vec![alias_arn.clone()],
        "case \"the listing after three refused creates\": expected only {alias_arn:?}, got \
         {aliases:?}"
    );

    // And the refused names resolve to nothing through the alias read either.
    for numeric in ["-1", "1.5", "1e3"] {
        let (status, answer) = emulator
            .call(
                "DescribeStateMachineAlias",
                &json!({ "stateMachineAliasArn": format!("{machine_arn}:{numeric}") }),
            )
            .await;
        assert_ne!(
            status, 200,
            "case {numeric:?}: expected the refused name to name no alias, got {status} with \
             {answer:?}"
        );
    }
}
