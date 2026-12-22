// SPDX-License-Identifier: CC0-1.0

//! WHICH modelled exception a refused request is classified under, driven over the
//! wire.
//!
//! Three rules, one subject: a refusal names the check that actually failed, and the
//! checks are applied in the order the service applies them.
//!
//! * A member's PRESENCE and a member's VALUE are two different checks. A
//!   `serviceRoleArn` the request never sent is the member's own
//!   `RoleRequiredException`; a value it DID send — an empty string included — is
//!   read as an ARN, so a value that does not open with `arn:` is
//!   `InvalidRoleException` stating the ARN grammar.
//! * An inline revision carries "the SHA256 hash value of the revision content"
//!   beside that content (`smithy_query(query="shape",shape="RawString")` and
//!   `…shape="AppSpecContent"`), so a revision whose stated digest is not the digest
//!   of its content contradicts itself: it is `InvalidRevisionException`, answered
//!   before the revision is resolved against anything the account holds.
//! * The application a request is addressed to is resolved before a member's
//!   modelled maximum LENGTH is applied, so an unknown application beside an
//!   over-long name is `ApplicationDoesNotExistException` — while the character-set
//!   and presence refusals, and a refusal of the application name itself, still come
//!   first.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{content_digest, error_code, seeded_group, Emulator};

/// The modelled maximum length of an application name and of a deployment group
/// name: both target shapes are `@length(min: 1, max: 100)`
/// (`smithy_query(query="shape",shape="ApplicationName,DeploymentGroupName")`).
const MAX_NAME_LENGTH: usize = 100;

