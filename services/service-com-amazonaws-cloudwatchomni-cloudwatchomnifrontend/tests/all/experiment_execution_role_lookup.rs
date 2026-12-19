// SPDX-License-Identifier: CC0-1.0

//! What `CreateExperiment` asks IAM about an experiment's EXECUTION ROLE before it writes
//! anything, and what the create then reads back through `GetExperiment`.
//!
//! The rule under test: an experiment's runs are performed AS the role
//! `experimentConfig.dataset.executionRoleArn` names — "The ARN of the IAM role that the
//! service assumes to perform hosted runs and write run records" — and the results log group
//! "in the caller's account for run results" has to be FOUND under that role, so a create
//! whose role IAM answers is not allowed `logs:DescribeLogGroups` on that group is refused
//! with `AccessDeniedException` (HTTP 403) and creates nothing, and a create whose role is
//! allowed it is accepted and reads back with what it sent.
//!
//! Every row drives the operations themselves, with IAM mounted on the SAME shared engine
//! the router hands every service and reached over the same in-process callback a handler
//! reaches it through — so the decision asserted here is the one IAM made about the role a
//! test created through IAM's own API, not a second copy of a policy evaluation.
//!
//! The rows span what the rule generalises over: which actions a role is allowed, under which
//! naming of the log group its policy grants them (the group itself, the group and its
//! streams, every resource, another group entirely), a statement that DENIES the lookup, a
//! role that states no permissions at all, and the kinds of target an experiment can name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::create_experiment::{
    CreateExperiment, CreateExperimentError, CreateExperimentErrorModeled,
};
use omni::ops::get_experiment::{GetExperiment, GetExperimentError, GetExperimentErrorModeled};
use omni::ops::list_experiments::{
    ListExperiments, ListExperimentsError, ListExperimentsErrorModeled,
};
use omni::ops::types::{
    AgentCoreRuntimeDefinition, CreateExperimentInput, CreateExperimentOutput,
    DatasetExperimentConfig, ExperimentConfig, ExperimentDetails, ExperimentTarget,
    GetExperimentInput, HttpsEndpointDefinition, ListExperimentsInput, ListExperimentsOutput,
    TargetDefinition, TargetUnitValue,
};
use omni::scaffolded::Scaffolded;
use omni::state::{
    experiment_not_found_message, log_group_lookup_denied_message, DEFAULT_EXPERIMENT_PAGE_SIZE,
    EXPERIMENT_ID_PREFIX, EXPERIMENT_ID_SUFFIX_LENGTH, EXPERIMENT_RESOURCE_TYPE,
    INVALID_NEXT_TOKEN_MESSAGE, RESULTS_LOG_GROUP_LOOKUP_ACTION,
};

/// The region every call in this suite is signed for, and the region the role and the log
/// groups below are named in.
const REGION: &str = "us-west-2";

/// The access key id the suite signs with.
const ACCESS_KEY_ID: &str = "AKIDEXPERIMENT";

/// The only value `ExperimentType` declares.
const EXPERIMENT_TYPE: &str = "DATASET";

/// The CloudWatch Logs actions a run needs to WRITE its records, which are not the lookup the
/// create performs: a role allowed these and nothing else is the role of the reported defect.
const RUN_WRITE_ACTIONS: [&str; 3] = [
    "logs:CreateLogStream",
    "logs:PutLogEvents",
    "logs:DescribeLogStreams",
];

/// A SigV4 `Authorization` header whose credential scope names this service's signing name
/// (the router's routing key), the region the handlers record and `ACCESS_KEY_ID`.
fn signed_request_parts() -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri("/service/CloudWatchOmniFrontend/operation/Unused")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCESS_KEY_ID}/20260101/{REGION}/cloudwatch/aws4_request, \
                 SignedHeaders=host, Signature=emulator"
            ),
        )
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}

/// One emulator: one shared engine carrying both this service and the IAM that holds the
/// roles, the router that mounts them, and the request metadata a handler reads.
struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
    iam: ::aws_sdk_iam::Client,
}

