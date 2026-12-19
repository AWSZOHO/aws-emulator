// SPDX-License-Identifier: CC0-1.0

//! A Quick Setup configuration definition this emulator reports as DEPLOYED is one
//! CloudFormation holds a stack set for, and a configuration manager it tears down takes
//! those stack sets with it.
//!
//! The rule under test: **Quick Setup implements the deployment of a configuration
//! definition as a CloudFormation STACK SET — administered by the role the definition names
//! and executed under the per-account role name it names where the definition deploys
//! locally, and with service-managed permissions where it deploys through an organization —
//! so a deployment reported `SUCCEEDED` is one that stack set exists for, and a manager that
//! is deleted leaves none behind.** Three crates have to agree for that to hold (Quick Setup
//! submits the deployment, CloudFormation owns the stack set, and IAM holds the role a local
//! deployment is administered with), so the suite lives here: a crate-local test can only
//! ever see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: which published
//! configuration type a definition deploys, how the deployment is targeted (an account, with
//! and without tag targeting, and an organizational unit), how many definitions one manager
//! carries, and which roles each of them names.
//!
//! Beside that table, two single cases pin the rest of the rule: a definition whose
//! deployment is submitted AGAIN is the SAME stack set brought up to date rather than a
//! second one, and a teardown CloudFormation refuses leaves the manager reported, in the
//! status of a teardown that did not complete, rather than removing it while what it
//! deployed is still there.
//!
//! Nothing here waits a fixed time: a deployment and a teardown are both clock-owed, so
//! every wait polls the condition until it holds or a generous deadline passes
//! ([`poll_until`]).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery percent-encoder and the XML readers every awsQuery suite in this crate
// shares, written once in `all/query_wire.rs`.
use crate::query_wire::{element, elements, form_encode, opt_element};

/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// Quick Setup's signing name, which is also its ARN namespace.
const QUICK_SETUP: &str = "ssm-quicksetup";

/// The IAM API version an awsQuery request to IAM names.
const IAM_VERSION: &str = "2010-05-08";

/// The service principal a local deployment's administration role has to admit: Quick Setup
/// deploys a configuration definition as a CloudFormation stack set, so CloudFormation is
/// what acts as that role.
const DEPLOYER_PRINCIPAL: &str = "cloudformation.amazonaws.com";

/// The `StatusType` of the summary a manager's deployment carries, and the statuses that
/// deployment and a teardown report.
const DEPLOYMENT_STATUS_TYPE: &str = "Deployment";
const DEPLOYMENT_SUCCEEDED: &str = "SUCCEEDED";
const TEARDOWN_FAILED: &str = "DELETE_FAILED";

/// The `StackSetStatus` a stack set a client can still act on carries.
const STACK_SET_ACTIVE: &str = "ACTIVE";

/// The two `PermissionModels` a stack set is created under.
const SELF_MANAGED: &str = "SELF_MANAGED";
const SERVICE_MANAGED: &str = "SERVICE_MANAGED";

/// The resource type the stack set's template declares the configuration's State Manager
/// association under.
const ASSOCIATION_RESOURCE_TYPE: &str = "AWS::SSM::Association";

