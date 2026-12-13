// SPDX-License-Identifier: CC0-1.0

//! WHICH refusals of this service carry the value they refused, driven end-to-end over the
//! same `MultiServiceRouter` the emulator boots.
//!
//! The rule under test: **whether a constraint clause quotes the value a member held is a
//! property of the SHAPE reached at that member, not of the member's name, the operation,
//! the constraint class or the binding that carried it.** This service states the refusals
//! of its advanced-prompt-optimization job identifier, its automated-reasoning policy
//! test-case id, its build-result asset id, its marketplace model source and the page size
//! of its listings by the member's position alone —
//! `N validation error detected: Value at '<member>' failed to satisfy constraint:
//! <the modelled requirement>` — and keeps the value for the other identifier shapes it
//! reaches the same way (`src/service/validation.rs`, rule 2). The model declares those
//! shapes exactly as it declares the ones that quote — a pattern-constrained string in a
//! `@httpLabel`, a `@range`-constrained integer in a `@httpQuery` — so the catalogue is
//! recorded service metadata, and these rows are what
//! pins both sides of it. The build workflow's two labels are in the same catalogue and are
//! the rule of `tests/all/build_workflow_refusal_wording.rs`, which reaches the one ENUM in
//! it as well.
//!
//! The rows span what the rule generalises over rather than one request: the shape
//! (five of them, against two that keep their value), the member path reaching it
//! (`jobIdentifier`, `testCaseId`, `assetId`, `modelSourceEquals`, `maxResults`, the
//! `jobIdentifiers` collection whose ELEMENT is one of
//! those shapes), the CONSTRAINT CLASS that failed (a `@pattern`, a `@length`, a `@range`
//! bound), the binding that carried it (a URI label, a query parameter, a body list),
//! the operation and method (GET, POST and a body POST over ten
//! operations), and the FORM of the value refused (a full resource ARN, a bare identifier,
//! the wrong case, the wrong length, a number past either bound, several list elements at
//! once).
//!
//! [`a_shape_outside_the_catalogue_keeps_the_value_it_refused`] is the contrast: another
//! label-bound identifier shape and a query-bound enum, in NEITHER catalogue, still
//! quote what they refused by their member's binding — so what these rows pin is the shape
//! and not a sentence that quotes nothing anywhere. And
//! [`a_quoted_shape_is_quoted_wherever_the_model_reaches_it`] is the other side of the same
//! metadata: the evaluation-job identifier is a shape this service QUOTES, so it is quoted
//! both in the URI label the model binds it to and as the element of the body collection its
//! batch delete takes — where the binding alone would have stated the position only. The two
//! shapes meet at one member NAME and one binding, which is what makes the decision the
//! shape's.
//!
//! Every expectation is derived from the model, cited per row
//! (`smithy_query(query="operation")` / `query="shape"`), never from a recorded response
//! body; the expressions are the constants `tests/all/validation_message_wording.rs` reads
//! off the model, not a second copy of them. The requests go through `crate::support` — the
//! ONE harness every suite in this crate drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator};
use crate::validation_message_wording::{
    apo_element_set, evaluation_element_set, pattern_requirement, APO_JOB_IDENTIFIER,
    EVALUATION_JOB_IDENTIFIER, TEST_CASE_ID,
};

/// `AutomatedReasoningPolicyBuildResultAssetId`'s `@pattern`, unanchored (`query="shape"`,
/// shape `AutomatedReasoningPolicyBuildResultAssetId`: `@pattern ^[0-9a-fA-F\-]+$`,
/// `@length(max: 36)`) — reached as the `assetId` QUERY parameter of a build workflow's
/// result-asset read.
const BUILD_RESULT_ASSET_ID: &str = r"[0-9a-fA-F\-]+";

/// The `@length` maximum the same shape declares.
const BUILD_RESULT_ASSET_ID_MAX_LENGTH: usize = 36;

/// `ModelSourceIdentifier`'s `@pattern` as a requirement QUOTES it: the model leaves the
/// expression unanchored (`query="shape"`, shape `ModelSourceIdentifier`), so the whole value
/// must match it between the unconstrained runs its partial match admits.
const MODEL_SOURCE_IDENTIFIER: &str =
    r".*arn:aws:sagemaker:.*:hub-content/SageMakerPublicHub/Model/.*";

/// One value `AutomatedReasoningPolicyBuildResultAssetType` declares (`query="shape"`), for
/// the rows whose subject is another member of that operation: `assetType` is `@required`, so
/// a request that omitted it would state a second clause.
const ASSET_TYPE: &str = "BUILD_LOG";

