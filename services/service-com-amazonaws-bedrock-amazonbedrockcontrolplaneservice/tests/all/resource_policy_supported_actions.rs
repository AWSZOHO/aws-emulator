// SPDX-License-Identifier: CC0-1.0

//! Which ACTIONS a Bedrock resource policy may grant, over `PutResourcePolicy` and the read
//! that follows it.
//!
//! The rules under test:
//!
//! 1. **A resource policy is admitted only when every action its statements GRANT is one Amazon
//!    Bedrock shares the ADDRESSED resource's family through** — for a guardrail, applying it to
//!    an inference and reading it, the two actions the guardrail-sharing documentation writes
//!    into its resource-policy example; for a model, copying it, the one the model-copy
//!    documentation grants (`src/ops/put_resource_policy.rs`). A document naming anything else
//!    for that family — a management action, the other family's sharing action, another vendor's
//!    action, or a wildcard that covers them — is no supported policy FORMAT, and is refused 400
//!    `ValidationException` with Amazon Bedrock's one fixed sentence [`NONCONFORMING`], which
//!    names nothing of the request. A family Amazon Bedrock documents no sharing format for (a
//!    prompt router here) has no set of actions to be held to, so only the policy grammar
//!    decides its documents.
//! 2. **A refused put leaves the document the resource already holds exactly as it was**, so
//!    the read after it reports the last document that WAS admitted rather than the one the
//!    service rejected: a caller reconciling its intended policy against the service never sees
//!    grants the put it was refused asked for.
//!
//! The rows differ along what the rule generalises over: the resource FAMILY the policy is
//! attached to, the action's namespace and name, whether it is named alone, beside a supported
//! one, or by a wildcard, the FORM the element is written in (one string or a list), which
//! statement of several carries it, and whether the actions are named by the granting element
//! or by its complement — `NotAction` names the actions a statement says nothing about, so a
//! document carrying one grants none of them.
//!
//! The status codes come from the model
//! (`smithy_query(query="operation",operation="PutResourcePolicy,GetResourcePolicy")`: `POST
//! /resource-policy` -> 201, `GET /resource-policy/{resourceArn}` -> 200 with
//! `resourcePolicy`, `ValidationException` 400 on the put).

use std::time::Duration;

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, ACCOUNT, REGION};

/// Amazon Bedrock's sentence for a document that is not one of the supported policy formats,
/// word for word (`src/ops/put_resource_policy.rs`). Entirely fixed text.
const NONCONFORMING: &str =
    "The provided policy document does not conform to the supported policy formats. For more \
     information about valid policy document formats, check out the Amazon Bedrock Guardrails \
     documentation";

const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "ValidationException";

/// A guardrail created through `CreateGuardrail`, as its `guardrailArn`.
async fn guardrail_arn(emu: &Emulator, name: &str) -> String {
    let created = emu
        .create(json!({
            "name": name,
            "blockedInputMessaging": "blocked in",
            "blockedOutputsMessaging": "blocked out",
        }))
        .await;
    assert_eq!(
        created.status, 202,
        "setup {name:?}: CreateGuardrail must answer 202, got {} with {:?}",
        created.status, created.body
    );
    created.text("guardrailArn")
}

