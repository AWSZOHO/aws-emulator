// SPDX-License-Identifier: CC0-1.0

//! What a RUN of an Automated Reasoning policy test reports, end to end over the same
//! `MultiServiceRouter` the emulator boots: `CreateAutomatedReasoningPolicyTestCase` stores
//! the content to validate and the result it expects,
//! `StartAutomatedReasoningPolicyTestWorkflow` runs it and
//! `GetAutomatedReasoningPolicyTestResult` reports what the run reached.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **A completed run reports an OUTCOME, and an unfinished one reports none**:
//!    `testFindings`, `aggregatedTestFindingsResult` and `testRunResult` are all reported
//!    once the run's `testRunStatus` is `COMPLETED`
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestResult")`), and none of
//!    them while it is still scheduled.
//! 2. **The finding is the one the model defines for content nothing translated**: this
//!    emulator runs no model, so it translates none of the prose a test carries and reports
//!    `noTranslations` — "some or all of the input prompt wasn't translated into logic"
//!    (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`) — aggregating to
//!    `NO_TRANSLATION`. One checked content is one finding, whatever the content and whatever
//!    the policy's own logic says.
//! 3. **`testRunResult` is the run's result held against the test's expected one**: PASSED
//!    exactly where `expectedAggregatedFindingsResult` is the result the run reached, FAILED
//!    everywhere else — asserted over EVERY value `AutomatedReasoningCheckResult` admits, so
//!    the verdict is a comparison with stored state rather than a constant.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with. Nothing here waits on the wall clock: the run's completion is
//! POLLED for.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// How long a poll for a run's completion may go on before the test gives up — generously
/// longer than the span the emulator owes a scheduled run, so a loaded host decides nothing.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(30);

/// How long between two polls for that completion.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a run a test workflow has just scheduled carries
/// (`AutomatedReasoningPolicyTestRunStatus$SCHEDULED`).
const SCHEDULED: &str = "SCHEDULED";

/// The terminal status the clock owes a scheduled run
/// (`AutomatedReasoningPolicyTestRunStatus$COMPLETED`).
const COMPLETED: &str = "COMPLETED";

/// Every `AutomatedReasoningCheckResult` the model admits, which is what a test's
/// `expectedAggregatedFindingsResult` is drawn from
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckResult")`).
const CHECK_RESULTS: [&str; 7] = [
    "VALID",
    "INVALID",
    "SATISFIABLE",
    "IMPOSSIBLE",
    "TRANSLATION_AMBIGUOUS",
    "TOO_COMPLEX",
    "NO_TRANSLATION",
];

/// The member of `AutomatedReasoningCheckFinding` a run of this emulator reaches, and the
/// result it aggregates to.
const NO_TRANSLATIONS: &str = "noTranslations";
const NO_TRANSLATION: &str = "NO_TRANSLATION";

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a
/// `blob` (`@length(1, 5000000)`), carried base64-encoded — this is `policy rules`.
const DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// How far a build workflow must be aged to be past the completion its start armed, which is
/// the one state a test workflow may run against.
const PAST_THE_BUILD: Duration = Duration::from_secs(20);

/// The policy logic the rows are run against: a numeric concept, a boolean one and one of a
/// custom type, with one rule over each of the first two — so a row's outcome is reported
/// for a policy that HAS logic, not only for one that has none.
fn policy_definition() -> Value {
    json!({
        "version": "1",
        "types": [{
            "name": "Room grade",
            "description": "the grade of room a booking is for",
            "values": [
                { "value": "standard", "description": "the usual room" },
                { "value": "suite", "description": "the large room" },
            ],
        }],
        "variables": [
            {
                "name": "nightsBooked",
                "type": "int",
                "description": "how many nights the booking covers",
            },
            {
                "name": "breakfastIncluded",
                "type": "bool",
                "description": "whether the booking includes breakfast",
            },
            {
                "name": "roomGrade",
                "type": "Room grade",
                "description": "the grade of room the booking is for",
            },
        ],
        "rules": [
            {
                "id": "STAY00000001",
                "expression": "(=> (>= nightsBooked 7) breakfastIncluded)",
            },
            {
                "id": "STAY00000002",
                "expression": "(=> (= roomGrade suite) breakfastIncluded)",
            },
        ],
    })
}