/// `GuardrailIdentifier`'s `@pattern`, unanchored (`query="shape"`, shape
/// `GuardrailIdentifier`) — a shape OUTSIDE the catalogue, reached as a `@httpLabel` exactly
/// as the catalogued ones are.
const GUARDRAIL_IDENTIFIER: &str =
    r"(([a-z0-9]+)|(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:guardrail/[a-z0-9]+))";

/// A well-formed `AutomatedReasoningPolicyArn` for the rows whose subject is another label:
/// the policy need not exist, since the constraint walk refuses the request before any
/// handler reads state (`query="shape"`, shape `AutomatedReasoningPolicyArn`).
const POLICY_ARN: &str =
    "arn:aws:bedrock:us-west-2:000000000000:automated-reasoning-policy/abcdef123456";

/// A well-formed `AutomatedReasoningPolicyBuildWorkflowId`, for the same reason
/// (`query="shape"`: `@pattern`
/// `^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$`).
const BUILD_WORKFLOW_ID: &str = "abcdef12-3456-4789-8abc-abcdef123456";

/// One row: a request breaking exactly one constraint of one member, and the requirement
/// its clause must state.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The member path the clause is reported at.
    member: &'static str,
    /// The text the request carried there.
    carried: String,
    /// The requirement the clause must state.
    requirement: String,
}

/// The whole message a row of the catalogued shapes must be refused with: AWS's
/// one-violation envelope over the member's position and the requirement, with no value.
fn position_only(row: &Row) -> String {
    format!(
        "1 validation error detected: Value at '{}' failed to satisfy constraint: {}",
        row.member, row.requirement
    )
}

/// The whole message a row outside the catalogue must be refused with: the same envelope
/// with the value it refused.
fn with_value(row: &Row) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
        row.carried, row.member, row.requirement
    )
}

/// `GET /advanced-prompt-optimization-jobs/{jobIdentifier}`, as the model binds it.
fn get_job_path(identifier: &str) -> String {
    format!("/advanced-prompt-optimization-jobs/{}", label(identifier))
}

/// The requirement a collection clause states around `element_set`: the element shape's
/// whole constraint set, nested once (`tests/all/validation_message_wording.rs` is the rule
/// for the sets themselves).
fn collection_requirement(element_set: String) -> String {
    format!("Member must satisfy constraint: [{element_set}]")
}