impl Omni {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        // The router's services and the operations constructed below all hold the SAME
        // engine, so a role IAM wrote is the role this service asks about.
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        // The client is this tree's OWN construction of the hop to IAM
        // (`service_common::iam_client`), the very seam the handler asks its question over.
        let iam = ::service_common::iam_client::iam_client_through(&callback, REGION);
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts: signed_request_parts(),
            iam,
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    async fn create_experiment(
        &self,
        input: &CreateExperimentInput,
    ) -> Result<CreateExperimentOutput, CreateExperimentError> {
        CreateExperiment::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
            .await
    }

    async fn get_experiment(
        &self,
        experiment_id: &str,
    ) -> Result<ExperimentDetails, GetExperimentError> {
        GetExperiment::new(Arc::clone(&self.engine))
            .handle(
                GetExperimentInput {
                    experiment_id: experiment_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .map(|output| output.experiment)
    }

    async fn list_experiments(
        &self,
        input: &ListExperimentsInput,
    ) -> Result<ListExperimentsOutput, ListExperimentsError> {
        ListExperiments::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
            .await
    }

    /// How many experiments the store holds.
    ///
    /// Read from the store rather than through a listing because this service has no
    /// implemented enumeration of experiments yet; it is what a row asserts "and nothing was
    /// created" with.
    fn experiments_held(&self) -> usize {
        omni::state::service_state(&*self.engine)
            .expect("the shared engine carries this service's store")
            .lock()
            .experiments
            .len()
    }

    /// Create `role_name` through IAM itself, with `statements` as its one inline permissions
    /// policy (none at all when the list is empty), and answer the ARN IAM minted for it.
    async fn create_role(&self, role_name: &str, statements: Value) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "cloudwatch.amazonaws.com" },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let arn = self
            .iam
            .create_role()
            .role_name(role_name)
            .assume_role_policy_document(trust)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: IAM must create the role {role_name}: {error:?}")
            })
            .role()
            .map(|role| role.arn().to_string())
            .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {role_name}"));
        if statements
            .as_array()
            .is_some_and(|statements| !statements.is_empty())
        {
            self.iam
                .put_role_policy()
                .role_name(role_name)
                .policy_name("experiment-execution")
                .policy_document(
                    json!({ "Version": "2012-10-17", "Statement": statements }).to_string(),
                )
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("setup: IAM must attach the policy of {role_name}: {error:?}")
                });
        }
        arn
    }

    /// Attach `statements` to `role_name` as a FURTHER inline policy, which is how a row
    /// grants a role something it was not created with.
    async fn grant(&self, role_name: &str, policy_name: &str, statements: Value) {
        self.iam
            .put_role_policy()
            .role_name(role_name)
            .policy_name(policy_name)
            .policy_document(
                json!({ "Version": "2012-10-17", "Statement": statements }).to_string(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: IAM must grant {policy_name} to {role_name}: {error:?}")
            });
    }
}

/// One policy statement: `effect` the `actions` on `resources`.
fn statement(effect: &str, actions: Value, resources: Value) -> Value {
    json!({ "Effect": effect, "Action": actions, "Resource": resources })
}

/// A log group as a policy writes its ARN: the group itself.
fn log_group_arn(log_group: &str) -> String {
    ::engine::emulator_arn("logs", REGION, &format!("log-group:{log_group}"))
}

/// A log group as a policy writes its ARN WITH the streams CloudWatch Logs names under it.
fn log_group_stream_arn(log_group: &str) -> String {
    ::engine::emulator_arn("logs", REGION, &format!("log-group:{log_group}:*"))
}

/// The create the model admits for one target definition, execution role and results log
/// group.
fn create_input(
    name: &str,
    definition: TargetDefinition,
    execution_role_arn: &str,
    results_log_group: &str,
) -> CreateExperimentInput {
    CreateExperimentInput {
        client_token: None,
        name: Some(name.to_string()),
        description: None,
        target: ExperimentTarget {
            name: Some(format!("{name} target")),
            service_name: "checkout".to_string(),
            environment: "beta".to_string(),
            definition,
        },
        experiment_type: EXPERIMENT_TYPE.to_string(),
        experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
            execution_role_arn: execution_role_arn.to_string(),
            results_log_group: results_log_group.to_string(),
            trace_log_groups: None,
            collect_trace_stats: None,
        }),
        tags: None,
    }
}

