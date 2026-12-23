// SPDX-License-Identifier: CC0-1.0

//! WHICH modelled exception a refused CodeDeploy request earns, driven over the
//! wire.
//!
//! RULES under test — each one about the CLASS of a 400, which is the
//! machine-readable half of the contract a client branches on:
//!
//! * a required part of a `revision` the request never stated — the
//!   `RevisionLocation` itself, its `revisionType`, or the location member that
//!   type names — is the missing-required-input refusal
//!   `RevisionRequiredException`, whose sentence names the absent part, while a
//!   part the request DID state that addresses nothing is
//!   `InvalidRevisionException`;
//! * `InvalidDeploymentTargetIdException` is only for a `targetId` outside the
//!   FORM its deployment's compute platform reports targets under — for a
//!   Lambda deployment, the function and the alias traffic shifts on, each a
//!   resource name — so a well-formed id the deployment holds no target
//!   under is the lookup miss `DeploymentTargetDoesNotExistException`, which
//!   names the target by its ARN, while an id outside the SHAPE that form takes
//!   is `InvalidInstanceNameException` stating the shape;
//! * `ListDeployments` refuses an `externalId` named beside BOTH halves of the
//!   `applicationName` / `deploymentGroupName` pair as a fault of the input
//!   (`InvalidInputException`), judged before any resource the request names is
//!   resolved.
//!
//! The harness (`Emulator`, `error_code`, `s3_revision`, `seeded_group`) is the
//! lifecycle suite's and the fleet helpers are the target suites', so every case
//! goes through the same front door a client uses.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, s3_revision, seeded_group, terminal_deployment, Emulator,
};
use crate::list_deployment_targets::{deploy, group_with};

/// Call `operation`, require HTTP 400, and answer `(the error code, the
/// message)`.
async fn refused(emulator: &Emulator, case: &str, operation: &str, request: Value) -> (String, String) {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {status} with {body:?}"
    );
    let message = body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string();
    (error_code(&body), message)
}

/// The two sentences one refusal is stated with: as the call that REGISTERS a
/// revision words it, and as every other call taking one words it. They differ
/// only where CodeDeploy words the refusal as what the call was going to do with
/// the revision.
type Sentences = (&'static str, &'static str);

// ---------------------------------------------------------------------------
// An absent part of a revision is not a malformed one
// ---------------------------------------------------------------------------