/// The rows reaching a shape this service states by position alone: five shapes, six
/// member paths, ten operations, three constraint classes and five forms of a refused value.
fn catalogued_rows() -> Vec<Row> {
    let apo_requirement = pattern_requirement(APO_JOB_IDENTIFIER);
    let test_case_requirement = pattern_requirement(TEST_CASE_ID);
    vec![
        Row {
            // `query="operation"`, `GetAdvancedPromptOptimizationJob`: `jobIdentifier` is a
            // `@httpLabel` over `AdvancedPromptOptimizationJobIdentifier`. A full job ARN
            // whose resource id is not twelve characters of `[a-z0-9]`.
            case: "GetAdvancedPromptOptimizationJob with a job ARN outside its pattern",
            method: "GET",
            path: get_job_path(
                "arn:aws:bedrock:us-west-2:000000000000:advanced-prompt-optimization-job/not-an-id",
            ),
            body: None,
            member: "jobIdentifier",
            carried:
                "arn:aws:bedrock:us-west-2:000000000000:advanced-prompt-optimization-job/not-an-id"
                    .to_string(),
            requirement: apo_requirement.clone(),
        },
        Row {
            // The same member, a BARE identifier of the wrong case: the pattern admits the
            // id without the ARN prefix, so the form refused here is another one.
            case: "GetAdvancedPromptOptimizationJob with a bare identifier in upper case",
            method: "GET",
            path: get_job_path("ABCDEF123456"),
            body: None,
            member: "jobIdentifier",
            carried: "ABCDEF123456".to_string(),
            requirement: apo_requirement.clone(),
        },
        Row {
            // The same member on ANOTHER operation, reached by POST
            // (`query="operation"`, `StopAdvancedPromptOptimizationJob`:
            // POST /advanced-prompt-optimization-jobs/{jobIdentifier}/stop).
            case: "StopAdvancedPromptOptimizationJob with a bare identifier of the wrong \
                   length",
            method: "POST",
            path: format!(
                "/advanced-prompt-optimization-jobs/{}/stop",
                label("abc123")
            ),
            body: None,
            member: "jobIdentifier",
            carried: "abc123".to_string(),
            requirement: apo_requirement,
        },
        Row {
            // `query="operation"`, `GetAutomatedReasoningPolicyTestCase`: `testCaseId` is a
            // `@httpLabel` over `AutomatedReasoningPolicyTestCaseId`. Twelve characters, so
            // `@length(max: 12)` holds and only the character class is broken.
            case: "GetAutomatedReasoningPolicyTestCase with a lower-case test-case id",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/test-cases/{}",
                label(POLICY_ARN),
                label("aaaaaaaaaaaa")
            ),
            body: None,
            member: "testCaseId",
            carried: "aaaaaaaaaaaa".to_string(),
            requirement: test_case_requirement.clone(),
        },
        Row {
            // The same shape on another operation, reached through a DEEPER URI space
            // (`query="operation"`, `GetAutomatedReasoningPolicyTestResult`: three labels,
            // the other two well formed here so the test-case id is the only fault).
            case: "GetAutomatedReasoningPolicyTestResult with a test-case id carrying a \
                   separator",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/build-workflows/{}/test-cases/{}/test-results",
                label(POLICY_ARN),
                label(BUILD_WORKFLOW_ID),
                label("ABCDEF-23456")
            ),
            body: None,
            member: "testCaseId",
            carried: "ABCDEF-23456".to_string(),
            requirement: test_case_requirement,
        },
        Row {
            // `query="operation"`, `BatchDeleteAdvancedPromptOptimizationJob`:
            // `jobIdentifiers` is a required BODY list whose ELEMENT is the catalogued
            // shape, so the clause is reported at the collection with the element shape's
            // whole constraint set and quotes nothing.
            case: "BatchDeleteAdvancedPromptOptimizationJob with one offending identifier",
            method: "POST",
            path: "/advanced-prompt-optimization-job/batch-delete".to_string(),
            body: Some(json!({
                "jobIdentifiers": [
                    "arn:aws:bedrock:us-west-2:000000000000:advanced-prompt-optimization-job/NOPE",
                ],
            })),
            member: "jobIdentifiers",
            carried: "arn:aws:bedrock:us-west-2:000000000000:advanced-prompt-optimization-job/NOPE"
                .to_string(),
            requirement: collection_requirement(apo_element_set()),
        },
        Row {
            // The same collection with SEVERAL offending elements: the clause is one, and
            // no element of the list reaches the sentence.
            case: "BatchDeleteAdvancedPromptOptimizationJob with three offending identifiers",
            method: "POST",
            path: "/advanced-prompt-optimization-job/batch-delete".to_string(),
            body: Some(json!({
                "jobIdentifiers": ["Uppercase123", "short", "dashes-in-here"],
            })),
            member: "jobIdentifiers",
            carried: "dashes-in-here".to_string(),
            requirement: collection_requirement(apo_element_set()),
        },
        Row {
            // `query="operation"`, `GetAutomatedReasoningPolicyBuildWorkflowResultAssets`:
            // `assetId` is a `@httpQuery` parameter over
            // `AutomatedReasoningPolicyBuildResultAssetId` — a catalogued shape the model
            // reaches in a URI TOKEN, where the binding alone would quote it. Here its
            // `@length` maximum is what the request breaks.
            case: "GetAutomatedReasoningPolicyBuildWorkflowResultAssets with an assetId one \
                   character past its maximum length",
            method: "GET",
            path: result_assets_path(&"a".repeat(BUILD_RESULT_ASSET_ID_MAX_LENGTH + 1)),
            body: None,
            member: "assetId",
            carried: "a".repeat(BUILD_RESULT_ASSET_ID_MAX_LENGTH + 1),
            requirement: format!(
                "Member must have length less than or equal to \
                 {BUILD_RESULT_ASSET_ID_MAX_LENGTH}"
            ),
        },
        Row {
            // The same member and shape, this time breaking its `@pattern` instead: the
            // subject is the shape's, so the constraint class does not decide it.
            case: "GetAutomatedReasoningPolicyBuildWorkflowResultAssets with an assetId \
                   outside its character class",
            method: "GET",
            path: result_assets_path("zzzzzzzzzzzz"),
            body: None,
            member: "assetId",
            carried: "zzzzzzzzzzzz".to_string(),
            requirement: pattern_requirement(BUILD_RESULT_ASSET_ID),
        },
        Row {
            // `query="operation"`, `ListMarketplaceModelEndpoints`: `modelSourceEquals` is a
            // `@httpQuery` parameter (`modelSourceIdentifier`) over `ModelSourceIdentifier`.
            case: "ListMarketplaceModelEndpoints with a modelSourceEquals that is no \
                   SageMaker hub content ARN",
            method: "GET",
            path: format!(
                "/marketplace-model/endpoints?modelSourceIdentifier={}",
                label("arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0")
            ),
            body: None,
            member: "modelSourceEquals",
            carried: "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0"
                .to_string(),
            requirement: pattern_requirement(MODEL_SOURCE_IDENTIFIER),
        },
        Row {
            // The SAME shape reached as a required BODY member of another operation
            // (`query="operation"`, `RegisterMarketplaceModelEndpoint`): one shape, two
            // bindings, one sentence.
            case: "RegisterMarketplaceModelEndpoint with a modelSourceIdentifier that is no \
                   SageMaker hub content ARN",
            method: "POST",
            path: format!(
                "/marketplace-model/endpoints/{}/registration",
                label("arn:aws:sagemaker:us-west-2:000000000000:endpoint/an-endpoint")
            ),
            body: Some(json!({ "modelSourceIdentifier": "not-an-arn-at-all" })),
            member: "modelSourceIdentifier",
            carried: "not-an-arn-at-all".to_string(),
            requirement: pattern_requirement(MODEL_SOURCE_IDENTIFIER),
        },
        Row {
            // `query="operation"`, `ListAdvancedPromptOptimizationJobs`: `maxResults` is a
            // `@httpQuery` parameter over `MaxResults` `@range(min: 1, max: 1000)` — a
            // catalogued NUMERIC shape, named by the bounds it declares rather than by a
            // `@pattern` it has none of, and reached in a URI token.
            case: "ListAdvancedPromptOptimizationJobs with maxResults one past its maximum",
            method: "GET",
            path: "/advanced-prompt-optimization-jobs?maxResults=1001".to_string(),
            body: None,
            member: "maxResults",
            carried: "1001".to_string(),
            requirement: "Member must have value less than or equal to 1000".to_string(),
        },
        Row {
            // The same shape on ANOTHER operation and past the OTHER bound.
            case: "ListGuardrails with maxResults below its minimum",
            method: "GET",
            path: "/guardrails?maxResults=0".to_string(),
            body: None,
            member: "maxResults",
            carried: "0".to_string(),
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
    ]
}