/// Require a modelled failure with the status and error code the model declares for it, and
/// hand the failure back so a row can assert its message as well.
fn refused<'a, O: std::fmt::Debug, E: OperationError + std::fmt::Debug>(
    case: &str,
    result: &'a Result<O, E>,
    expected_status: u16,
    expected_code: &str,
) -> &'a E {
    match result {
        Ok(output) => panic!(
            "case {case:?}: expected {expected_code} ({expected_status}), got Ok({output:?})"
        ),
        Err(error) => {
            assert_eq!(
                error.shape_name(),
                expected_code,
                "case {case:?}: expected error code {expected_code}, got {error:?}"
            );
            assert_eq!(
                error.http_status(),
                expected_status,
                "case {case:?}: expected HTTP {expected_status} for {expected_code}, got {}",
                error.http_status()
            );
            error
        }
    }
}

/// The whole message a refused create carries.
fn access_denied_message(case: &str, error: &CreateExperimentError) -> String {
    match error {
        Scaffolded::Modeled(CreateExperimentErrorModeled::AccessDeniedException(failure)) => {
            failure.message.clone()
        }
        other => panic!("case {case:?}: expected an AccessDeniedException, got {other:?}"),
    }
}

/// What the dataset configuration of an experiment the service answered carries.
fn dataset_of(experiment: &ExperimentDetails) -> &DatasetExperimentConfig {
    let ExperimentConfig::Dataset(dataset) = &experiment.experiment_config;
    dataset
}

