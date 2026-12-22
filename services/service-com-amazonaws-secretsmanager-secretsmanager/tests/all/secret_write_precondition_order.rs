// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the order a write to a secret decides its preconditions in,
//! driven over the wire through the multi-service router.
//!
//! Two rules, each asserted over a TABLE spanning the class it generalises:
//!
//! * every operation whose input models the `ClientRequestToken` idempotency token
//!   requires it — "If you generate a raw HTTP request to the Secrets Manager
//!   service endpoint, then you must generate a ClientRequestToken and include it in
//!   the request." (`CreateSecretRequest$ClientRequestToken`, and the same sentence
//!   on `PutSecretValueRequest`, `UpdateSecretRequest` and `RotateSecretRequest`,
//!   this service's Smithy model) — so a request that omits it is refused for that
//!   member before any precondition on the secret's state or on the request's other
//!   members, and changes nothing. The rows run over the four operations, over
//!   whether a value member came with the call and which one, and over whether the
//!   secret already has the rotation configuration the operation would otherwise be
//!   refused for.
//! * a write addressed to a secret is refused for the SECRET's own state before any
//!   check on which value members the request carries: a secret marked for deletion
//!   accepts no write, so no correction to those members would serve the call. The
//!   rows run over the writing operation and over the value members the request
//!   carries — neither, both, and each one on its own.
//!
//! A third table pins the span both ways of naming one rotation interval accept:
//! a `rate()` in days reaches the same ceiling `AutomaticallyAfterDays` does
//! (`AutomaticallyRotateAfterDaysType`, `@range` 1..1000, this service's Smithy
//! model), since the two members state ONE interval.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::secret_client_request_token::{
    call, emulator, fresh_token, ok, refusal, staging_map, value_member, MISSING_TOKEN_MESSAGE,
};
use crate::secret_rotation::{stored_rules, LAMBDA_ARN};

/// The sentence a write to a secret inside its recovery window is refused with
/// ("The secret is scheduled for deletion.", `InvalidRequestException`, this
/// service's Smithy model).
const MARKED_FOR_DELETION_MESSAGE: &str =
    "You can't perform this operation on the secret because it was marked for deletion.";

/// The published bounds of the recovery window, as `DeleteSecret` states them.
const RECOVERY_WINDOW_DAYS: i64 = 7;

/// Create a secret holding one value under a version its caller names, and answer
/// that version's id.
async fn create(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let token = fresh_token();
    ok(
        router,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": "the-created-value",
            "ClientRequestToken": token.clone(),
        }),
        case,
    )
    .await;
    token
}