/// `GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/result-assets`
/// with the `assetId` the row names, and every other member well formed so the asset id is
/// the only thing the request breaks (`query="operation"`,
/// `GetAutomatedReasoningPolicyBuildWorkflowResultAssets`).
fn result_assets_path(asset_id: &str) -> String {
    format!(
        "/automated-reasoning-policies/{}/build-workflows/{BUILD_WORKFLOW_ID}/result-assets\
         ?assetType={ASSET_TYPE}&assetId={asset_id}",
        label(POLICY_ARN)
    )
}

/// A clause about one of the shapes this service states by position alone names the member
/// and the modelled requirement — and nothing of what the request carried there.
#[tokio::test]
async fn a_catalogued_shape_states_the_members_position_and_quotes_no_value() {
    let emulator: Emulator = emulator();
    for row in catalogued_rows() {
        let case = row.case;
        let reply = emulator.call(row.method, &row.path, row.body.clone()).await;
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = position_only(&row);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // The invariant the whole-message assertion rests on, stated on its own so a
        // failure names it.
        assert!(
            !stated.contains(&row.carried) && !stated.contains("Value '"),
            "case {case:?}: the value the request carried at {:?} must not reach the \
             sentence, got {stated:?}",
            row.member
        );
    }
}

/// The contrast: a shape in NEITHER catalogue keeps the value it refused, so the subject
/// follows the SHAPE and not the member name, the constraint class or a blanket rule — the
/// rows reach another label-bound identifier shape and a query-bound enum, over two
/// constraint classes, and their subject is the one the member's BINDING decides.
#[tokio::test]
async fn a_shape_outside_the_catalogue_keeps_the_value_it_refused() {
    let emulator: Emulator = emulator();
    let rows = vec![
        Row {
            // Another identifier shape in a `@httpLabel` (`query="operation"`,
            // `GetGuardrail`): declared the way the catalogued ones are, and quoted.
            case: "GetGuardrail guardrailIdentifier: another label-bound identifier shape",
            method: "GET",
            path: "/guardrails/Not_An_Id".to_string(),
            body: None,
            member: "guardrailIdentifier",
            carried: "Not_An_Id".to_string(),
            requirement: pattern_requirement(GUARDRAIL_IDENTIFIER),
        },
        Row {
            // A query-bound ENUM in no catalogue (`query="operation"`, `ListCustomModels`:
            // `modelStatus` over the enum `ModelStatus`, `query="shape"`): another
            // constraint class on a member that keeps its value.
            case: "ListCustomModels modelStatus outside ModelStatus",
            method: "GET",
            path: "/custom-models?modelStatus=not-a-real-status".to_string(),
            body: None,
            member: "modelStatus",
            carried: "not-a-real-status".to_string(),
            requirement: "Member must satisfy enum value set: [Active, Creating, Failed]"
                .to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let reply = emulator.call(row.method, &row.path, row.body.clone()).await;
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = with_value(&row);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// The requirement a `jobIdentifiers` element violation of the evaluation job's batch delete
/// states: that element shape's whole constraint set, nested in the collection clause.
fn evaluation_identifiers_requirement() -> String {
    collection_requirement(evaluation_element_set())
}

/// The other side of the same recorded metadata: a shape this service QUOTES is quoted
/// wherever the model reaches it — in the URI label it binds the identifier to, and as the
/// ELEMENT of the BODY collection its batch delete takes, where a member's binding alone
/// would have stated the position only.
///
/// The rows reach ONE shape over two member paths (`jobIdentifier`, `jobIdentifiers`), two
/// bindings (a `@httpLabel`, a body list), three operations and two methods, and two forms
/// of refused value (a bare identifier that is no ARN, an identifier of the right length in
/// the wrong case) — and the collection rows quote the whole list the request carried, the
/// valid element included. The member NAME and the binding are the ones
/// [`a_catalogued_shape_states_the_members_position_and_quotes_no_value`] reaches for the
/// position-alone shapes, so what separates the two sentences is the shape alone.
#[tokio::test]
async fn a_quoted_shape_is_quoted_wherever_the_model_reaches_it() {
    let emulator: Emulator = emulator();
    let well_formed = "arn:aws:bedrock:us-west-2:000000000000:evaluation-job/abc123def456";
    let rows = vec![
        Row {
            // `query="operation"`, `GetEvaluationJob`: the shape in a `@httpLabel`.
            case: "GetEvaluationJob with an identifier that is no ARN",
            method: "GET",
            path: format!("/evaluation-jobs/{}", label("not-a-job-identifier")),
            body: None,
            member: "jobIdentifier",
            carried: "not-a-job-identifier".to_string(),
            requirement: pattern_requirement(EVALUATION_JOB_IDENTIFIER),
        },
        Row {
            // The same shape in another label, on another operation and method
            // (`query="operation"`, `StopEvaluationJob`:
            // POST /evaluation-job/{jobIdentifier}/stop).
            case: "StopEvaluationJob with an identifier of the right length in upper case",
            method: "POST",
            path: format!("/evaluation-job/{}/stop", label("ABC123DEF456")),
            body: None,
            member: "jobIdentifier",
            carried: "ABC123DEF456".to_string(),
            requirement: pattern_requirement(EVALUATION_JOB_IDENTIFIER),
        },
        Row {
            // `query="operation"`, `BatchDeleteEvaluationJob`: the same shape as the ELEMENT
            // of a required BODY list, so the clause is reported at the collection with the
            // element shape's whole constraint set — and quotes the list the member held.
            case: "BatchDeleteEvaluationJob with one offending identifier",
            method: "POST",
            path: "/evaluation-jobs/batch-delete".to_string(),
            body: Some(json!({ "jobIdentifiers": ["not-a-job-identifier"] })),
            member: "jobIdentifiers",
            carried: "[not-a-job-identifier]".to_string(),
            requirement: evaluation_identifiers_requirement(),
        },
        Row {
            // The same collection, one valid element beside the offending one: the value
            // quoted is the member's, so the valid element is in it too.
            case: "BatchDeleteEvaluationJob with one valid and one offending identifier",
            method: "POST",
            path: "/evaluation-jobs/batch-delete".to_string(),
            body: Some(json!({ "jobIdentifiers": [well_formed, "NOT-AN-ID"] })),
            member: "jobIdentifiers",
            carried: format!("[{well_formed}, NOT-AN-ID]"),
            requirement: evaluation_identifiers_requirement(),
        },
    ];

    for row in rows {
        let case = row.case;
        let reply = emulator.call(row.method, &row.path, row.body.clone()).await;
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = with_value(&row);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}