/// A prompt router created through `CreatePromptRouter`, as its `promptRouterArn` — a family
/// Amazon Bedrock documents no resource-policy sharing format for.
async fn prompt_router_arn(emu: &Emulator, name: &str) -> String {
    let model = |model: &str| format!("arn:aws:bedrock:{REGION}::foundation-model/{model}");
    let created = emu
        .call(
            "POST",
            "/prompt-routers",
            Some(json!({
                "promptRouterName": name,
                "models": [{ "modelArn": model("amazon.nova-pro-v1:0") }],
                "fallbackModel": { "modelArn": model("amazon.nova-lite-v1:0") },
                "routingCriteria": { "responseQualityDifference": 5.0 },
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup {name:?}: CreatePromptRouter must answer 200, got {} with {:?}",
        created.status, created.body
    );
    created.text("promptRouterArn")
}

/// The `importedModelArn` of a model this account imported: the model family, whose sharing
/// format is the model COPY.
///
/// The import completes on the clock, so the job is POLLED until it reports the model it
/// imported rather than waited on for a fixed span.
async fn imported_model_arn(emu: &Emulator, name: &str) -> String {
    let created = emu
        .call(
            "POST",
            "/model-import-jobs",
            Some(json!({
                "jobName": format!("{name}-job"),
                "importedModelName": name,
                "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/bedrock-import"),
                "modelDataSource": {
                    "s3DataSource": { "s3Uri": "s3://imported-models/weights" },
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "setup {name:?}: CreateModelImportJob must answer 201, got {} with {:?}",
        created.status, created.body
    );
    let job_arn = created.text("jobArn");
    let path = format!("/model-import-jobs/{}", label(&job_arn));
    // A generous deadline, polled for the CONDITION: the model the job imports exists once the
    // completion the clock owes has been materialised, which is when a read of the model
    // itself resolves.
    for _ in 0..600 {
        let read = emu.call("GET", &path, None).await;
        assert_eq!(
            read.status, 200,
            "setup {name:?}: GetModelImportJob must answer 200, got {} with {:?}",
            read.status, read.body
        );
        if let Some(arn) = read.get("importedModelArn").as_str() {
            let model = emu
                .call("GET", &format!("/imported-models/{}", label(arn)), None)
                .await;
            if model.status == 200 {
                return arn.to_string();
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("setup {name:?}: the import job never produced the model it imports")
}

/// One policy document granting `action` on `resource`, with the account's root as its
/// principal — the form the guardrail-sharing example is written in.
fn granting(action: Value, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": action,
            "Resource": resource,
        }],
    })
    .to_string()
}

/// The documents a put must ADMIT, as `(case, document)` over the guardrail `resource`.
fn admitted(resource: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "one supported action, named alone",
            granting(json!("bedrock:ApplyGuardrail"), resource),
        ),
        (
            "both supported actions, named in a list",
            granting(
                json!(["bedrock:ApplyGuardrail", "bedrock:GetGuardrail"]),
                resource,
            ),
        ),
        (
            "a supported action spelled in another case, as IAM reads an action name",
            granting(json!("BEDROCK:applyguardrail"), resource),
        ),
        (
            "two statements, each granting one supported action",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
                        "Action": "bedrock:ApplyGuardrail",
                        "Resource": resource,
                    },
                    {
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": ["bedrock:GetGuardrail"],
                        "Resource": resource,
                    },
                ],
            })
            .to_string(),
        ),
        (
            "a Deny whose complement names an action it grants nothing of",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "NotPrincipal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
                    "NotAction": "bedrock:DeleteGuardrail",
                    "Resource": resource,
                }],
            })
            .to_string(),
        ),
    ]
}

/// The documents a put must REFUSE on a GUARDRAIL, as `(case, document)`.
fn refused(resource: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "a management action of the resource",
            granting(json!("bedrock:UpdateGuardrail"), resource),
        ),
        (
            "the delete of the resource",
            granting(json!("bedrock:DeleteGuardrail"), resource),
        ),
        (
            "a versioning action of the resource",
            granting(json!("bedrock:CreateGuardrailVersion"), resource),
        ),
        (
            "a listing action of the service",
            granting(json!("bedrock:ListGuardrails"), resource),
        ),
        (
            "the sharing action of ANOTHER resource family",
            granting(json!("bedrock:CopyModel"), resource),
        ),
        (
            "every action of the service, by wildcard",
            granting(json!("bedrock:*"), resource),
        ),
        (
            "every action of every service, by wildcard",
            granting(json!("*"), resource),
        ),
        (
            "another vendor's action",
            granting(json!("s3:GetObject"), resource),
        ),
        (
            "an unsupported action named beside a supported one",
            granting(
                json!(["bedrock:ApplyGuardrail", "bedrock:UpdateGuardrail"]),
                resource,
            ),
        ),
        (
            "the second statement of two names the unsupported action",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
                        "Action": "bedrock:ApplyGuardrail",
                        "Resource": resource,
                    },
                    {
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "bedrock:UpdateGuardrail",
                        "Resource": resource,
                    },
                ],
            })
            .to_string(),
        ),
        (
            "an unsupported action a DENY names",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "bedrock:UpdateGuardrail",
                    "Resource": resource,
                }],
            })
            .to_string(),
        ),
    ]
}

async fn put_policy(emu: &Emulator, resource_arn: &str, document: &str) -> crate::support::Reply {
    emu.call(
        "POST",
        "/resource-policy",
        Some(json!({ "resourceArn": resource_arn, "resourcePolicy": document })),
    )
    .await
}

async fn stated_policy(emu: &Emulator, resource_arn: &str) -> String {
    let read = emu
        .call(
            "GET",
            &format!("/resource-policy/{}", label(resource_arn)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "the read of the stored policy must answer 200, got {} with {:?}",
        read.status, read.body
    );
    read.text("resourcePolicy")
}

/// A document granting only the actions Amazon Bedrock shares a resource through is attached;
/// one naming any other action is refused with the fixed sentence and attaches nothing.
#[tokio::test]
async fn only_the_actions_a_resource_policy_grants_are_admitted() {
    let emu = emulator();
    let arn = guardrail_arn(&emu, "supported-actions").await;

    for (case, document) in admitted(&arn) {
        let put = put_policy(&emu, &arn, &document).await;
        assert_eq!(
            put.status, 201,
            "case {case:?}: expected the document to be attached, got {} with {:?}",
            put.status, put.body
        );
        let stated = stated_policy(&emu, &arn).await;
        let reported: Value = serde_json::from_str(&stated)
            .unwrap_or_else(|error| panic!("case {case:?}: {stated:?} is not JSON: {error}"));
        let submitted: Value = serde_json::from_str(&document)
            .unwrap_or_else(|error| panic!("case {case:?}: {document:?} is not JSON: {error}"));
        assert_eq!(
            reported, submitted,
            "case {case:?}: expected the attached document to read back, got {stated:?}"
        );
    }

    for (case, document) in refused(&arn) {
        let put = put_policy(&emu, &arn, &document).await;
        assert_eq!(
            put.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS} for an action no resource policy \
             grants, got {} with {:?}",
            put.status, put.body
        );
        assert_eq!(
            put.error.as_deref(),
            Some(REFUSED_CODE),
            "case {case:?}: expected the modelled {REFUSED_CODE}, got {:?}",
            put.error
        );
        assert_eq!(
            put.text("message"),
            NONCONFORMING,
            "case {case:?}: expected Bedrock's fixed non-conforming-document sentence, got {:?}",
            put.body
        );
    }
}