/// A create is refused exactly when IAM answers that the execution role may not look the
/// results log group up, and accepted otherwise — over the policy forms a role can carry.
#[tokio::test]
async fn a_create_is_refused_when_the_execution_role_may_not_look_the_log_group_up() {
    struct Row {
        case: &'static str,
        /// The log group the experiment's results go to.
        results_log_group: &'static str,
        /// The role's inline permissions policy, built from the group above.
        statements: fn(&str) -> Value,
        /// What the experiment's target is, which the decision does not depend on.
        definition: fn() -> TargetDefinition,
        /// Whether IAM's answer admits the create.
        accepted: bool,
    }

    let rows = [
        Row {
            case: "the write actions but not the lookup",
            results_log_group: "/aws/cloudwatch/experiments/results",
            statements: |group| {
                json!([statement(
                    "Allow",
                    json!(RUN_WRITE_ACTIONS),
                    json!([log_group_stream_arn(group)]),
                )])
            },
            definition: || {
                TargetDefinition::agentCoreRuntime(AgentCoreRuntimeDefinition {
                    runtime_arn: "arn:aws:bedrock-agentcore:us-west-2:000000000000:runtime/checkout"
                        .to_string(),
                })
            },
            accepted: false,
        },
        Row {
            case: "the lookup on the group and its streams",
            results_log_group: "/aws/cloudwatch/experiments/results",
            statements: |group| {
                json!([statement(
                    "Allow",
                    json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                    json!([log_group_stream_arn(group)]),
                )])
            },
            definition: || {
                TargetDefinition::httpsEndpoint(HttpsEndpointDefinition {
                    base_url: "https://checkout.example.test/v1".to_string(),
                })
            },
            accepted: true,
        },
        Row {
            case: "the lookup on the group itself",
            // Inside the namespace the service writes results under, like every other row:
            // what this row is about is the ARN naming the policy grants the lookup on.
            results_log_group: "/aws/cloudwatch/experiments/results.2",
            statements: |group| {
                json!([statement(
                    "Allow",
                    json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                    json!([log_group_arn(group)]),
                )])
            },
            definition: || TargetDefinition::Custom(TargetUnitValue {}),
            accepted: true,
        },
        Row {
            case: "the lookup on every resource",
            results_log_group: "/aws/cloudwatch/experiments/every#resource",
            statements: |_group| {
                json!([statement(
                    "Allow",
                    json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                    json!("*"),
                )])
            },
            definition: || TargetDefinition::Custom(TargetUnitValue {}),
            accepted: true,
        },
        Row {
            case: "the lookup on another log group only",
            results_log_group: "/aws/cloudwatch/experiments/asked-for",
            statements: |_group| {
                json!([statement(
                    "Allow",
                    json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                    json!([log_group_stream_arn("/aws/cloudwatch/experiments/another")]),
                )])
            },
            definition: || {
                TargetDefinition::httpsEndpoint(HttpsEndpointDefinition {
                    base_url: "https://other.example.test".to_string(),
                })
            },
            accepted: false,
        },
        Row {
            case: "the lookup allowed broadly and denied for this group",
            results_log_group: "/aws/cloudwatch/experiments/denied",
            statements: |group| {
                json!([
                    statement(
                        "Allow",
                        json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                        json!("*"),
                    ),
                    statement(
                        "Deny",
                        json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                        json!([log_group_arn(group), log_group_stream_arn(group)]),
                    ),
                ])
            },
            definition: || TargetDefinition::Custom(TargetUnitValue {}),
            accepted: false,
        },
        Row {
            case: "a role that states no permissions at all",
            results_log_group: "/aws/cloudwatch/experiments/out-of-band",
            statements: |_group| json!([]),
            definition: || TargetDefinition::Custom(TargetUnitValue {}),
            accepted: true,
        },
    ];

    let omni = Omni::new();
    let mut created = 0_usize;
    for (index, row) in rows.iter().enumerate() {
        let role_arn = omni
            .create_role(&format!("Experiment{index}"), (row.statements)(row.results_log_group))
            .await;
        let input = create_input(
            row.case,
            (row.definition)(),
            &role_arn,
            row.results_log_group,
        );
        let answered = omni.create_experiment(&input).await;
        if row.accepted {
            created += 1;
            let experiment = answered.unwrap_or_else(|error| {
                panic!("case {:?}: expected the create to be accepted, got {error:?}", row.case)
            });
            let experiment = experiment.experiment;
            assert_eq!(
                dataset_of(&experiment).results_log_group,
                row.results_log_group,
                "case {:?}: the created experiment reports the results log group sent, got {:?}",
                row.case,
                dataset_of(&experiment).results_log_group
            );
            assert_eq!(
                dataset_of(&experiment).execution_role_arn,
                role_arn,
                "case {:?}: the created experiment reports the execution role sent, got {:?}",
                row.case,
                dataset_of(&experiment).execution_role_arn
            );
        } else {
            let error = refused(row.case, &answered, 403, "AccessDeniedException");
            let message = access_denied_message(row.case, error);
            let expected = log_group_lookup_denied_message(&role_arn, row.results_log_group);
            assert_eq!(
                message, expected,
                "case {:?}: expected {expected:?}, got {message:?}",
                row.case
            );
        }
        assert_eq!(
            omni.experiments_held(),
            created,
            "case {:?}: a refused create writes no experiment, got {} held",
            row.case,
            omni.experiments_held()
        );
    }
}

