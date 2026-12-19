// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the bound a LOG GROUP IDENTIFIER's name is held to, whichever form the
//! identifier is written in.
//!
//! The rule under test: an operation that addresses a log group by "the name or ARN of the log
//! group" reads the value as whichever of the two it is BEFORE it looks anything up, and a name
//! past the 512 characters a log group name may have (`LogGroupName`, `@length(1, 512)`) names
//! no log group — whether the caller wrote that name on its own or inside the ARN of a log
//! group. Such a request is refused with the sentence the service states for that bound, not
//! resolved and reported as a resource that is missing: a client told the resource is not there
//! retries or re-creates it, where a client told the parameter is wrong fixes its request. The
//! identifier members are bounded wider than a name (`LogGroupIdentifier` and
//! `ResourceIdentifier` are `@length(1, 2048)`, which an ARN needs), so the modelled walk reports
//! only a value past THAT bound and this reading is what sees the name inside one.
//!
//! The table spans what the rule generalises over rather than one request: the identifier's form
//! (a bare name, a log group's ARN, that same ARN with the `:*` suffix `LogGroup$arn` carries),
//! the name's length at and past the bound, and the boundary in both directions — a name AT the
//! bound naming a group the account does not hold is still a missing resource, and one naming a
//! group it does hold is still served. Every row is driven through each operation of the surface
//! that addresses a group by an identifier.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::log_group_arn;

use crate::harness::{error_code, Logs, REGION};

/// The code every operation that addresses a group by "the name or ARN of the log group"
/// answers a parameter it will not take with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The code the KMS-key surface answers a `resourceIdentifier` it cannot read as the ARN of a
/// target with, which is that surface's own class (recorded behaviour, pinned by
/// `crate::preflight_refusals`).
const VALIDATION: &str = "ValidationException";

/// The whole message the service refuses a log group name past the bound with: it states the
/// PAIR of names it holds to that one bound and interpolates nothing of the request. Written out
/// here rather than read from the crate, so a service that words it differently fails.
const TOO_LONG: &str =
    "Invalid LogGroup or LogStream, both must have length less than or equal to 512.";

/// The longest log group name CloudWatch Logs holds (`LogGroupName`, `@length(1, 512)`).
const MAX_NAME_CHARS: usize = 512;

/// The longest value an identifier member takes: `LogGroupIdentifier` and `ResourceIdentifier`
/// are each `@length(1, 2048)`, which an ARN needs.
const MAX_IDENTIFIER_CHARS: usize = 2048;

/// A KMS key ARN, the form `kmsKeyId` documents ("The Amazon Resource Name (ARN) of the KMS key
/// to use when encrypting log data"), for the two operations that carry one.
fn kms_key() -> String {
    engine::emulator_arn(
        "kms",
        REGION,
        "key/1234abcd-12ab-34cd-56ef-1234567890ab",
    )
}

/// What a row expects of every operation it is driven through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// Refused for the NAME's length, with [`TOO_LONG`].
    TooLong,
    /// Not refused for the length: the identifier names a log group, which the operation then
    /// resolves — reporting it as missing, or serving the request.
    Resolved,
}

/// Each request one operation of this surface makes with `identifier`.
///
/// The two KMS-key operations read `resourceIdentifier` AS AN ARN before any target is resolved
/// — a value that is no ARN is refused as the one the surface could not parse, which is that
/// surface's own rule and is pinned by `crate::preflight_refusals` — so a BARE NAME is driven
/// only through the operations that take "the name or ARN of the log group".
fn requests(identifier: &str, key: &str, is_arn: bool) -> Vec<(&'static str, Value)> {
    // `logGroupIdentifier` admits no `*` (`@pattern ^[\w#+=/:,.@-]*$`), while
    // `resourceIdentifier` does, so the ARN form that names the group WITH everything under it
    // is a legal identifier only on the KMS-key surface.
    let everything_under_the_group = identifier.contains('*');
    let mut requests = Vec::new();
    if !everything_under_the_group {
        requests.push((
            "DescribeFieldIndexes",
            json!({"logGroupIdentifiers": [identifier]}),
        ));
        requests.push((
            "DescribeIndexPolicies",
            json!({"logGroupIdentifiers": [identifier]}),
        ));
        requests.push((
            "GetTransformer",
            json!({"logGroupIdentifier": identifier}),
        ));
    }
    if is_arn {
        requests.push((
            "AssociateKmsKey",
            json!({"resourceIdentifier": identifier, "kmsKeyId": key}),
        ));
        requests.push((
            "DisassociateKmsKey",
            json!({"resourceIdentifier": identifier}),
        ));
    }
    requests
}