/// RULE: a required part of a revision the request never stated is
/// `RevisionRequiredException` naming that part, and a part it stated that
/// addresses nothing is `InvalidRevisionException`.
#[tokio::test]
async fn an_unstated_part_of_a_revision_is_the_required_refusal_and_a_bad_one_is_not() {
    let emulator = Emulator::new();
    let application = "revision-parts";
    let group = seeded_group(&emulator, application, "Server").await;

    // Rows differ along WHICH part the revision leaves out — the revision
    // itself, its type, and the location member each of `RevisionLocationType`'s
    // own values names (`smithy_query(query="shape",
    // shape="RevisionLocationType")`: S3 | GitHub | String | AppSpecContent) —
    // and along a part being absent rather than unreadable: the last rows state
    // the member, so they are judged on what it says.
    //
    // (case, the `revision` member of the request or `None` for a request
    // carrying none, the expected code, the expected sentence — as the call that
    // REGISTERS a revision states it, and as every other call taking one states
    // it, which differ only where CodeDeploy words the refusal as what the call
    // was going to do with the revision)
    type RevisionRefusalCase = (&'static str, Option<Value>, &'static str, Sentences);
    let cases: &[RevisionRefusalCase] = &[
        (
            "no revision at all",
            None,
            "RevisionRequiredException",
            (
                "RevisionLocation must be specified",
                "RevisionLocation must be specified",
            ),
        ),
        (
            "a revision stating nothing",
            Some(json!({})),
            "RevisionRequiredException",
            (
                "Revision location type must be specified",
                "Revision location type must be specified",
            ),
        ),
        (
            "an S3 revision carrying no s3Location",
            Some(json!({"revisionType": "S3"})),
            "RevisionRequiredException",
            ("S3Location must be specified", "S3Location must be specified"),
        ),
        (
            "a GitHub revision carrying no gitHubLocation",
            Some(json!({"revisionType": "GitHub"})),
            "RevisionRequiredException",
            (
                "GitHubLocation must be specified",
                "GitHubLocation must be specified",
            ),
        ),
        (
            "a String revision carrying no string",
            Some(json!({"revisionType": "String"})),
            "RevisionRequiredException",
            ("String must be specified", "String must be specified"),
        ),
        (
            "an AppSpecContent revision carrying no appSpecContent",
            Some(json!({"revisionType": "AppSpecContent"})),
            "RevisionRequiredException",
            (
                "AppSpecContent must be specified",
                "AppSpecContent must be specified",
            ),
        ),
        (
            "an S3 revision carrying only the location another type names",
            Some(json!({
                "revisionType": "S3",
                "appSpecContent": {"content": "version: 0.0\n"},
            })),
            "RevisionRequiredException",
            ("S3Location must be specified", "S3Location must be specified"),
        ),
        (
            "an s3Location that addresses no object",
            Some(json!({"revisionType": "S3", "s3Location": {"bucket": "artifacts"}})),
            "InvalidRevisionException",
            (
                "Bucket, Key and BundleType must be specified",
                "Bucket, Key and BundleType must be specified",
            ),
        ),
        (
            // The one row whose sentence depends on the call: CodeDeploy words
            // this refusal as what the call was going to do with the revision,
            // and only the call that REGISTERS one was registering.
            "an appSpecContent stating neither its content nor its digest",
            Some(json!({"revisionType": "AppSpecContent", "appSpecContent": {}})),
            "InvalidRevisionException",
            (
                "Content can not be empty when registering new revision",
                "Content and Sha256 value of the string can't both be empty",
            ),
        ),
    ];

    for (case, revision, expected_code, expected_message) in cases {
        // And along the operation that reads the revision: the one that deploys
        // it, the one that registers it, and the two that read one back. Every
        // one of them models both classes, so none may answer another's.
        let mut requests: Vec<(&str, Value)> = Vec::new();
        let mut create = json!({"applicationName": application, "deploymentGroupName": group});
        let mut register = json!({"applicationName": application});
        let mut read = json!({"applicationName": application});
        if let Some(revision) = revision {
            create["revision"] = revision.clone();
            register["revision"] = revision.clone();
            read["revision"] = revision.clone();
            requests.push((
                "BatchGetApplicationRevisions",
                json!({"applicationName": application, "revisions": [revision.clone()]}),
            ));
        }
        requests.push(("CreateDeployment", create));
        requests.push(("RegisterApplicationRevision", register));
        requests.push(("GetApplicationRevision", read));

        for (operation, request) in requests {
            let (code, message) = refused(&emulator, case, operation, request).await;
            assert_eq!(
                code, *expected_code,
                "case {case:?} on {operation}: expected {expected_code}, got {code} with \
                 {message:?}"
            );
            // The call that REGISTERS the revision states the refusal as the
            // registering it was going to do; every other call that takes a
            // revision states the revision's own fault.
            let expected = match operation {
                "RegisterApplicationRevision" => expected_message.0,
                _ => expected_message.1,
            };
            assert_eq!(
                message, expected,
                "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // Nothing was registered by any of those refusals: a revision the service
    // never read is a revision it never recorded.
    let listed = emulator
        .ok(
            "ListApplicationRevisions",
            json!({"applicationName": application}),
        )
        .await;
    assert!(
        listed["revisions"]
            .as_array()
            .is_none_or(Vec::is_empty),
        "case the refused revisions: expected none of them registered, got {listed:?}"
    );
}

// ---------------------------------------------------------------------------
// A well-formed target id the deployment does not hold is not a malformed one
// ---------------------------------------------------------------------------

/// RULE: a `targetId` inside the FORM its deployment's compute platform reports
/// targets under is answered for what it NAMES — the deployment holds a target
/// under it or it does not — and only a value outside that form is refused as
/// malformed: outside the SHAPE the form takes it is the platform's own
/// shape refusal, and inside the shape with a half that is no resource name it
/// is the one format refusal. A Lambda target is reported under its function and
/// the alias traffic shifts on.
#[tokio::test]
async fn a_well_formed_target_id_of_no_target_is_the_lookup_refusal_not_the_format_one() {
    let emulator = Emulator::new();
    group_with(&emulator, "lambda-form-app", "Lambda", &json!({})).await;
    let lambda = deploy(&emulator, "lambda-form-app").await;
    group_with(&emulator, "server-form-app", "Server", &json!({})).await;
    let server = deploy(&emulator, "server-form-app").await;
    // Both deployments are read once the clock has nothing left to owe them, so a
    // batch over them is answered for the ids it names rather than for a
    // deployment that has not started.
    terminal_deployment(&emulator, &lambda, "lambda target forms").await;
    terminal_deployment(&emulator, &server, "server target forms").await;

    // The ARN a refusal names a Lambda target by: the function the id names,
    // alias-qualified when the id is, in the emulator's account and the region
    // an unsigned request defaults to.
    let lambda_arn = |target_id: &str| {
        format!(
            "arn:aws:lambda:us-east-1:{}:function:{target_id}",
            engine::emulator_account_id()
        )
    };
    let too_long = "f".repeat(101);
    // The longest name each part may carry, which is the bound every CodeDeploy
    // resource name is constrained by in the model
    // (`smithy_query(query="shape",shape="ApplicationName")`: `@length(max:
    // 100)`), and one character past it.
    let at_the_bound = format!("{}:{}", "f".repeat(100), "a".repeat(100));
    let function_past_the_bound = format!("{too_long}:live");

    // Rows differ along the platform the id is read against (so along the form),
    // along whether the id has the SHAPE that form takes, and along HOW an id
    // departs from the form: a part outside the resource-name character set, a
    // part past the name bound, an empty part, and one qualifier too many.
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            // The id has the shape a Lambda target is named by, so it is
            // answered for what it names.
            "a Lambda function name qualified by an alias",
            &lambda,
            "orderProcessor:live",
            "DeploymentTargetDoesNotExistException",
        ),
        (
            "a qualified id whose parts carry the punctuation a resource name admits",
            &lambda,
            "order_processor-1:blue.green",
            "DeploymentTargetDoesNotExistException",
        ),
        (
            "a qualified id at the name bound in both parts",
            &lambda,
            &at_the_bound,
            "DeploymentTargetDoesNotExistException",
        ),
        (
            // Outside the SHAPE: a Lambda target is the alias traffic moves on,
            // which a bare function name does not name.
            "a Lambda function name carrying no alias",
            &lambda,
            "orderProcessor",
            "InvalidInstanceNameException",
        ),
        (
            "a Lambda id qualified twice",
            &lambda,
            "orderProcessor:live:1",
            "InvalidInstanceNameException",
        ),
        (
            "a Lambda id naming no function",
            &lambda,
            ":live",
            "InvalidInstanceNameException",
        ),
        (
            "a Lambda id whose alias is empty",
            &lambda,
            "orderProcessor:",
            "InvalidInstanceNameException",
        ),
        (
            "a Lambda function name one character past the name bound, carrying no alias",
            &lambda,
            &too_long,
            "InvalidInstanceNameException",
        ),
        (
            // Inside the shape, with a half that is no resource name: the one
            // format refusal, not the shape one.
            "a Lambda function name carrying a character no resource name has",
            &lambda,
            "order processor:live",
            "InvalidDeploymentTargetIdException",
        ),
        (
            "a Lambda alias carrying a character no resource name has",
            &lambda,
            "orderProcessor:live/1",
            "InvalidDeploymentTargetIdException",
        ),
        (
            "a Lambda function one character past the name bound, qualified by an alias",
            &lambda,
            &function_past_the_bound,
            "InvalidDeploymentTargetIdException",
        ),
        (
            // The form is PER PLATFORM: an EC2/on-premises target is reported
            // under a single instance name, so a qualified id is outside it.
            "a qualified id, where a single name is the form",
            &server,
            "host-a:live",
            "InvalidDeploymentTargetIdException",
        ),
        (
            "an instance name no target of this deployment carries",
            &server,
            "host-z",
            "DeploymentTargetDoesNotExistException",
        ),
    ];

    for (case, deployment, target_id, expected_code) in cases {
        // The single-target reader answers for what the id NAMES, so every row is
        // a refusal for it.
        let (code, message) = refused(
            &emulator,
            case,
            "GetDeploymentTarget",
            json!({"deploymentId": deployment, "targetId": target_id}),
        )
        .await;
        assert_eq!(
            code, *expected_code,
            "case {case:?} on GetDeploymentTarget: expected {expected_code}, got {code} with \
             {message:?}"
        );
        // A lookup miss identifies the target by its ARN and names the deployment
        // it is not part of; a format refusal quotes the id.
        if *expected_code == "DeploymentTargetDoesNotExistException" && *deployment == lambda {
            let expected = format!(
                "The target {} is not part of deployment {deployment}",
                lambda_arn(target_id)
            );
            assert_eq!(
                message, expected,
                "case {case:?} on GetDeploymentTarget: expected {expected:?}, got {message:?}"
            );
        }

        // The batch reader answers the targets the deployment holds under the ids
        // it was given: a value outside the platform's FORM names no target
        // anywhere, so it is refused as malformed there too — with the one format
        // refusal THAT reader models, `InvalidInstanceNameException` being an
        // error only the single-target reader declares — while an id that is
        // simply no target of this deployment is left out of the answer, except
        // where it names a HOST, which that reader resolves for itself.
        let batch = json!({"deploymentId": deployment, "targetIds": [target_id]});
        if *expected_code != "DeploymentTargetDoesNotExistException" {
            let (code, message) =
                refused(&emulator, case, "BatchGetDeploymentTargets", batch).await;
            assert_eq!(
                code, "InvalidDeploymentTargetIdException",
                "case {case:?} on BatchGetDeploymentTargets: expected the format refusal that \
                 reader models, got {code} with {message:?}"
            );
        } else if *deployment == server {
            // `host-z` is a host nothing registered, which is what the batch
            // reader's `InstanceDoesNotExistException` says.
            let (code, message) =
                refused(&emulator, case, "BatchGetDeploymentTargets", batch).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "InstanceDoesNotExistException",
                    format!("The requested host does not exist. Host: {target_id}").as_str()
                ),
                "case {case:?} on BatchGetDeploymentTargets: expected the host not to exist, got \
                 {code} with {message:?}"
            );
        } else {
            let answered = emulator.ok("BatchGetDeploymentTargets", batch).await;
            assert_eq!(
                answered["deploymentTargets"],
                json!([]),
                "case {case:?} on BatchGetDeploymentTargets: expected no target to be answered, \
                 got {answered:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Mutually exclusive filters are a fault of the input
// ---------------------------------------------------------------------------

/// RULE: `ListDeployments` refuses an `externalId` named beside BOTH halves of
/// the application/group pair with `InvalidInputException`, judged from the
/// request alone and before any resource it names is resolved — so the
/// combination is reported whether or not those resources exist, and either
/// filter on its own is still served.
#[tokio::test]
async fn an_external_id_beside_the_whole_filter_pair_is_refused_on_the_input() {
    let emulator = Emulator::new();
    let application = "external-id-pairs";
    let group = seeded_group(&emulator, application, "Server").await;
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": s3_revision("my-bucket", "app.zip"),
            }),
        )
        .await;

    // The sentence AWS words this refusal with: fixed text naming the three
    // members, with nothing of the request in it.
    let sentence =
        "External Id can not be specified with application name and deployment group name \
         together.";
    // Rows differ along whether the resources the request names exist, and along
    // the external id's own form — the check is about the COMBINATION, not about
    // what any of the three values is.
    let refused_rows: &[(&str, Value)] = &[
        (
            "every resource exists",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "externalId": "arn:aws:cloudformation:us-east-1:123456789012:stack/app/1",
            }),
        ),
        (
            "an application the account does not hold",
            json!({
                "applicationName": "no-such-application",
                "deploymentGroupName": group,
                "externalId": "x",
            }),
        ),
        (
            "a group the application does not hold",
            json!({
                "applicationName": application,
                "deploymentGroupName": "no-such-group",
                "externalId": "x",
            }),
        ),
    ];
    for (case, request) in refused_rows {
        let (code, message) = refused(&emulator, case, "ListDeployments", request.clone()).await;
        assert_eq!(
            code, "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {code} with {message:?}"
        );
        assert_eq!(
            message, sentence,
            "case {case:?}: expected {sentence:?}, got {message:?}"
        );
    }

    // And each filter ON ITS OWN is still served: the external id alone selects
    // across the account (no deployment of this account was created by an
    // external resource, so it selects none), and the pair alone selects the
    // deployments of that group.
    let served: &[(&str, Value, usize)] = &[
        (
            "the external id alone",
            json!({"externalId": "arn:aws:cloudformation:us-east-1:123456789012:stack/app/1"}),
            0,
        ),
        (
            "the pair alone",
            json!({"applicationName": application, "deploymentGroupName": group}),
            1,
        ),
    ];
    for (case, request, expected) in served {
        let body = emulator.ok("ListDeployments", request.clone()).await;
        let listed = body["deployments"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            listed.len(),
            *expected,
            "case {case:?}: expected {expected} deployment(s), got {body:?}"
        );
    }
}