/// `CreateAutomatedReasoningPolicy`, with the definition its tests are run against.
async fn policy(emu: &Emulator, name: &str, definition: Option<Value>) -> String {
    let mut body = json!({ "name": name });
    if let Some(definition) = definition {
        body["policyDefinition"] = definition;
    }
    let created = emu
        .call("POST", "/automated-reasoning-policies", Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `CreateAutomatedReasoningPolicyTestCase`: the content to validate, the prompt it answered
/// and the result the test expects.
async fn create_test_case(
    emu: &Emulator,
    policy_arn: &str,
    guard_content: &str,
    query_content: Option<&str>,
    expected: &str,
) -> String {
    let mut body = json!({
        "guardContent": guard_content,
        "expectedAggregatedFindingsResult": expected,
    });
    if let Some(query_content) = query_content {
        body["queryContent"] = json!(query_content);
    }
    let created = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/test-cases",
                label(policy_arn)
            ),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {guard_content:?}: CreateAutomatedReasoningPolicyTestCase must answer 200, got {} \
         {:?}",
        created.status, created.body
    );
    created.text("testCaseId")
}

/// A build workflow of `policy_arn` the clock has already completed — the one state a test
/// workflow may run against. Its instants are shifted rather than slept through.
async fn completed_build_workflow(emu: &Emulator, policy_arn: &str) -> String {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/INGEST_CONTENT/start",
                label(policy_arn)
            ),
            Some(json!({
                "workflowContent": {
                    "documents": [{
                        "document": DOCUMENT_BLOB,
                        "documentContentType": "txt",
                        "documentName": "stays.txt",
                    }],
                },
            })),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyBuildWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
    let id = started.text("buildWorkflowId");
    crate::support::age_build_workflow(emu, policy_arn, &id, PAST_THE_BUILD);
    id
}

/// `StartAutomatedReasoningPolicyTestWorkflow` over every test of the policy.
async fn run_every_test(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/\
                 test-workflows",
                label(policy_arn)
            ),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyTestWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
}

/// `GetAutomatedReasoningPolicyTestResult` for one run.
async fn get_test_result(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    test_case_id: &str,
) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/test-cases/\
             {test_case_id}/test-results",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// The `testResult` of a run, read back once the run has COMPLETED: polled for rather than