/// How long a clock-owed transition is waited for before the wait is a failure: generously
/// more than the span a Quick Setup deployment owes, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// What one definition of a manager this suite creates says, and what the stack set it is
/// deployed as must therefore report.
struct Definition {
    /// The published configuration type it deploys.
    type_: &'static str,
    /// Its `Parameters`, which say where it is deployed and how its nodes are targeted.
    parameters: Vec<(&'static str, String)>,
    /// The NAME of the IAM role a local deployment is administered with, `None` for one
    /// deployed through an organization.
    administration_role: Option<&'static str>,
    /// The per-account role name a local deployment is executed under.
    execution_role: Option<&'static str>,
}

impl Definition {
    /// The definition as `CreateConfigurationManager` takes it.
    fn declared(&self, role_arn: Option<&str>) -> Value {
        let mut declared = json!({
            "Type": self.type_,
            "Parameters": self.parameters
                .iter()
                .map(|(key, value)| ((*key).to_string(), Value::String(value.clone())))
                .collect::<serde_json::Map<String, Value>>(),
        });
        if let Some(arn) = role_arn {
            declared["LocalDeploymentAdministrationRoleArn"] = json!(arn);
        }
        if let Some(name) = self.execution_role {
            declared["LocalDeploymentExecutionRoleName"] = json!(name);
        }
        declared
    }
}

/// What one stack set of the deployment reports, which is what the rule is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct DeployedStackSet {
    /// `StackSet$AdministrationRoleARN`, empty where the stack set names none.
    administration_role_arn: String,
    /// `StackSet$ExecutionRoleName`, empty where it names none.
    execution_role_name: String,
    /// `StackSet$PermissionModel`.
    permission_model: String,
    /// The configuration the template deploys: the document its State Manager association
    /// runs, which is the configuration type the definition named.
    configuration: String,
}

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly
/// as `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ssmquicksetup_quicksetup::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one awsQuery action of `service`, whose body is already written.
async fn query(router: &MultiServiceRouter, service: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    query(router, "cloudformation", body).await
}

/// Call one Quick Setup operation over its own restJson1 wire, on the method and URI its
/// `@http` binding names.
async fn quick_setup(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|document| document.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{QUICK_SETUP}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(QUICK_SETUP))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create one IAM role trusting [`DEPLOYER_PRINCIPAL`] for `sts:AssumeRole`, answering the
/// ARN IAM minted for it — the records Quick Setup resolves a local deployment's
/// administration role against.
async fn create_role(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": DEPLOYER_PRINCIPAL},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        format!(
            "Action=CreateRole&Version={IAM_VERSION}&RoleName={}&AssumeRolePolicyDocument={}",
            form_encode(name),
            form_encode(&trust)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateRole, got {status} with {body}"
    );
    element(&body, "Arn")
}

