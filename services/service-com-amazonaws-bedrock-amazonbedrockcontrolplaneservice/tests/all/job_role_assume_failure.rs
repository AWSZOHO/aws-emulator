// SPDX-License-Identifier: CC0-1.0

//! What a job create answers when the role it hands Amazon Bedrock is one this account's IAM
//! holds NOTHING under, driven over the real wire path (a restJson1 request through the
//! multi-service router into this service mounted beside IAM and STS on one engine).
//!
//! THE RULE UNDER TEST: **the two halves of a job create's role decision are answered with
//! two different modelled errors. A role this account's IAM holds nothing under is an
//! `sts:AssumeRole` Amazon Bedrock cannot make at all, which it reports against the REQUEST —
//! 400 `ValidationException`, naming the `roleArn` the request carried — while a role that IS
//! there and may not be handed over (the caller's `iam:PassRole` is withheld, the value names
//! another account's role, or the role's trust withholds the assume) stays the authorization
//! refusal, 403 `AccessDeniedException` with the pass-role sentence.** Either way the create
//! writes no job.
//!
//! The rows span what the rule generalises over rather than one recorded request:
//!
//! * the OPERATION — every job create of this service that passes a role the job runs as
//!   (`crate::job_pass_role_source_arn::job_creates`), so the answer is a property of the
//!   decision and not of one handler;
//! * the SPELLING of the role IAM holds nothing under: a plain name, a name under an IAM
//!   path, a name at the published length, and the EMPTY account field the member's pattern
//!   admits (which names no other account, hence this one);
//! * and the two neighbouring verdicts for the same creates: a held, trusted role is
//!   admitted, and a held role whose trust withholds the assume is the 403.
//!
//! Every expectation is derived from the model
//! (`smithy_query(query="operation",operation="CreateEvaluationJob,CreateModelInvocationJob,CreateModelCustomizationJob")`:
//! `roleArn` `@required` under `RoleArn`, `@pattern ^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`,
//! with `AccessDeniedException` at `@httpError(403)` and `ValidationException` at 400) or from
//! the sentence this service is recorded answering, which the crate states once
//! (`crate::state::assume_role_failed_message`).
//!
//! The emulator, the signed call and the role fixture are the harnesses
//! `crate::custom_model_authorization` and `crate::control_plane_authorization` own, reused
//! rather than copied: one rule, one dispatch path.

use serde_json::json;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::control_plane_authorization::{given_role, trust, JOB_ROLE};
use crate::custom_model_authorization::{emulator, ACCOUNT_KEY_ID};
use crate::job_pass_role_source_arn::job_creates;
use crate::support::ACCOUNT;

/// The sentence a pass of a role that IS there is refused with, spelled here so this suite
/// pins the wording a client reads rather than reading it off the service.
const PASS_ROLE_REFUSAL: &str = "Cross-account pass role is not allowed.";

/// The most characters an IAM role NAME may carry ("RoleName … Length Constraints: Minimum
/// length of 1. Maximum length of 64", IAM API Reference `GetRole`), which is what the
/// longest row below fills: a name past it is not a name IAM answers about at all, so it
/// would establish nothing about the role.
const MAX_ROLE_NAME: usize = 64;

/// Role ARNs this account's IAM holds nothing under, each inside the member's published
/// form: the name alone, a name under an IAM path, the EMPTY account field the pattern
/// admits, and a name at IAM's own length bound.
fn absent_roles() -> Vec<(&'static str, String)> {
    let path_prefix = format!("arn:aws:iam::{ACCOUNT}:role/");
    vec![
        (
            "a role name nothing created",
            format!("{path_prefix}NoSuchBedrockJobRole"),
        ),
        (
            "a role name under an IAM path",
            format!("{path_prefix}service-role/NoSuchBedrockJobRole"),
        ),
        (
            // An empty account field names no OTHER account, so the role it names is one
            // this account's IAM can be asked about — and it holds nothing under it.
            "the empty account field the pattern admits",
            "arn:aws:iam:::role/NoSuchBedrockJobRole".to_string(),
        ),
        (
            "a role name at IAM's own length bound",
            format!("{path_prefix}{}", "r".repeat(MAX_ROLE_NAME)),
        ),
    ]
}