/// RULE: a `serviceRoleArn` the request SENT is judged on its form — a value that
/// does not open with `arn:` is `InvalidRoleException` stating the ARN grammar and
/// quoting the value back — and only a member the request never sent is
/// `RoleRequiredException`.
///
/// Rows differ along what the rule generalises over: how little the value says
/// (empty, blank, one character), whether it looks like a role without being an ARN,
/// the case of the prefix, an ARN naming something else, and the member being absent
/// altogether; every value is sent to both operations that SET the role.
#[tokio::test]
async fn a_service_role_the_request_sent_is_judged_as_an_arn_and_never_as_an_absent_member() {
    let emulator = Emulator::new();
    let application = "role-classification";
    let group = seeded_group(&emulator, application, "Server").await;

    // (case, the value sent or `None` for a member the request omits, the expected
    // code, the expected sentence)
    let cases: &[(&str, Option<&str>, &str, &str)] = &[
        (
            "an empty value",
            Some(""),
            "InvalidRoleException",
            "ARNs must start with 'arn:': ",
        ),
        (
            "a blank value",
            Some("   "),
            "InvalidRoleException",
            "ARNs must start with 'arn:':    ",
        ),
        (
            "one character",
            Some("a"),
            "InvalidRoleException",
            "ARNs must start with 'arn:': a",
        ),
        (
            "a role name without the ARN prefix",
            Some("role/CodeDeployRole"),
            "InvalidRoleException",
            "ARNs must start with 'arn:': role/CodeDeployRole",
        ),
        (
            // The prefix is `arn:` exactly, so a value spelling it in capitals is
            // not an ARN either.
            "an upper-case ARN prefix",
            Some("ARN:aws:iam::123456789012:role/CodeDeployRole"),
            "InvalidRoleException",
            "ARNs must start with 'arn:': ARN:aws:iam::123456789012:role/CodeDeployRole",
        ),
        (
            // An ARN naming something other than an IAM role is a different fact
            // about the same value, and still a fact about the VALUE.
            "an ARN naming another service's resource",
            Some("arn:aws:s3:::artifacts"),
            "InvalidRoleException",
            "The service role ARN arn:aws:s3:::artifacts was specified in an invalid format",
        ),
        (
            "no serviceRoleArn member at all",
            None,
            "RoleRequiredException",
            "ServiceRoleArn is missing",
        ),
    ];

    for (index, (case, role, expected_code, expected_message)) in cases.iter().enumerate() {
        let mut create = json!({
            "applicationName": application,
            "deploymentGroupName": format!("classified-{index}"),
        });
        let mut update = json!({
            "applicationName": application,
            "currentDeploymentGroupName": group.as_str(),
        });
        if let Some(role) = role {
            create["serviceRoleArn"] = json!(role);
            update["serviceRoleArn"] = json!(role);
        }
        let (status, body) = emulator.call("CreateDeploymentGroup", create).await;
        assert_eq!(
            (status, error_code(&body).as_str(), body["message"].as_str()),
            (400, *expected_code, Some(*expected_message)),
            "case {case:?}: CreateDeploymentGroup must answer 400 {expected_code} \
             {expected_message:?}, got {status} with {body:?}"
        );
        // The update models no `RoleRequiredException` and leaves the group's role
        // unchanged where the request names none, so only the rows that SEND a value
        // are asked of it.
        if role.is_none() {
            continue;
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", update).await;
        assert_eq!(
            (status, error_code(&body).as_str(), body["message"].as_str()),
            (400, "InvalidRoleException", Some(*expected_message)),
            "case {case:?}: UpdateDeploymentGroup must answer 400 InvalidRoleException \
             {expected_message:?}, got {status} with {body:?}"
        );
    }

    // Nothing was created for any refused request.
    let listed = emulator
        .ok(
            "ListDeploymentGroups",
            json!({"applicationName": application}),
        )
        .await;
    assert_eq!(
        listed["deploymentGroups"],
        json!([group.as_str()]),
        "case the refused creates: expected only the seeded group to exist, got {listed:?}"
    );
}

/// An inline revision of `form` carrying `content`, stating `sha256`.
///
/// `form` is a value of the model's `RevisionLocationType`
/// (`smithy_query(query="shape",shape="RevisionLocationType")`) and names the member
/// the pair is carried in.
fn inline_revision(form: &str, content: &str, sha256: &str) -> Value {
    let member = if form == "String" {
        "string"
    } else {
        "appSpecContent"
    };
    json!({"revisionType": form, member: {"content": content, "sha256": sha256}})
}

/// The sentence an inline revision whose digest is not its content's is refused
/// with: CodeDeploy's own fixed text for that disagreement, naming the raw string
/// the inline document is read as whichever inline member carried it.
fn digest_mismatch_sentence() -> String {
    "sha256 value of the String doesn't match the content sha256 value".to_string()
}

/// RULE: an inline revision whose stated `sha256` is not the digest of its content
/// is refused with `InvalidRevisionException` — at every operation that takes a
/// `RevisionLocation`, and before the revision is resolved against the revisions the
/// account holds.
///
/// Rows differ along what the rule generalises over: the inline FORM the pair is
/// carried in, the content it is over, and the digest stated — the digest of other
/// content, a truncated digest of its own content, a digest-shaped value of the full
/// length, and the digest of the content itself (accepted), in upper case too, since
/// a hex digest names the same bytes in either case.
#[tokio::test]
async fn an_inline_revision_whose_digest_is_not_its_contents_is_refused_as_invalid() {
    let emulator = Emulator::new();
    let application = "digest-classification";
    let group = seeded_group(&emulator, application, "Lambda").await;
    let appspec = "version: 0.0\nResources:\n  - web: {}\n";
    let other = "version: 0.0\n";
    let truncated = content_digest(appspec)[..32].to_string();
    let digest_shaped = "0".repeat(content_digest(appspec).len());

    // (case, the form, the content, the digest stated, whether the pair agrees)
    let cases: &[(&str, &str, &str, String, bool)] = &[
        (
            "a string revision stating the digest of other content",
            "String",
            appspec,
            content_digest(other),
            false,
        ),
        (
            "an AppSpecContent revision stating the digest of other content",
            "AppSpecContent",
            appspec,
            content_digest(other),
            false,
        ),
        (
            "a string revision stating a truncated digest of its own content",
            "String",
            appspec,
            truncated,
            false,
        ),
        (
            "an AppSpecContent revision stating a digest-shaped value",
            "AppSpecContent",
            other,
            digest_shaped,
            false,
        ),
        (
            "a string revision stating the digest of its own content",
            "String",
            appspec,
            content_digest(appspec),
            true,
        ),
        (
            "an AppSpecContent revision stating that digest in upper case",
            "AppSpecContent",
            appspec,
            content_digest(appspec).to_uppercase(),
            true,
        ),
    ];

    for (case, form, content, sha256, agrees) in cases {
        let revision = inline_revision(form, content, sha256);
        let sentence = digest_mismatch_sentence();
        // Every operation that takes a revision reads it the same way: the two that
        // RECORD one and the two that read one back.
        let calls: &[(&str, Value)] = &[
            (
                "RegisterApplicationRevision",
                json!({"applicationName": application, "revision": &revision}),
            ),
            (
                "GetApplicationRevision",
                json!({"applicationName": application, "revision": &revision}),
            ),
            (
                "BatchGetApplicationRevisions",
                json!({"applicationName": application, "revisions": [&revision]}),
            ),
            (
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group.as_str(),
                    "deploymentConfigName": "CodeDeployDefault.LambdaAllAtOnce",
                    "revision": &revision,
                }),
            ),
        ];
        for (operation, request) in calls {
            let (status, body) = emulator.call(operation, request.clone()).await;
            if *agrees {
                // A revision whose digest IS its content's is not refused for the
                // digest; what each operation then answers is its own subject (a
                // revision nobody registered is still a miss).
                assert_ne!(
                    body["message"].as_str(),
                    Some(sentence.as_str()),
                    "case {case:?}: {operation} must not refuse a revision whose digest is its \
                     content's, got {status} with {body:?}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (400, "InvalidRevisionException", Some(sentence.as_str())),
                "case {case:?}: {operation} must answer 400 InvalidRevisionException \
                 {sentence:?}, got {status} with {body:?}"
            );
        }
    }

    // And the self-consistency is judged BEFORE the lookup: a revision the
    // application HOLDS is still refused when the request spells its digest wrong,
    // rather than answered as the revision it would otherwise name.
    let registered = inline_revision("String", appspec, &content_digest(appspec));
    emulator
        .ok(
            "RegisterApplicationRevision",
            json!({"applicationName": application, "revision": &registered}),
        )
        .await;
    let read = emulator
        .ok(
            "GetApplicationRevision",
            json!({"applicationName": application, "revision": &registered}),
        )
        .await;
    assert_eq!(
        read["revision"]["string"]["sha256"].as_str(),
        Some(content_digest(appspec).as_str()),
        "case the registered revision: expected it to read back with its digest, got {read:?}"
    );
    let contradictory = inline_revision("String", appspec, &content_digest(other));
    let (status, body) = emulator
        .call(
            "GetApplicationRevision",
            json!({"applicationName": application, "revision": &contradictory}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidRevisionException"),
        "case the registered revision spelled with the wrong digest: expected the revision to be \
         refused rather than resolved, got {status} with {body:?}"
    );
}

/// RULE: the application a request is addressed to is resolved BEFORE a member's
/// modelled maximum length is applied, so an unknown application beside an over-long
/// name answers `ApplicationDoesNotExistException` naming that application — while
/// the character-set refusal, and a refusal of the application name itself, are
/// answered ahead of the application.
///
/// Rows differ along what the rule generalises over: whether the application exists,
/// and what the OTHER name fails — its length (one past the bound and far past it),
/// its character set, or nothing at all — plus the application name failing its own
/// length. Each row is sent to every operation addressed to one application and one
/// of its deployment groups, including the one whose names arrive in a batch.
#[tokio::test]
async fn an_unknown_application_is_answered_before_another_members_length_bound() {
    let emulator = Emulator::new();
    let known = "ordering-app";
    let group = seeded_group(&emulator, known, "Server").await;
    let unknown = "ordering-ghost";
    let past_bound = "g".repeat(MAX_NAME_LENGTH + 1);
    let far_past_bound = "g".repeat(MAX_NAME_LENGTH * 4);
    let at_bound = "g".repeat(MAX_NAME_LENGTH);
    let over_long_application = "a".repeat(MAX_NAME_LENGTH + 1);

    // (case, the application named, the group name named, the expected code)
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "an unknown application beside a group name one past the bound",
            unknown,
            &past_bound,
            "ApplicationDoesNotExistException",
        ),
        (
            "an unknown application beside a group name far past the bound",
            unknown,
            &far_past_bound,
            "ApplicationDoesNotExistException",
        ),
        (
            "an unknown application beside a group name AT the bound",
            unknown,
            &at_bound,
            "ApplicationDoesNotExistException",
        ),
        (
            "an unknown application beside a well-formed group name",
            unknown,
            "ordering-group",
            "ApplicationDoesNotExistException",
        ),
        (
            // The character set is read as the request is read, ahead of the
            // application the request is addressed to.
            "an unknown application beside a group name outside the character set",
            unknown,
            "has spaces",
            "InvalidDeploymentGroupNameException",
        ),
        (
            // The application resolves, so the bound is applied after all.
            "a known application beside a group name past the bound",
            known,
            &past_bound,
            "InvalidDeploymentGroupNameException",
        ),
        (
            // The application name is what resolution READS, so a name no
            // application could hold is refused for its own form.
            "an over-long application name beside an over-long group name",
            &over_long_application,
            &past_bound,
            "InvalidApplicationNameException",
        ),
    ];

    for (case, application, group_name, expected) in cases {
        let calls: &[(&str, Value)] = &[
            (
                "ListDeployments",
                json!({"applicationName": application, "deploymentGroupName": group_name}),
            ),
            (
                "GetDeploymentGroup",
                json!({"applicationName": application, "deploymentGroupName": group_name}),
            ),
            (
                "BatchGetDeploymentGroups",
                json!({"applicationName": application, "deploymentGroupNames": [group_name]}),
            ),
        ];
        for (operation, request) in calls {
            let (status, body) = emulator.call(operation, request.clone()).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, *expected),
                "case {case:?}: {operation} must answer 400 {expected}, got {status} with \
                 {body:?}"
            );
            if *expected == "ApplicationDoesNotExistException" {
                // The SUBJECT of the sentence is the one the operation reports:
                // the batch read resolves the account's applications and reports
                // that account, while the readers addressed to one application
                // name the application they could not find.
                let subject = if *operation == "BatchGetDeploymentGroups" {
                    format!("Applications not found for {}", engine::emulator_account_id())
                } else {
                    format!("No application found for name: {application}")
                };
                assert_eq!(
                    body["message"].as_str(),
                    Some(subject.as_str()),
                    "case {case:?}: {operation} must answer {subject:?}, got {body:?}"
                );
            }
        }
    }

    // The application that DOES exist still answers its own listing, so the layer
    // that restores the order has not claimed a request it has no answer for.
    let listed = emulator
        .ok(
            "ListDeployments",
            json!({"applicationName": known, "deploymentGroupName": group.as_str()}),
        )
        .await;
    assert_eq!(
        listed["deployments"],
        json!([]),
        "case the known application: expected an empty listing, got {listed:?}"
    );
}