/// Create one configuration manager carrying `definitions`, answering the ARN Quick Setup
/// minted and the administration-role ARN each definition was given.
async fn create_manager(
    router: &MultiServiceRouter,
    case: &str,
    definitions: &[Definition],
) -> (String, Vec<Option<String>>) {
    let mut role_arns = Vec::new();
    for definition in definitions {
        role_arns.push(match definition.administration_role {
            Some(name) => Some(create_role(router, case, name).await),
            None => None,
        });
    }
    let declared: Vec<Value> = definitions
        .iter()
        .zip(&role_arns)
        .map(|(definition, arn)| definition.declared(arn.as_deref()))
        .collect();
    let (status, answered) = quick_setup(
        router,
        "POST",
        "/configurationManager",
        Some(json!({"Name": "deployment-under-test", "ConfigurationDefinitions": declared})),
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
    (manager_arn, role_arns)
}

/// `GetConfigurationManager` for one ARN.
async fn get_manager(router: &MultiServiceRouter, manager_arn: &str) -> (u16, Value) {
    let uri = format!("/configurationManager/{}", form_encode(manager_arn));
    quick_setup(router, "GET", &uri, None).await
}

/// The `Status` the manager's `Deployment` summary reports, or `None` where the report
/// carries no such summary.
fn deployment_status(reported: &Value) -> Option<String> {
    reported
        .get("StatusSummaries")
        .and_then(Value::as_array)?
        .iter()
        .find(|summary| summary.get("StatusType").and_then(Value::as_str) == Some(DEPLOYMENT_STATUS_TYPE))
        .and_then(|summary| summary.get("Status").and_then(Value::as_str))
        .map(str::to_string)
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

/// Poll the manager until its deployment reports `wanted`.
async fn await_deployment(router: &MultiServiceRouter, case: &str, manager_arn: &str, wanted: &str) {
    poll_until(case, &format!("the deployment to report {wanted}"), || async {
        let (status, reported) = get_manager(router, manager_arn).await;
        if status != 200 {
            return (false, format!("HTTP {status} from GetConfigurationManager: {reported}"));
        }
        let reached = deployment_status(&reported);
        (
            reached.as_deref() == Some(wanted),
            format!("{reached:?} in {reported}"),
        )
    })
    .await;
}

/// The names of every ACTIVE stack set of this account and Region, as `ListStackSets`
/// reports them.
async fn active_stack_set_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) =
        cloudformation(router, "ListStackSets", &[("Status", STACK_SET_ACTIVE)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListStackSets, got {status} with {body}"
    );
    elements(&body, "StackSetName")
}

/// What every ACTIVE stack set of this account and Region reports, read through
/// CloudFormation's own `DescribeStackSet` — never off anything Quick Setup kept.
async fn deployed_stack_sets(router: &MultiServiceRouter, case: &str) -> Vec<DeployedStackSet> {
    let mut deployed = Vec::new();
    for name in active_stack_set_names(router, case).await {
        let (status, body) =
            cloudformation(router, "DescribeStackSet", &[("StackSetName", &name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackSet for {name}, got {status} \
             with {body}"
        );
        assert_eq!(
            opt_element(&body, "Status").as_deref(),
            Some(STACK_SET_ACTIVE),
            "case {case:?}: expected {name} to be {STACK_SET_ACTIVE}, got {body}"
        );
        deployed.push(DeployedStackSet {
            administration_role_arn: opt_element(&body, "AdministrationRoleARN").unwrap_or_default(),
            execution_role_name: opt_element(&body, "ExecutionRoleName").unwrap_or_default(),
            permission_model: opt_element(&body, "PermissionModel").unwrap_or_default(),
            configuration: deployed_configuration(case, &name, &body),
        });
    }
    deployed.sort();
    deployed
}

/// The configuration the template of one stack set deploys: the document its State Manager
/// association runs.
fn deployed_configuration(case: &str, name: &str, described: &str) -> String {
    let template = elements(described, "TemplateBody")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no TemplateBody for {name} in {described}"));
    let parsed: Value = serde_json::from_str(&template)
        .unwrap_or_else(|_| panic!("case {case:?}: {name} carries no JSON template: {template}"));
    let associations: Vec<String> = parsed["Resources"]
        .as_object()
        .map(|resources| {
            resources
                .values()
                .filter(|resource| {
                    resource.get("Type").and_then(Value::as_str) == Some(ASSOCIATION_RESOURCE_TYPE)
                })
                .filter_map(|resource| resource["Properties"].get("Name"))
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        associations.len(),
        1,
        "case {case:?}: expected {name} to deploy exactly one configuration, got {template}"
    );
    associations.into_iter().next().unwrap_or_default()
}

/// The parameters that say WHERE a definition is deployed, which every published type's own
/// table marks: the Regions, and either the account initiating the deployment or the
/// organizational units.
fn local_targets() -> Vec<(&'static str, String)> {
    vec![
        ("TargetAccounts", ACCOUNT_ID.to_string()),
        ("TargetRegions", REGION.to_string()),
    ]
}

/// RULE: every configuration definition a manager deploys is backed by one CloudFormation
/// stack set — administered by the role the definition names and executed under the role
/// name it names where it deploys locally, service-managed where it deploys through an
/// organization — and deleting the manager takes those stack sets away again.
#[tokio::test]
async fn a_deployed_definition_is_backed_by_its_cloudformation_stack_set() {
    struct Row {
        case: &'static str,
        definitions: Vec<Definition>,
    }
    let mut parameters_with_tags = local_targets();
    parameters_with_tags.extend([
        ("TargetType", "Tags".to_string()),
        ("TargetTagKey", "Environment".to_string()),
        ("TargetTagValue", "production".to_string()),
    ]);
    let rows = vec![
        Row {
            case: "host management, deployed locally onto tagged nodes",
            definitions: vec![Definition {
                type_: "AWSQuickSetupType-SSMHostMgmt",
                parameters: parameters_with_tags.clone(),
                administration_role: Some("QuickSetupHostMgmtAdministration"),
                execution_role: Some("QuickSetupHostMgmtExecution"),
            }],
        },
        Row {
            case: "host management, deployed locally with no tag targeting",
            definitions: vec![Definition {
                type_: "AWSQuickSetupType-SSMHostMgmt",
                parameters: local_targets(),
                administration_role: Some("QuickSetupPlainAdministration"),
                execution_role: Some("QuickSetupPlainExecution"),
            }],
        },
        Row {
            case: "two definitions of one manager, each with its own roles",
            definitions: vec![
                Definition {
                    type_: "AWSQuickSetupType-SSMHostMgmt",
                    parameters: parameters_with_tags.clone(),
                    administration_role: Some("QuickSetupFirstAdministration"),
                    execution_role: Some("QuickSetupFirstExecution"),
                },
                Definition {
                    type_: "AWSQuickSetupType-Scheduler",
                    parameters: {
                        let mut parameters = parameters_with_tags.clone();
                        parameters.push((
                            "ICalendarString",
                            "BEGIN:VCALENDAR\nEND:VCALENDAR".to_string(),
                        ));
                        parameters
                    },
                    administration_role: Some("QuickSetupSecondAdministration"),
                    execution_role: Some("QuickSetupSecondExecution"),
                },
            ],
        },
        Row {
            case: "a definition deployed through an organization",
            definitions: vec![Definition {
                type_: "AWSQuickSetupType-DHMC",
                parameters: vec![
                    ("TargetOrganizationalUnits", "ou-1234-abcd1234".to_string()),
                    ("TargetRegions", REGION.to_string()),
                ],
                administration_role: None,
                execution_role: None,
            }],
        },
    ];

    for row in rows {
        let case = row.case;
        let router = build_router();
        assert!(
            deployed_stack_sets(&router, case).await.is_empty(),
            "case {case:?}: expected no stack set before the manager is created"
        );
        let (manager_arn, role_arns) = create_manager(&router, case, &row.definitions).await;
        await_deployment(&router, case, &manager_arn, DEPLOYMENT_SUCCEEDED).await;

        let mut expected: Vec<DeployedStackSet> = row
            .definitions
            .iter()
            .zip(&role_arns)
            .map(|(definition, role_arn)| DeployedStackSet {
                administration_role_arn: role_arn.clone().unwrap_or_default(),
                execution_role_name: definition.execution_role.unwrap_or_default().to_string(),
                permission_model: if role_arn.is_some() {
                    SELF_MANAGED.to_string()
                } else {
                    SERVICE_MANAGED.to_string()
                },
                configuration: definition.type_.to_string(),
            })
            .collect();
        expected.sort();
        let actual = deployed_stack_sets(&router, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the deployment's stack sets to be {expected:?}, got \
             {actual:?}"
        );

        let (status, answered) = quick_setup(
            &router,
            "DELETE",
            &format!("/configurationManager/{}", form_encode(&manager_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteConfigurationManager, got {status} with \
             {answered}"
        );
        let left = poll_until(case, "the deployment's stack sets to be gone", || async {
            let names = active_stack_set_names(&router, case).await;
            let seen = format!("{names:?}");
            (names.is_empty(), seen)
        })
        .await;
        assert_eq!(
            left, "[]",
            "case {case:?}: expected no ACTIVE stack set after the manager is deleted, got {left}"
        );
    }
}

/// RULE: a definition whose deployment is submitted again is the SAME stack set brought up
/// to date — the roles it now names, and no second stack set beside it.
#[tokio::test]
async fn a_redeployed_definition_updates_the_stack_set_it_already_has() {
    let case = "an update that renames both of a local deployment's roles";
    let router = build_router();
    let definitions = vec![Definition {
        type_: "AWSQuickSetupType-SSMHostMgmt",
        parameters: local_targets(),
        administration_role: Some("QuickSetupFirstAdministrationRole"),
        execution_role: Some("QuickSetupFirstExecutionRole"),
    }];
    let (manager_arn, _) = create_manager(&router, case, &definitions).await;
    await_deployment(&router, case, &manager_arn, DEPLOYMENT_SUCCEEDED).await;
    let before = deployed_stack_sets(&router, case).await;
    let names_before = active_stack_set_names(&router, case).await;

    // The definition's own id, as the service assigned it: the handle an update addresses.
    let (_, reported) = get_manager(&router, &manager_arn).await;
    let definition_id = reported["ConfigurationDefinitions"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no definition id in {reported}"))
        .to_string();
    let administration_role_arn =
        create_role(&router, case, "QuickSetupSecondAdministrationRole").await;
    let (status, answered) = quick_setup(
        &router,
        "PUT",
        &format!(
            "/configurationDefinition/{}/{}",
            form_encode(&manager_arn),
            form_encode(&definition_id)
        ),
        Some(json!({
            "LocalDeploymentAdministrationRoleArn": administration_role_arn,
            "LocalDeploymentExecutionRoleName": "QuickSetupSecondExecutionRole",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateConfigurationDefinition, got {status} with \
         {answered}"
    );
    await_deployment(&router, case, &manager_arn, DEPLOYMENT_SUCCEEDED).await;

    let after = deployed_stack_sets(&router, case).await;
    assert_eq!(
        active_stack_set_names(&router, case).await,
        names_before,
        "case {case:?}: expected the same stack set as before the update, got {after:?} where \
         {before:?} stood"
    );
    let expected = vec![DeployedStackSet {
        administration_role_arn: administration_role_arn.clone(),
        execution_role_name: "QuickSetupSecondExecutionRole".to_string(),
        permission_model: SELF_MANAGED.to_string(),
        configuration: "AWSQuickSetupType-SSMHostMgmt".to_string(),
    }];
    assert_eq!(
        after, expected,
        "case {case:?}: expected the stack set to carry the roles the definition now names \
         ({expected:?}), got {after:?}"
    );
}

/// RULE: a teardown CloudFormation will not carry out is a teardown that did not happen —
/// the manager is still reported, in the status of a teardown that did not complete, rather
/// than going away while the stack set it deployed is still there.
#[tokio::test]
async fn a_teardown_cloudformation_refuses_leaves_the_manager_reported() {
    let case = "a stack set that still holds a stack instance when the manager is deleted";
    let router = build_router();
    let definitions = vec![Definition {
        type_: "AWSQuickSetupType-SSMHostMgmt",
        parameters: local_targets(),
        administration_role: Some("QuickSetupRetainedAdministration"),
        execution_role: Some("QuickSetupRetainedExecution"),
    }];
    let (manager_arn, _) = create_manager(&router, case, &definitions).await;
    await_deployment(&router, case, &manager_arn, DEPLOYMENT_SUCCEEDED).await;
    let names = active_stack_set_names(&router, case).await;
    let stack_set = names
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the deployment created no stack set"))
        .clone();

    // A stack set CloudFormation holds an instance for is one it refuses to delete ("Before
    // you can delete a StackSet, all its member stack instances must be deleted"), which is
    // the refusal this case puts the teardown in front of.
    let (status, body) = cloudformation(
        &router,
        "CreateStackInstances",
        &[
            ("StackSetName", &stack_set),
            ("Accounts.member.1", ACCOUNT_ID),
            ("Regions.member.1", REGION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStackInstances, got {status} with {body}"
    );

    let (status, answered) = quick_setup(
        &router,
        "DELETE",
        &format!("/configurationManager/{}", form_encode(&manager_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteConfigurationManager, got {status} with \
         {answered}"
    );

    let (status, reported) = get_manager(&router, &manager_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the manager to still be reported, got {status} with {reported}"
    );
    let reached = deployment_status(&reported);
    assert_eq!(
        reached.as_deref(),
        Some(TEARDOWN_FAILED),
        "case {case:?}: expected the teardown to report {TEARDOWN_FAILED}, got {reached:?} in \
         {reported}"
    );
    let still_there: BTreeSet<String> = active_stack_set_names(&router, case)
        .await
        .into_iter()
        .collect();
    assert!(
        still_there.contains(&stack_set),
        "case {case:?}: expected {stack_set} to still be ACTIVE, got {still_there:?}"
    );
}