/// The role of the reported defect: denied the lookup while it holds the run's write actions,
/// the create is refused — and the SAME request is accepted once the lookup is granted, with
/// the experiment reading back through `GetExperiment` with what was sent.
#[tokio::test]
async fn granting_the_lookup_turns_the_refusal_into_a_created_experiment() {
    const ROLE: &str = "OmniExperimentExecution";
    const GROUP: &str = "/aws/cloudwatch/experiments/checkout";

    let omni = Omni::new();
    let role_arn = omni
        .create_role(
            ROLE,
            json!([statement(
                "Allow",
                json!(RUN_WRITE_ACTIONS),
                json!([log_group_stream_arn(GROUP)]),
            )]),
        )
        .await;
    let input = create_input(
        "checkout regression",
        TargetDefinition::agentCoreRuntime(AgentCoreRuntimeDefinition {
            runtime_arn: "arn:aws:bedrock-agentcore:us-west-2:000000000000:runtime/checkout"
                .to_string(),
        }),
        &role_arn,
        GROUP,
    );

    let refusal = omni.create_experiment(&input).await;
    let error = refused("before the grant", &refusal, 403, "AccessDeniedException");
    assert_eq!(
        access_denied_message("before the grant", error),
        log_group_lookup_denied_message(&role_arn, GROUP),
        "case before the grant: the refusal names the role, the action and the group"
    );
    assert_eq!(
        omni.experiments_held(),
        0,
        "case before the grant: the refused create writes no experiment"
    );

    omni.grant(
        ROLE,
        "results-log-group-lookup",
        json!([statement(
            "Allow",
            json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
            json!([log_group_stream_arn(GROUP)]),
        )]),
    )
    .await;

    let created = omni
        .create_experiment(&input)
        .await
        .unwrap_or_else(|error| panic!("case after the grant: expected a create, got {error:?}"))
        .experiment;
    assert!(
        created.experiment_id.starts_with(EXPERIMENT_ID_PREFIX)
            && created.experiment_id.len()
                == EXPERIMENT_ID_PREFIX.len() + EXPERIMENT_ID_SUFFIX_LENGTH,
        "case after the grant: the experiment carries a minted id, got {:?}",
        created.experiment_id
    );

    // The read is the proof the create persisted: every member comes back off the record.
    let read = omni
        .get_experiment(&created.experiment_id)
        .await
        .unwrap_or_else(|error| panic!("case after the grant: expected a read, got {error:?}"));
    assert_eq!(
        read.name, input.name,
        "case after the grant: the read reports the name sent, got {:?}",
        read.name
    );
    assert_eq!(
        read.experiment_arn, created.experiment_arn,
        "case after the grant: the read reports the ARN the create minted, got {:?}",
        read.experiment_arn
    );
    assert_eq!(
        dataset_of(&read).execution_role_arn,
        role_arn,
        "case after the grant: the read reports the execution role sent, got {:?}",
        dataset_of(&read).execution_role_arn
    );
    assert_eq!(
        dataset_of(&read).results_log_group,
        GROUP,
        "case after the grant: the read reports the results log group sent, got {:?}",
        dataset_of(&read).results_log_group
    );
    assert_eq!(
        read.target.service_name, input.target.service_name,
        "case after the grant: the read reports the target sent, got {:?}",
        read.target.service_name
    );
    assert_eq!(
        (read.run_count, read.target_run_count),
        (0, 0),
        "case after the grant: a fresh experiment counts no runs, got {:?}",
        (read.run_count, read.target_run_count)
    );
    assert_eq!(
        read.created_at, read.updated_at,
        "case after the grant: nothing has changed the experiment since it was created, got \
         {:?} and {:?}",
        read.created_at, read.updated_at
    );
    assert!(
        read.experiment_arn.contains(REGION) && read.experiment_arn.contains(&read.experiment_id),
        "case after the grant: the ARN names the signed region and the experiment, got {:?}",
        read.experiment_arn
    );
}

