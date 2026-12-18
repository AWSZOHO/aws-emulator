// SPDX-License-Identifier: CC0-1.0

//! A probe of WHAT a constraint refusal of this service quotes back, driven over the
//! wire through the shared [`super::harness`].
//!
//! The RULE asserted here: a clause refusing a value the model's own `@length` admits no
//! more of quotes that value WHOLE — it is the one place a refusal reports the caller's
//! own input back, so a client comparing what it sent against what was refused has to see
//! its own bytes. That holds for the longest member this model declares as much as for a
//! short one: `PolicyType` admits 131072 characters
//! (`smithy_query(query="shape",shape="PolicyType")`), so a clause about a `Policy` one
//! character past it quotes 131073 characters rather than a shortened rendering of them.
//!
//! What a key policy document's own SIZE is measured against is the other half of the
//! same member's rules and is [`super::key_policy_layout`].

use serde_json::json;

use super::harness::{refused, router, REGION};

/// The `@length` maximum of `PolicyType`, the longest member this model declares
/// (`smithy_query(query="shape",shape="PolicyType")`).
const MAX_POLICY_LENGTH: usize = 131_072;

/// A value past the member's maximum is refused by the boundary walk with the AWS
/// constraint envelope, and the clause quotes the whole submitted value.
///
/// The rows differ in how far past the maximum the value goes — one character, a
/// kilobyte, and half the member again — and in which of the three operations that take a
/// key policy carries it, since the refusal is the model's own and is the same for each.
#[tokio::test]
async fn a_clause_about_the_longest_member_quotes_the_whole_value() {
    let router = router();
    let root = format!("arn:aws:iam::{}:root", engine::emulator_account_id());
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AccountRootAdministers",
            "Effect": "Allow",
            "Principal": {"AWS": root},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
    .to_string();

    for past in [1_usize, 1_024, 65_536] {
        let length = MAX_POLICY_LENGTH + past;
        let mut policy = document.clone();
        policy.extend(std::iter::repeat_n(' ', length - document.len()));
        for (operation, request) in [
            ("CreateKey", json!({"Policy": policy.clone()})),
            (
                "PutKeyPolicy",
                json!({
                    "KeyId": "1234abcd-12ab-34cd-56ef-1234567890ab",
                    "Policy": policy.clone(),
                }),
            ),
            (
                "ReplicateKey",
                json!({
                    "KeyId": "1234abcd-12ab-34cd-56ef-1234567890ab",
                    "ReplicaRegion": "us-west-2",
                    "Policy": policy.clone(),
                }),
            ),
        ] {
            let case = format!("{past} characters past the maximum on {operation}");
            let (status, code, message) = refused(&router, REGION, operation, &request).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "ValidationException"),
                "case {case}: expected HTTP 400 ValidationException, got {status} {code}"
            );
            assert_eq!(
                message,
                format!(
                    "1 validation error detected: Value '{policy}' at 'policy' failed to \
                     satisfy constraint: Member must have length less than or equal to \
                     {MAX_POLICY_LENGTH}"
                ),
                "case {case}: the clause must quote the whole submitted value, got a \
                 message of {} characters",
                message.len()
            );
        }
    }
}