/// An identifier LONGER than the member admits (`LogGroupIdentifier` and `ResourceIdentifier`
/// are `@length(1, 2048)`) is no ARN of any resource and no log group name either, so each
/// surface that READS it answers it as the identifier it could not read rather than with the
/// member's own bound: the ARN sentence this service's request validation states for an
/// identifier it could not parse as one — the KMS-key surface quoting the identifier it was
/// handed, whatever its length — or, where the value was read as a NAME, the bound the two log
/// names share.
#[tokio::test]
async fn an_identifier_past_the_members_bound_is_answered_as_an_unreadable_one() {
    let logs = Logs::new();
    let key = kms_key();

    // The whole message the request validation states for an identifier it read as an ARN and
    // could not parse. Written out here rather than read from the crate.
    const UNPARSABLE: &str = "Could not parse value as a valid ARN.";

    let past_identifier_bound = log_group_arn(REGION, &"d".repeat(MAX_IDENTIFIER_CHARS), false);
    let bare_name = "e".repeat(MAX_IDENTIFIER_CHARS + 1);

    // (case, the identifier, whether it is an ARN, the message each surface states)
    let rows: Vec<(&str, String, bool, &str, String)> = vec![
        (
            "an ARN past the identifier's own length bound",
            past_identifier_bound.clone(),
            true,
            UNPARSABLE,
            format!("Failed to parse {past_identifier_bound} to ARN"),
        ),
        (
            "a bare name past the identifier's own length bound",
            bare_name.clone(),
            false,
            TOO_LONG,
            format!("Failed to parse {bare_name} to ARN"),
        ),
    ];

    for (case, identifier, is_arn, identifier_surface, kms_surface) in rows {
        assert!(
            identifier.chars().count() > MAX_IDENTIFIER_CHARS,
            "case {case:?}: the row's identifier is past the member's bound"
        );
        for (operation, body) in requests(&identifier, &key, is_arn) {
            let (status, answer) = logs.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} {answer}"
            );
            // `GetTransformer` does not pre-flight its identifier: its recorded refusal of an
            // over-long one states the modelled clause, so it is not part of this rule.
            if operation == "GetTransformer" {
                continue;
            }
            let on_the_kms_surface =
                operation == "AssociateKmsKey" || operation == "DisassociateKmsKey";
            let expected = if on_the_kms_surface {
                kms_surface.clone()
            } else {
                identifier_surface.to_string()
            };
            assert_eq!(
                answer["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?} on {operation}: expected {expected:?}, got {answer}"
            );
            // Neither surface reports the member's own 2048-character bound for it.
            let said = answer["message"].as_str().unwrap_or_default();
            assert!(
                !said.contains("validation error detected"),
                "case {case:?} on {operation}: no constraint clause is stated, got {answer}"
            );
        }
    }
}

/// A name past the bound names no log group, whichever form the identifier carries it in — while
/// a name at the bound, and a name of a group the account holds, are resolved.
#[tokio::test]
async fn a_name_past_the_bound_is_refused_in_every_identifier_form() {
    let logs = Logs::new();
    let key = kms_key();

    // A group the account HOLDS, so the resolved rows below are about the identifier rather than
    // about an empty store.
    const HELD: &str = "/identifiers/held";
    logs.ok("CreateLogGroup", &json!({"logGroupName": HELD}))
        .await;
    let (held_arn_everything, held_arn) = logs.group_arns(HELD).await;

    let at_bound = "b".repeat(MAX_NAME_CHARS);
    let past_bound = "b".repeat(MAX_NAME_CHARS + 1);

    // (case, the identifier, whether it is an ARN, what every operation must answer)
    let rows: Vec<(&str, String, bool, Expected)> = vec![
        (
            "a bare name one character past the bound",
            past_bound.clone(),
            false,
            Expected::TooLong,
        ),
        (
            "the ARN of a group whose name is one character past the bound",
            log_group_arn(REGION, &past_bound, false),
            true,
            Expected::TooLong,
        ),
        (
            "that same ARN with the ':*' suffix a reported ARN carries",
            log_group_arn(REGION, &past_bound, true),
            true,
            Expected::TooLong,
        ),
        (
            "the ARN of a group whose name is far past the bound",
            log_group_arn(REGION, &"c".repeat(MAX_NAME_CHARS * 2), false),
            true,
            Expected::TooLong,
        ),
        (
            "a bare name AT the bound, naming a group the account does not hold",
            at_bound.clone(),
            false,
            Expected::Resolved,
        ),
        (
            "the ARN of a group whose name is AT the bound",
            log_group_arn(REGION, &at_bound, false),
            true,
            Expected::Resolved,
        ),
        (
            "the bare name of a group the account holds",
            HELD.to_string(),
            false,
            Expected::Resolved,
        ),
        (
            "the ARN of a group the account holds",
            held_arn.clone(),
            true,
            Expected::Resolved,
        ),
        (
            "the ARN of a group the account holds, with the ':*' suffix",
            held_arn_everything.clone(),
            true,
            Expected::Resolved,
        ),
    ];

    for (case, identifier, is_arn, expected) in rows {
        for (operation, body) in requests(&identifier, &key, is_arn) {
            let (status, answer) = logs.call(operation, &body).await;
            match expected {
                Expected::TooLong => {
                    assert_eq!(
                        status, 400,
                        "case {case:?} on {operation}: expected HTTP 400, got {status} {answer}"
                    );
                    let code = error_code(&answer);
                    // The KMS-key surface reads the member AS AN ARN of a target, so a value it
                    // cannot read as one is refused as the ARN it could not parse, in that
                    // surface's own class and sentence; every other operation reads "the name or
                    // ARN of the log group" and states the bound the two log names share.
                    let kms_surface =
                        operation == "AssociateKmsKey" || operation == "DisassociateKmsKey";
                    let (expected_code, expected_message) = if kms_surface {
                        (VALIDATION, format!("Failed to parse {identifier} to ARN"))
                    } else {
                        (INVALID_PARAMETER, TOO_LONG.to_string())
                    };
                    assert_eq!(
                        code, expected_code,
                        "case {case:?} on {operation}: expected {expected_code}, got {code} \
                         {answer}"
                    );
                    assert_eq!(
                        answer["message"].as_str(),
                        Some(expected_message.as_str()),
                        "case {case:?} on {operation}: expected {expected_message:?}, got {answer}"
                    );
                }
                Expected::Resolved => {
                    let said = answer["message"].as_str().unwrap_or_default();
                    assert_ne!(
                        said, TOO_LONG,
                        "case {case:?} on {operation}: the identifier is resolved rather than \
                         refused for its length, got {status} {answer}"
                    );
                    assert!(
                        !said.starts_with("Failed to parse "),
                        "case {case:?} on {operation}: the identifier is read as the ARN it is, \
                         got {status} {answer}"
                    );
                }
            }
        }
    }
}