/// A retry under one `clientToken` answers the experiment that token already created rather
/// than minting a second one, and an id the store holds nothing under resolves to the miss
/// every experiment operation reports.
#[tokio::test]
async fn a_retried_create_answers_the_experiment_its_token_created() {
    const GROUP: &str = "/aws/cloudwatch/experiments/idempotent";

    let omni = Omni::new();
    let role_arn = omni
        .create_role(
            "OmniExperimentRetry",
            json!([statement(
                "Allow",
                json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                json!("*"),
            )]),
        )
        .await;
    let mut input = create_input(
        "retried",
        TargetDefinition::Custom(TargetUnitValue {}),
        &role_arn,
        GROUP,
    );
    input.client_token = Some("token-1".to_string());

    let first = omni
        .create_experiment(&input)
        .await
        .unwrap_or_else(|error| panic!("case the first create: expected a create, got {error:?}"))
        .experiment;
    let retried = omni
        .create_experiment(&input)
        .await
        .unwrap_or_else(|error| panic!("case the retry: expected the first experiment, got {error:?}"))
        .experiment;
    assert_eq!(
        retried.experiment_id, first.experiment_id,
        "case the retry: a retry under one token answers the experiment it created, got {:?}",
        retried.experiment_id
    );
    assert_eq!(
        omni.experiments_held(),
        1,
        "case the retry: a retry mints no second experiment, got {} held",
        omni.experiments_held()
    );

    // A create under ANOTHER token is a create of its own.
    input.client_token = Some("token-2".to_string());
    let second = omni
        .create_experiment(&input)
        .await
        .unwrap_or_else(|error| panic!("case another token: expected a create, got {error:?}"))
        .experiment;
    assert_ne!(
        second.experiment_id, first.experiment_id,
        "case another token: a second token mints its own experiment, got {:?}",
        second.experiment_id
    );

    // Each of them reads back, and an id the store holds nothing under does not.
    for experiment_id in [&first.experiment_id, &second.experiment_id] {
        let read = omni
            .get_experiment(experiment_id)
            .await
            .unwrap_or_else(|error| panic!("case {experiment_id}: expected a read, got {error:?}"));
        assert_eq!(
            &read.experiment_id, experiment_id,
            "case {experiment_id}: the read reports the experiment asked for, got {:?}",
            read.experiment_id
        );
    }

    let absent = format!("{EXPERIMENT_ID_PREFIX}{}", "0".repeat(EXPERIMENT_ID_SUFFIX_LENGTH));
    let miss = omni.get_experiment(&absent).await;
    let error = refused("an absent experiment", &miss, 404, "ResourceNotFoundException");
    match error {
        Scaffolded::Modeled(GetExperimentErrorModeled::ResourceNotFoundException(failure)) => {
            assert_eq!(
                failure.message,
                experiment_not_found_message(&absent),
                "case an absent experiment: got {:?}",
                failure.message
            );
            assert_eq!(
                failure.resource_type.as_deref(),
                Some(EXPERIMENT_RESOURCE_TYPE),
                "case an absent experiment: the miss names the kind, got {:?}",
                failure.resource_type
            );
        }
        other => panic!("case an absent experiment: expected the miss, got {other:?}"),
    }
}

