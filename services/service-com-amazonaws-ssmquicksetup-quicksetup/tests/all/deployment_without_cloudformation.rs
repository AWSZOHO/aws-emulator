// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a deployment this emulator cannot ask CloudFormation about.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: Quick Setup implements the deployment of a configuration definition
//! as a CloudFormation stack set (`state::deployment_stack_set`), and an emulator assembled
//! WITHOUT CloudFormation answers nothing about that stack set either way — so the absence
//! of the asking capability is not evidence that the deployment failed: the deployment walks
//! its phases on the clock to the outcome it would otherwise reach, carrying no failure
//! message, and the teardown a delete starts still completes. The stack set a deployment IS,
//! and what a CloudFormation that DOES answer reports for one, is the cross-service rule, so
//! it is pinned where both services are mounted
//! (`core/router/tests/all/quick_setup_deployment_is_a_cloudformation_stack_set.rs`); the
//! emulator this suite builds mounts Quick Setup and IAM alone.
//!
//! The rows differ along what the rule generalises over: whether the definition deploys
//! locally or through an organization, how many definitions one manager carries, and which
//! published configuration type each deploys.
//!
//! Nothing here sleeps: a deployment and a teardown are both clock-owed, so each wait polls
//! the condition until it holds or a generous deadline passes ([`poll_until`]).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmquicksetup_quicksetup::state::{
    STATUS_SUCCEEDED, STATUS_TYPE_DEPLOYMENT,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for.
const REGION: &str = "us-west-2";

/// How long a clock-owed transition is waited for before the wait is a failure: generously
/// more than the span a deployment or a teardown owes, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// One emulator with an empty store, carrying Quick Setup and IAM and NO CloudFormation,
/// with the administration role every local deployment below names already in the account
/// (`tests/all/local_deployment_roles.rs`, which owns that rule).
fn emulator() -> MultiServiceRouter {
    super::local_deployment_roles::emulator()
}

/// A request signed for `ssm-quicksetup` in [`REGION`], the signal the router routes on and
/// the handlers read the region from.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("ssm-quicksetup.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDQUICKSETUP/20260101/{REGION}/ssm-quicksetup/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match &body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    let request = builder.body(payload).expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// One definition of `type_` whose parameters target `targets`, completed with whatever that
/// type's own documented table requires of it
/// (`tests/all/type_parameter_fixtures.rs`, which owns that fixture) and naming the
/// administration role a LOCAL deployment must name.
fn definition(type_: &str, targets: &[(&str, &str)]) -> Value {
    let mut parameters = serde_json::Map::new();
    for (key, value) in targets {
        parameters.insert((*key).to_string(), json!(value));
    }
    let parameters =
        super::type_parameter_fixtures::with_required_parameters(type_, Value::Object(parameters));
    json!({
        "Type": type_,
        "Parameters": parameters,
        "LocalDeploymentAdministrationRoleArn":
            super::local_deployment_roles::administration_role_arn(),
        "LocalDeploymentExecutionRoleName": "QuickSetupExecutionRole",
    })
}

/// The `Status` and `StatusMessage` the manager's `Deployment` summary reports.
fn deployment(reported: &Value) -> Option<(String, String)> {
    reported
        .get("StatusSummaries")
        .and_then(Value::as_array)?
        .iter()
        .find(|summary| {
            summary.get("StatusType").and_then(Value::as_str) == Some(STATUS_TYPE_DEPLOYMENT)
        })
        .map(|summary| {
            (
                summary
                    .get("Status")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                summary
                    .get("StatusMessage")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes, panicking with `case`
/// and whatever the last look saw.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F) -> String
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return seen;
        }
        if Instant::now() >= deadline {
            panic!("case {case:?}: timed out waiting for {waiting_for}; last saw {seen}");
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a deployment this emulator cannot ask CloudFormation about is left exactly as the
/// clock has it — it reaches the outcome a deployment reaches, with no failure message — and
/// the teardown a delete starts still completes.
#[tokio::test]
async fn a_deployment_no_cloudformation_answers_about_is_left_on_the_clock() {
    struct Row {
        case: &'static str,
        definitions: Vec<Value>,
    }
    let rows = vec![
        Row {
            case: "one definition deployed locally",
            definitions: vec![definition(
                "AWSQuickSetupType-SSMHostMgmt",
                &[
                    ("TargetAccounts", "000000000000"),
                    ("TargetRegions", REGION),
                ],
            )],
        },
        Row {
            case: "one definition deployed through an organization",
            definitions: vec![definition(
                "AWSQuickSetupType-DHMC",
                &[
                    ("TargetOrganizationalUnits", "ou-1234-abcd1234"),
                    ("TargetRegions", REGION),
                ],
            )],
        },
        Row {
            case: "two definitions of one manager",
            definitions: vec![
                definition(
                    "AWSQuickSetupType-SSMHostMgmt",
                    &[
                        ("TargetAccounts", "000000000000"),
                        ("TargetRegions", REGION),
                    ],
                ),
                definition(
                    "AWSQuickSetupType-Distributor",
                    &[
                        ("TargetAccounts", "000000000000"),
                        ("TargetRegions", REGION),
                    ],
                ),
            ],
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let (status, answered) = call(
            &router,
            "POST",
            "/configurationManager",
            Some(json!({"ConfigurationDefinitions": row.definitions})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateConfigurationManager, got {status} with \
             {answered}"
        );
        let manager_arn = answered
            .get("ManagerArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no ManagerArn in {answered}"))
            .to_string();
        let uri = format!("/configurationManager/{}", manager_arn.replace('/', "%2F"));

        let seen = poll_until(case, "the deployment to reach its outcome", || async {
            let (status, reported) = call(&router, "GET", &uri, None).await;
            if status != 200 {
                return (false, format!("HTTP {status}: {reported}"));
            }
            let reached = deployment(&reported);
            (
                reached
                    .as_ref()
                    .is_some_and(|(status, _)| status == STATUS_SUCCEEDED),
                format!("{reached:?}"),
            )
        })
        .await;
        let (_, reported) = call(&router, "GET", &uri, None).await;
        let reached = deployment(&reported);
        assert_eq!(
            reached,
            Some((STATUS_SUCCEEDED.to_string(), String::new())),
            "case {case:?}: expected the deployment to report {STATUS_SUCCEEDED} and no failure \
             message, got {reached:?} (last poll saw {seen})"
        );

        let (status, answered) = call(&router, "DELETE", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteConfigurationManager, got {status} with \
             {answered}"
        );
        let seen = poll_until(case, "the teardown to complete", || async {
            let (status, reported) = call(&router, "GET", &uri, None).await;
            (status == 404, format!("HTTP {status}: {reported}"))
        })
        .await;
        assert!(
            seen.starts_with("HTTP 404"),
            "case {case:?}: expected the manager to be gone once the teardown came due, got {seen}"
        );
    }
}