#[tokio::test]
async fn every_write_modelling_a_client_request_token_requires_it() {
    // (case, operation, the members the request carries beside its identifier, the
    // error class AWS answers that operation's missing token with)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a create carrying a string value",
            "CreateSecret",
            json!({"SecretString": "a-value"}),
            "InvalidRequestException",
        ),
        (
            "a create carrying no value at all",
            "CreateSecret",
            json!({"Description": "metadata only"}),
            "InvalidRequestException",
        ),
        (
            "a put carrying a binary value",
            "PutSecretValue",
            json!({"SecretBinary": value_member("SecretBinary", "a-value")}),
            "InvalidRequestException",
        ),
        (
            "an update carrying a string value",
            "UpdateSecret",
            json!({"SecretString": "a-value"}),
            "InvalidRequestException",
        ),
        (
            // The update that mints no version: it creates nothing to name and is
            // refused for the member all the same.
            "an update carrying only metadata",
            "UpdateSecret",
            json!({"Description": "post-mortem"}),
            "InvalidRequestException",
        ),
        (
            "an update carrying only another KMS key",
            "UpdateSecret",
            json!({"KmsKeyId": ""}),
            "InvalidRequestException",
        ),
        (
            // The secret has no rotation function, which is what such a rotation
            // would otherwise be refused for: the absent token is answered first.
            "a rotation of a secret with no rotation function",
            "RotateSecret",
            json!({}),
            "InvalidParameterException",
        ),
        (
            "a rotation naming the function it would be driven through",
            "RotateSecret",
            json!({"RotationLambdaARN": LAMBDA_ARN, "RotateImmediately": false}),
            "InvalidParameterException",
        ),
        (
            "a rotation naming a schedule as well",
            "RotateSecret",
            json!({
                "RotationLambdaARN": LAMBDA_ARN,
                "RotationRules": {"ScheduleExpression": "rate(12 hours)"},
                "RotateImmediately": false,
            }),
            "InvalidParameterException",
        ),
    ];

    for (index, (case, operation, members, expected_code)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("token-less-{index}");
        let mut body = members
            .as_object()
            .expect("the members are a JSON object")
            .clone();
        let staked = if operation == "CreateSecret" {
            body.insert("Name".to_string(), json!(name.clone()));
            None
        } else {
            body.insert("SecretId".to_string(), json!(name.clone()));
            Some(create(&router, &name, case).await)
        };

        let (status, parsed) = call(&router, operation, &Value::Object(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from a token-less {operation}, got {status} with body \
             {parsed}"
        );
        let (code, message) = refusal(&parsed);
        assert_eq!(
            code, expected_code,
            "case {case:?}: expected {expected_code} from {operation}, got {parsed}"
        );
        assert_eq!(
            message, MISSING_TOKEN_MESSAGE,
            "case {case:?}: expected the missing-token sentence, got {message:?}"
        );

        match staked {
            // The refused write changed nothing: the secret still holds only the
            // version its create named, and the rotation the call would have
            // configured was not configured.
            Some(staked) => {
                let described = ok(
                    &router,
                    "DescribeSecret",
                    &json!({"SecretId": name.clone()}),
                    case,
                )
                .await;
                assert_eq!(
                    described.get("VersionIdsToStages").and_then(Value::as_object),
                    Some(&Map::from_iter([(staked.clone(), json!(["AWSCURRENT"]))])),
                    "case {case:?}: expected only the created version, still current, got \
                     {described}"
                );
                assert!(
                    described.get("RotationLambdaARN").is_none(),
                    "case {case:?}: expected the refused call to configure no rotation, got \
                     {described}"
                );
                assert_ne!(
                    described.get("RotationEnabled"),
                    Some(&json!(true)),
                    "case {case:?}: expected the refused call to enable no rotation, got \
                     {described}"
                );
            }
            // The refused create stored no secret at all.
            None => {
                let (status, parsed) =
                    call(&router, "DescribeSecret", &json!({"SecretId": name.clone()})).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the refused create to store nothing, got {status} \
                     with body {parsed}"
                );
                let (code, _) = refusal(&parsed);
                assert_eq!(
                    code, "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {parsed}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_secret_marked_for_deletion_is_refused_for_its_state_before_its_value_members() {
    // (case, operation, the value members the request carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        ("a put carrying neither value member", "PutSecretValue", json!({})),
        (
            "a put carrying both value members",
            "PutSecretValue",
            json!({
                "SecretString": "a-value",
                "SecretBinary": value_member("SecretBinary", "a-value"),
            }),
        ),
        (
            "a put carrying a string value",
            "PutSecretValue",
            json!({"SecretString": "a-value"}),
        ),
        (
            "a put carrying a binary value",
            "PutSecretValue",
            json!({"SecretBinary": value_member("SecretBinary", "a-value")}),
        ),
        (
            "an update carrying both value members",
            "UpdateSecret",
            json!({
                "SecretString": "a-value",
                "SecretBinary": value_member("SecretBinary", "a-value"),
            }),
        ),
        (
            "an update carrying a string value",
            "UpdateSecret",
            json!({"SecretString": "a-value"}),
        ),
        (
            "an update carrying only metadata",
            "UpdateSecret",
            json!({"Description": "post-mortem"}),
        ),
        (
            // A `Type` that names no partner is a parameter fault of its own; the
            // secret's state is answered ahead of it all the same.
            "an update carrying a type that names no partner",
            "UpdateSecret",
            json!({"Type": "not a partner"}),
        ),
    ];

    for (index, (case, operation, members)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("pending-deletion-{index}");
        let staked = create(&router, &name, case).await;

        // The secret is marked for deletion with a window inside the documented
        // range, which schedules the deletion and reports it.
        let scheduled = ok(
            &router,
            "DeleteSecret",
            &json!({
                "SecretId": name.clone(),
                "RecoveryWindowInDays": RECOVERY_WINDOW_DAYS,
            }),
            case,
        )
        .await;
        assert!(
            scheduled.get("DeletionDate").is_some()
                && scheduled.get("ARN").is_some()
                && scheduled.get("Name").is_some(),
            "case {case:?}: expected the scheduled deletion to report ARN, Name and \
             DeletionDate, got {scheduled}"
        );

        let mut body = members
            .as_object()
            .expect("the members are a JSON object")
            .clone();
        body.insert("SecretId".to_string(), json!(name.clone()));
        body.insert("ClientRequestToken".to_string(), json!(fresh_token()));
        let (status, parsed) = call(&router, operation, &Value::Object(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from {operation}, got {status} with body {parsed}"
        );
        let (code, message) = refusal(&parsed);
        assert_eq!(
            code, "InvalidRequestException",
            "case {case:?}: expected InvalidRequestException, got {parsed}"
        );
        assert_eq!(
            message, MARKED_FOR_DELETION_MESSAGE,
            "case {case:?}: expected the marked-for-deletion sentence, got {message:?}"
        );

        // The refused write stored nothing: the restored secret still holds only
        // the version its create named.
        ok(
            &router,
            "RestoreSecret",
            &json!({"SecretId": name.clone()}),
            case,
        )
        .await;
        let staged = staging_map(&router, &name, case).await;
        assert_eq!(
            staged,
            Map::from_iter([(staked.clone(), json!(["AWSCURRENT"]))]),
            "case {case:?}: expected only the created version, still current, got {staged:?}"
        );
    }
}

#[tokio::test]
async fn both_ways_of_naming_one_rotation_interval_accept_the_same_span() {
    // The two members state ONE interval, so they accept the same span: up to and
    // including the thousand days `AutomaticallyRotateAfterDaysType` admits
    // (`@range` 1..1000, this service's Smithy model), and nothing past it.
    //
    // (case, the rules the rotation carries, whether the service schedules them)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("one day as a frequency", json!({"AutomaticallyAfterDays": 1}), true),
        ("one day as a rate", json!({"ScheduleExpression": "rate(1 day)"}), true),
        (
            "the thousand-day ceiling as a frequency",
            json!({"AutomaticallyAfterDays": 1000}),
            true,
        ),
        (
            "the thousand-day ceiling as a rate",
            json!({"ScheduleExpression": "rate(1000 days)"}),
            true,
        ),
        (
            "one day past the ceiling as a rate",
            json!({"ScheduleExpression": "rate(1001 days)"}),
            false,
        ),
        (
            "no days at all as a rate",
            json!({"ScheduleExpression": "rate(0 days)"}),
            false,
        ),
    ];

    for (index, (case, rules, scheduled)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("interval-{index}");
        create(&router, &name, case).await;
        let body = json!({
            "SecretId": name.clone(),
            "RotationLambdaARN": LAMBDA_ARN,
            "RotationRules": rules,
            "ClientRequestToken": fresh_token(),
            // Nothing is staged, so the row is about the interval alone.
            "RotateImmediately": false,
        });
        let (status, parsed) = call(&router, "RotateSecret", &body).await;
        if *scheduled {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the interval to be scheduled, got {status} with body \
                 {parsed}"
            );
            let described = ok(
                &router,
                "DescribeSecret",
                &json!({"SecretId": name.clone()}),
                case,
            )
            .await;
            assert_eq!(
                stored_rules(&described).as_ref(),
                Some(rules),
                "case {case:?}: expected the stored rules to be the ones the call named, got \
                 {described}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the interval to be refused, got {status} with body \
                 {parsed}"
            );
            let (code, _) = refusal(&parsed);
            assert_eq!(
                code, "InvalidParameterException",
                "case {case:?}: expected InvalidParameterException, got {parsed}"
            );
        }
    }
}