/// `ListExperiments` reports the account's experiments NEWEST FIRST, pages them at
/// `maxResults` with a `nextToken` that resumes where the page stopped, applies each filter
/// the request carries, and refuses a token it did not mint.
#[tokio::test]
async fn the_listing_reports_the_experiments_newest_first_and_pages_them() {
    const GROUP: &str = "/aws/cloudwatch/experiments/listed";

    let omni = Omni::new();
    let role_arn = omni
        .create_role(
            "OmniExperimentListing",
            json!([statement(
                "Allow",
                json!([RESULTS_LOG_GROUP_LOOKUP_ACTION]),
                json!("*"),
            )]),
        )
        .await;

    // Created in this order, so the listing must report them in the reverse of it.
    let created_in_order = ["one", "two", "three", "four", "five"];
    let services = ["checkout", "checkout", "search", "search", "payments"];
    let mut ids_in_creation_order = Vec::new();
    for (name, service) in created_in_order.iter().zip(services) {
        let mut input = create_input(
            name,
            TargetDefinition::Custom(TargetUnitValue {}),
            &role_arn,
            GROUP,
        );
        input.target.service_name = service.to_string();
        let created = omni
            .create_experiment(&input)
            .await
            .unwrap_or_else(|error| panic!("setup {name}: expected a create, got {error:?}"))
            .experiment;
        ids_in_creation_order.push(created.experiment_id);
    }
    let newest_first: Vec<String> = ids_in_creation_order.iter().rev().cloned().collect();

    // Paging: each page carries at most `maxResults` summaries, and the pages together are
    // the whole sequence in order.
    for page_size in [1_i32, 2, 5] {
        let case = format!("pages of {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = omni
                .list_experiments(&ListExperimentsInput {
                    max_results: page_size,
                    next_token: token.clone(),
                    ..ListExperimentsInput::default()
                })
                .await
                .unwrap_or_else(|error| panic!("case {case:?}: expected a page, got {error:?}"));
            assert!(
                page.items.len() <= usize::try_from(page_size).expect("a positive page size"),
                "case {case:?}: a page reports at most maxResults summaries, got {}",
                page.items.len()
            );
            walked.extend(page.items.iter().map(|item| item.experiment_id.clone()));
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, newest_first,
            "case {case:?}: the pages together report every experiment newest first, got \
             {walked:?}"
        );
    }

    // Every summary is the experiment the read reports, without the members
    // `ExperimentSummary` does not declare.
    let whole = omni
        .list_experiments(&ListExperimentsInput {
            max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
            ..ListExperimentsInput::default()
        })
        .await
        .unwrap_or_else(|error| panic!("case the whole listing: expected a page, got {error:?}"));
    assert!(
        whole.next_token.is_none(),
        "case the whole listing: a page that reported everything carries no token, got {:?}",
        whole.next_token
    );
    for item in &whole.items {
        let read = omni
            .get_experiment(&item.experiment_id)
            .await
            .unwrap_or_else(|error| {
                panic!("case {:?}: expected a read, got {error:?}", item.experiment_id)
            });
        assert_eq!(
            (
                item.experiment_arn.clone(),
                item.name.clone(),
                item.run_count,
                item.created_at,
            ),
            (
                read.experiment_arn.clone(),
                read.name.clone(),
                read.run_count,
                read.created_at,
            ),
            "case {:?}: the summary reports what the read reports, got {item:?}",
            item.experiment_id
        );
    }

    // The filters, each over the values the store holds: the type every experiment carries,
    // one target service name, and a creation window.
    let epoch = ::aws_smithy_types::DateTime::from_secs(0);
    let far_future = ::aws_smithy_types::DateTime::from_secs(4_102_444_800);
    for (case, request, expected) in [
        (
            "the only experiment type",
            ListExperimentsInput {
                max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
                experiment_type: Some(EXPERIMENT_TYPE.to_string()),
                ..ListExperimentsInput::default()
            },
            newest_first.clone(),
        ),
        (
            "one target service name",
            ListExperimentsInput {
                max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
                target_service_name: Some("search".to_string()),
                ..ListExperimentsInput::default()
            },
            vec![
                ids_in_creation_order[3].clone(),
                ids_in_creation_order[2].clone(),
            ],
        ),
        (
            "a target service name nothing carries",
            ListExperimentsInput {
                max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
                target_service_name: Some("absent".to_string()),
                ..ListExperimentsInput::default()
            },
            Vec::new(),
        ),
        (
            "created after the epoch",
            ListExperimentsInput {
                max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
                created_after: Some(epoch),
                ..ListExperimentsInput::default()
            },
            newest_first.clone(),
        ),
        (
            "created before the epoch",
            ListExperimentsInput {
                max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
                created_before: Some(epoch),
                ..ListExperimentsInput::default()
            },
            Vec::new(),
        ),
        (
            "created inside a window around now",
            ListExperimentsInput {
                max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
                created_after: Some(epoch),
                created_before: Some(far_future),
                ..ListExperimentsInput::default()
            },
            newest_first.clone(),
        ),
    ] {
        let page = omni
            .list_experiments(&request)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected a page, got {error:?}"));
        let reported: Vec<String> = page
            .items
            .iter()
            .map(|item| item.experiment_id.clone())
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }

    // A token this service did not mint for an experiment listing names no resume point.
    let refusal = omni
        .list_experiments(&ListExperimentsInput {
            max_results: DEFAULT_EXPERIMENT_PAGE_SIZE,
            next_token: Some("not-a-token".to_string()),
            ..ListExperimentsInput::default()
        })
        .await;
    let error = refused("a token nothing minted", &refusal, 400, "ValidationException");
    match error {
        Scaffolded::Modeled(ListExperimentsErrorModeled::ValidationException(failure)) => {
            assert_eq!(
                failure.message, INVALID_NEXT_TOKEN_MESSAGE,
                "case a token nothing minted: got {:?}",
                failure.message
            );
        }
        other => panic!("case a token nothing minted: expected the refusal, got {other:?}"),
    }
}