/// A refused put leaves the stored document alone: the read after each refusal reports the last
/// document that was admitted, with the grants that document carried.
#[tokio::test]
async fn a_refused_put_leaves_the_stored_document_untouched() {
    let emu = emulator();
    let arn = guardrail_arn(&emu, "refused-put-keeps-the-policy").await;

    let attached = granting(
        json!(["bedrock:ApplyGuardrail", "bedrock:GetGuardrail"]),
        &arn,
    );
    let put = put_policy(&emu, &arn, &attached).await;
    assert_eq!(
        put.status, 201,
        "case \"the attached policy\": expected HTTP 201, got {} with {:?}",
        put.status, put.body
    );
    let stored = stated_policy(&emu, &arn).await;

    for (case, document) in refused(&arn) {
        let rejected = put_policy(&emu, &arn, &document).await;
        assert_eq!(
            rejected.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {} with {:?}",
            rejected.status, rejected.body
        );
        let after = stated_policy(&emu, &arn).await;
        assert_eq!(
            after, stored,
            "case {case:?}: expected the refused put to leave the stored document untouched, \
             got {after:?}"
        );
        let reported: Value = serde_json::from_str(&after)
            .unwrap_or_else(|error| panic!("case {case:?}: {after:?} is not JSON: {error}"));
        assert_eq!(
            reported["Statement"][0]["Action"],
            json!(["bedrock:ApplyGuardrail", "bedrock:GetGuardrail"]),
            "case {case:?}: expected the grants of the admitted document, got {after:?}"
        );
    }
}

/// Which actions are admitted is a question about the RESOURCE, not about the operation: a
/// guardrail is shared for applying and reading it, a model for copying it, and a family Amazon
/// Bedrock documents no sharing format for is held to the policy grammar alone.
///
/// The rows differ along the resource family and the action, and each action is asserted on
/// EVERY family, so one family's sharing action is not admitted on another's resource.
#[tokio::test]
async fn the_admitted_actions_are_the_addressed_resources_own() {
    let emu = emulator();
    let guardrail = guardrail_arn(&emu, "family-keyed-guardrail").await;
    let model = imported_model_arn(&emu, "family-keyed-model").await;
    let router = prompt_router_arn(&emu, "family-keyed-router").await;

    // (case, the resource the policy is attached to, the action it grants, whether Amazon
    // Bedrock shares that family through that action).
    let rows: Vec<(&str, &String, &str, bool)> = vec![
        (
            "a guardrail shared for applying it",
            &guardrail,
            "bedrock:ApplyGuardrail",
            true,
        ),
        (
            "a guardrail shared for reading it",
            &guardrail,
            "bedrock:GetGuardrail",
            true,
        ),
        (
            "a guardrail granting the model-copy action",
            &guardrail,
            "bedrock:CopyModel",
            false,
        ),
        (
            "a model shared for copying it",
            &model,
            "bedrock:CopyModel",
            true,
        ),
        (
            "a model granting a guardrail's sharing action",
            &model,
            "bedrock:ApplyGuardrail",
            false,
        ),
        (
            "a model granting its own management action",
            &model,
            "bedrock:DeleteImportedModel",
            false,
        ),
        (
            "a family with no documented sharing format, granting a guardrail's action",
            &router,
            "bedrock:ApplyGuardrail",
            true,
        ),
        (
            "a family with no documented sharing format, granting its own read",
            &router,
            "bedrock:GetPromptRouter",
            true,
        ),
    ];

    for (case, resource, action, shared) in rows {
        let document = granting(json!(action), resource);
        let put = put_policy(&emu, resource, &document).await;
        if shared {
            assert_eq!(
                put.status, 201,
                "case {case:?}: expected the document to be attached, got {} with {:?}",
                put.status, put.body
            );
            continue;
        }
        assert_eq!(
            put.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS} for an action this family is not \
             shared through, got {} with {:?}",
            put.status, put.body
        );
        assert_eq!(
            put.text("message"),
            NONCONFORMING,
            "case {case:?}: expected Bedrock's fixed non-conforming-document sentence, got {:?}",
            put.body
        );
    }
}