/// waited out, and checked on every poll for rule 1's other half — a run that has not
/// completed carries no outcome at all.
async fn completed_test_result(
    case: &str,
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    test_case_id: &str,
) -> Value {
    let deadline = Instant::now() + COMPLETION_DEADLINE;
    loop {
        let read = get_test_result(emu, policy_arn, build_workflow_id, test_case_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read must answer 200, got {} {:?}",
            read.status, read.body
        );
        let result = read.get("testResult");
        let status = result
            .get("testRunStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == COMPLETED {
            return result;
        }
        assert_eq!(
            status, SCHEDULED,
            "case {case:?}: a run is either scheduled or completed here, got {result:?}"
        );
        for member in ["testFindings", "testRunResult", "aggregatedTestFindingsResult"] {
            assert!(
                result.get(member).is_none(),
                "case {case:?}: a run that has not completed must report no {member}, got \
                 {result:?}"
            );
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run must reach {COMPLETED}, last read {result:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The one finding a result carries, as the `(member, body)` pair of the
/// `AutomatedReasoningCheckFinding` union it is
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`).
fn sole_finding(case: &str, result: &Value) -> (String, Value) {
    let findings = result
        .get("testFindings")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the result carries no testFindings: {result:?}"));
    assert_eq!(
        findings.len(),
        1,
        "case {case:?}: one checked content is one finding, got {findings:?}"
    );
    let finding = findings[0]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a finding is a union, got {:?}", findings[0]));
    assert_eq!(
        finding.len(),
        1,
        "case {case:?}: a union carries one member, got {finding:?}"
    );
    let (member, body) = finding
        .iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the finding is empty: {finding:?}"));
    (member.clone(), body.clone())
}

/// One row of rules 1 to 3: a content to validate, the prompt it answered, and the result the
/// test expects — spanning every value the result enum admits, both forms of the optional
/// prompt, and contents that do and do not speak of the policy's own concepts.
struct Row {
    case: &'static str,
    guard_content: &'static str,
    query_content: Option<&'static str>,
    expected: &'static str,
}

#[tokio::test]
async fn a_completed_run_reports_the_outcome_it_reached() {
    let rows: Vec<Row> = CHECK_RESULTS
        .iter()
        .enumerate()
        .map(|(index, expected)| Row {
            case: expected,
            // One content per row, differing in what it speaks of: the policy's numeric,
            // boolean and custom-type concepts, a denial of one, a content about nothing the
            // policy declares, and one that reads as the policy's own logic.
            guard_content: [
                "The stay covers 10 nights booked and breakfast is included.",
                "The stay covers 10 nights booked and breakfast is not included.",
                "The room grade is suite and breakfast is included.",
                "The stay covers 3 nights booked.",
                "The weather over the weekend was pleasant.",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                "Breakfast is included with every suite.",
            ][index],
            query_content: if index % 2 == 0 {
                Some("What does the booking include?")
            } else {
                None
            },
            expected,
        })
        .collect();

    let emu = emulator();
    let policy_arn = policy(&emu, "stay policy", Some(policy_definition())).await;
    let mut ids = Vec::new();
    for row in &rows {
        ids.push(
            create_test_case(
                &emu,
                &policy_arn,
                row.guard_content,
                row.query_content,
                row.expected,
            )
            .await,
        );
    }
    let build_workflow_id = completed_build_workflow(&emu, &policy_arn).await;
    run_every_test(&emu, &policy_arn, &build_workflow_id).await;

    for (row, test_case_id) in rows.iter().zip(&ids) {
        let case = row.case;
        let result =
            completed_test_result(case, &emu, &policy_arn, &build_workflow_id, test_case_id).await;

        let (member, body) = sole_finding(case, &result);
        assert_eq!(
            member, NO_TRANSLATIONS,
            "case {case:?}: an emulator that translates nothing reports the finding for \
             untranslated content, got {result:?}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: that finding carries no member of its own, got {body:?}"
        );
        assert_eq!(
            result
                .get("aggregatedTestFindingsResult")
                .and_then(Value::as_str),
            Some(NO_TRANSLATION),
            "case {case:?}: the findings must aggregate to the result they are, got {result:?}"
        );

        // Rule 3: the verdict is the comparison, so the row expecting what the run reached
        // passes and every other row fails.
        let expected_verdict = if row.expected == NO_TRANSLATION {
            "PASSED"
        } else {
            "FAILED"
        };
        assert_eq!(
            result.get("testRunResult").and_then(Value::as_str),
            Some(expected_verdict),
            "case {case:?}: a test expecting {:?} must be {expected_verdict}, got {result:?}",
            row.expected
        );
        // The result reports the test it ran, so the verdict can be read against it.
        assert_eq!(
            result["testCase"]
                .get("expectedAggregatedFindingsResult")
                .and_then(Value::as_str),
            Some(row.expected),
            "case {case:?}: the result must report the expected finding the test carries, got \
             {result:?}"
        );
    }
}

#[tokio::test]
async fn a_policy_with_no_logic_of_its_own_reports_the_same_outcome() {
    // A policy created without a definition: the run has no logic to decide anything
    // against, and reports the same finding as one whose policy has logic — the outcome
    // follows from what was translated, not from what the policy holds.
    let case = "a policy holding no definition";
    let emu = emulator();
    let policy_arn = policy(&emu, "bare policy", None).await;
    let test_case_id = create_test_case(
        &emu,
        &policy_arn,
        "Breakfast is included with the stay.",
        None,
        NO_TRANSLATION,
    )
    .await;
    let build_workflow_id = completed_build_workflow(&emu, &policy_arn).await;
    run_every_test(&emu, &policy_arn, &build_workflow_id).await;

    let result =
        completed_test_result(case, &emu, &policy_arn, &build_workflow_id, &test_case_id).await;
    let (member, _) = sole_finding(case, &result);
    assert_eq!(
        member, NO_TRANSLATIONS,
        "case {case:?}: the finding must be the one for untranslated content, got {result:?}"
    );
    assert_eq!(
        result
            .get("aggregatedTestFindingsResult")
            .and_then(Value::as_str),
        Some(NO_TRANSLATION),
        "case {case:?}: expected {NO_TRANSLATION}, got {result:?}"
    );
    assert_eq!(
        result.get("testRunResult").and_then(Value::as_str),
        Some("PASSED"),
        "case {case:?}: the test expected exactly this result, got {result:?}"
    );
}