#[tokio::test]
async fn a_role_this_account_does_not_hold_is_an_assume_the_create_reports_on_the_request() {
    let emu = emulator();
    // The role the admitted rows pass, held by this account and trusted to this service, so
    // the refusals below turn on the role the request NAMES and not on this account's IAM
    // being unreachable.
    given_role(&emu.engine, JOB_ROLE, Some(&trust(None)));
    let held = format!("arn:aws:iam::{ACCOUNT}:role/{JOB_ROLE}");

    for (create_index, create) in job_creates().iter().enumerate() {
        for (role_index, (role_case, role_arn)) in absent_roles().iter().enumerate() {
            let case = format!("{} / {role_case}", create.case);
            let name = format!("assume-fail-{create_index}-{role_index}");
            let reply = emu
                .call_as(
                    ACCOUNT_KEY_ID,
                    "POST",
                    create.path,
                    Some((create.body)(&name, role_arn)),
                )
                .await;
            assert_eq!(
                reply.status, 400,
                "case {case:?}: an assume that cannot be made is reported against the request \
                 (ValidationException is modelled @httpError(400)), got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error.as_deref(),
                Some("ValidationException"),
                "case {case:?}: expected ValidationException, got {:?}",
                reply.error
            );
            let expected = bedrock::state::assume_role_failed_message(role_arn);
            assert_eq!(
                reply.get("message"),
                json!(expected),
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.body
            );
            // The one variable part is the role the request carried, echoed as submitted.
            let message = reply.get("message").as_str().unwrap_or_default().to_string();
            assert!(
                message.contains(role_arn.as_str()),
                "case {case:?}: the refusal names the roleArn the request carried, got \
                 {message:?}"
            );
            assert!(
                reply.get("jobArn").is_null(),
                "case {case:?}: a refused create mints no job ARN, got {:?}",
                reply.body
            );
        }

        // The neighbouring verdict: the SAME create, with a role this account holds and has
        // trusted to this service, is admitted — so the rows above are refused for the role
        // being absent and not for the create being unservable.
        let case = format!("{} / a held, trusted role", create.case);
        let admitted = emu
            .call_as(
                ACCOUNT_KEY_ID,
                "POST",
                create.path,
                Some((create.body)(&format!("held-role-{create_index}"), &held)),
            )
            .await;
        assert_eq!(
            admitted.status, create.success,
            "case {case:?}: a pass this account may make must be admitted, got {} {:?}",
            admitted.status, admitted.body
        );
    }
}

#[tokio::test]
async fn a_held_role_that_may_not_be_passed_stays_the_authorization_refusal() {
    let emu = emulator();
    // A role this account HOLDS whose trust policy grants another service only: there is a
    // role to hand over, and it may not be handed to this one.
    given_role(
        &emu.engine,
        JOB_ROLE,
        Some(&json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "sagemaker.amazonaws.com" },
                "Action": "sts:AssumeRole",
            }],
        })),
    );
    let held = format!("arn:aws:iam::{ACCOUNT}:role/{JOB_ROLE}");

    for (index, create) in job_creates().iter().enumerate() {
        let case = format!("{} / a held role trusting another service", create.case);
        let reply = emu
            .call_as(
                ACCOUNT_KEY_ID,
                "POST",
                create.path,
                Some((create.body)(&format!("withheld-{index}"), &held)),
            )
            .await;
        assert_eq!(
            reply.status, 403,
            "case {case:?}: a pass of a role that is THERE is the authorization refusal, got \
             {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("AccessDeniedException"),
            "case {case:?}: expected AccessDeniedException, got {:?}",
            reply.error
        );
        assert_eq!(
            reply.get("message"),
            json!(PASS_ROLE_REFUSAL),
            "case {case:?}: expected {PASS_ROLE_REFUSAL:?}, got {:?}",
            reply.body
        );
    }
}
