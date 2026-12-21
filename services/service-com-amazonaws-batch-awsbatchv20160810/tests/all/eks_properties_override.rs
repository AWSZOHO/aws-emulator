// SPDX-License-Identifier: CC0-1.0

//! What a submit's `eksPropertiesOverride` leaves on the job it creates, end to end.
//!
//! RULE: **`SubmitJob$eksPropertiesOverride` is applied OVER the Kubernetes pod the job
//! definition registered — each member it states replaces that container's, each member it
//! leaves out stays as the definition registered it, and the collections keyed by a name (the
//! pod's containers, a container's environment variables, the pod metadata's labels) are merged
//! entry-wise by that key — and the merged pod is what `DescribeJobs` reports for the submitted
//! job.** The override is per submission, so the registered definition is left exactly as it
//! was and a second submit of the same definition is merged over the registered pod again
//! rather than over the first submit's.
//!
//! Sources: `smithy_query(query="shape",shape="EksPropertiesOverride,EksPodPropertiesOverride,
//! EksContainerOverride")` for the members and their reading ("a pointer to the container that
//! you want to override. The name must match a unique container name that you wish to override";
//! "you can add new environment variables, which are added to the container at launch. Or, you
//! can override the existing environment variables from the Docker image or the job
//! definition"), and `smithy_query(query="operation",operation="DescribeJobs")` for
//! `JobDetail$eksProperties`, the member the merged pod is read back through.
//!
//! The rows differ along what the override states: the container member it replaces, a variable
//! of a name the definition registered against one it adds, a label of each kind, and an
//! override that states nothing at all.

use serde_json::{json, Value};

use crate::job_lifecycle::{batch_service_role, describe_job, job_queue, Batch};

/// The container the job definition registers, by name.
const CONTAINER: &str = "main";

/// The image that container is registered with, and [`OVERRIDDEN_IMAGE`] the one a submit
/// overrides it with.
const REGISTERED_IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2";

/// See [`REGISTERED_IMAGE`].
const OVERRIDDEN_IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The Kubernetes pod the job definition registers: one container with an image, a command, one
/// environment variable and one resource request, under pod metadata carrying one label.
fn registered_pod() -> Value {
    json!({
        "podProperties": {
            "serviceAccountName": "batch",
            "metadata": {"labels": {"team": "sim2real"}},
            "containers": [{
                "name": CONTAINER,
                "image": REGISTERED_IMAGE,
                "command": ["sleep"],
                "args": ["60"],
                "env": [{"name": "REGISTERED", "value": "definition"}],
                "resources": {"limits": {"cpu": "1", "memory": "512Mi"}},
            }],
        }
    })
}

/// An Amazon EKS job definition called `name` carrying [`registered_pod`]; answers its ARN.
async fn eks_job_definition(batch: &Batch, name: &str) -> String {
    let body = batch
        .ok(
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": name,
                "type": "container",
                "eksProperties": registered_pod(),
            }),
        )
        .await;
    body["jobDefinitionArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A compute environment Batch orchestrates with Amazon EKS, and a queue over it; answers the
/// queue's ARN.
///
/// The cluster the configuration names is not held by anything in this suite: nothing about it
/// is judged where there is no Amazon EKS to ask (the cross-service binding is pinned in
/// `core/router/tests/all/batch_eks_compute_environment_cluster_binding.rs`), and what this
/// suite is about is the pod a submit leaves on its job.
async fn eks_queue(batch: &Batch, name: &str) -> String {
    let environment = batch
        .ok(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": format!("{name}-ce"),
                "type": "MANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "eksConfiguration": {
                    "eksClusterArn": format!(
                        "arn:aws:eks:us-east-1:{}:cluster/{name}",
                        engine::EMULATOR_ACCOUNT_ID
                    ),
                    "kubernetesNamespace": "batch-jobs",
                },
                "computeResources": {
                    "type": "EC2",
                    "maxvCpus": 16,
                    "subnets": ["subnet-eks"],
                    "securityGroupIds": ["sg-eks"],
                },
            }),
        )
        .await;
    let environment = environment["computeEnvironmentArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    job_queue(batch, &format!("{name}-queue"), &environment).await
}

/// The one container of the pod a described job reports.
fn described_container(case: &str, job: &Value) -> Value {
    let containers = job
        .pointer("/eksProperties/podProperties/containers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        containers.len(),
        1,
        "case {case}: expected the described job to report one pod container, got {job}"
    );
    containers[0].clone()
}

/// The environment variables of that container, as `(name, value)` pairs.
fn variables(container: &Value) -> Vec<(String, String)> {
    container["env"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|variable| {
            (
                variable["name"].as_str().unwrap_or_default().to_string(),
                variable["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One row: the override a submit carries, and what the job then reports.
struct Row {
    case: &'static str,
    /// The `eksPropertiesOverride` the submit carries, or `None` for a submit that states none.
    overrides: Option<Value>,
    /// The image the described job's container must report.
    image: &'static str,
    /// The command it must report.
    command: Vec<&'static str>,
    /// The environment variables it must report, in order.
    variables: Vec<(&'static str, &'static str)>,
    /// The pod metadata labels the job must report.
    labels: Value,
}

/// RULE: see this module's note — the override replaces what it states, leaves what it does not
/// alone, and merges the keyed collections entry-wise; the merged pod is what `DescribeJobs`
/// reports.
#[tokio::test]
async fn an_eks_properties_override_merges_over_the_registered_pod() {
    let batch = Batch::new();
    let queue = eks_queue(&batch, "pods").await;
    let definition = eks_job_definition(&batch, "eks-pod").await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a submit that states no override",
            overrides: None,
            image: REGISTERED_IMAGE,
            command: vec!["sleep"],
            variables: vec![("REGISTERED", "definition")],
            labels: json!({"team": "sim2real"}),
        },
        Row {
            case: "an override of the container's image alone",
            overrides: Some(json!({
                "podProperties": {"containers": [{"name": CONTAINER, "image": OVERRIDDEN_IMAGE}]}
            })),
            image: OVERRIDDEN_IMAGE,
            command: vec!["sleep"],
            variables: vec![("REGISTERED", "definition")],
            labels: json!({"team": "sim2real"}),
        },
        Row {
            case: "an override of the command and a variable the definition does not carry",
            overrides: Some(json!({
                "podProperties": {"containers": [{
                    "name": CONTAINER,
                    "command": ["echo", "overridden"],
                    "env": [{"name": "SUBMITTED", "value": "override"}],
                }]}
            })),
            image: REGISTERED_IMAGE,
            command: vec!["echo", "overridden"],
            variables: vec![("REGISTERED", "definition"), ("SUBMITTED", "override")],
            labels: json!({"team": "sim2real"}),
        },
        Row {
            case: "an override of a variable the definition does carry",
            overrides: Some(json!({
                "podProperties": {"containers": [{
                    "name": CONTAINER,
                    "env": [{"name": "REGISTERED", "value": "override"}],
                }]}
            })),
            image: REGISTERED_IMAGE,
            command: vec!["sleep"],
            variables: vec![("REGISTERED", "override")],
            labels: json!({"team": "sim2real"}),
        },
        Row {
            case: "an override of one pod label beside another the definition carries",
            overrides: Some(json!({
                "podProperties": {"metadata": {"labels": {"origin": "override"}}}
            })),
            image: REGISTERED_IMAGE,
            command: vec!["sleep"],
            variables: vec![("REGISTERED", "definition")],
            labels: json!({"origin": "override", "team": "sim2real"}),
        },
        Row {
            case: "an override of a label of the same key",
            overrides: Some(json!({
                "podProperties": {"metadata": {"labels": {"team": "override"}}}
            })),
            image: REGISTERED_IMAGE,
            command: vec!["sleep"],
            variables: vec![("REGISTERED", "definition")],
            labels: json!({"team": "override"}),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let mut submit = json!({
            "jobName": format!("pod-job-{index}"),
            "jobQueue": &queue,
            "jobDefinition": &definition,
        });
        if let Some(overrides) = row.overrides.as_ref() {
            submit["eksPropertiesOverride"] = overrides.clone();
        }
        let submitted = batch.ok("/v1/submitjob", submit).await;
        let job_id = submitted["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a jobId in {submitted}", row.case));

        let job = describe_job(&batch, job_id).await;
        let container = described_container(row.case, &job);
        assert_eq!(
            container["image"].as_str(),
            Some(row.image),
            "case {}: expected the image {:?}, got {container}",
            row.case,
            row.image
        );
        assert_eq!(
            container["command"],
            json!(row.command),
            "case {}: expected the command {:?}, got {container}",
            row.case,
            row.command
        );
        let reported = variables(&container);
        let expected: Vec<(String, String)> = row
            .variables
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {}: expected the variables {expected:?}, got {reported:?}",
            row.case
        );
        assert_eq!(
            job.pointer("/eksProperties/podProperties/metadata/labels")
                .cloned()
                .unwrap_or(Value::Null),
            row.labels,
            "case {}: expected the labels {}, got {job}",
            row.case,
            row.labels
        );
        // The members the override never states stay as the definition registered them, and the
        // collections a read materialises come back present and empty.
        assert_eq!(
            job.pointer("/eksProperties/podProperties/serviceAccountName")
                .and_then(Value::as_str),
            Some("batch"),
            "case {}: expected the registered serviceAccountName, got {job}",
            row.case
        );
        assert_eq!(
            container["args"],
            json!(["60"]),
            "case {}: expected the registered args, got {container}",
            row.case
        );
        assert_eq!(
            job.pointer("/eksProperties/podProperties/initContainers")
                .cloned()
                .unwrap_or(Value::Null),
            json!([]),
            "case {}: expected an empty initContainers list, got {job}",
            row.case
        );
    }

    // The registered definition is untouched by every submit above: an override is per
    // submission, so a read of the definition still reports the pod it was registered with.
    let described = batch
        .ok(
            "/v1/describejobdefinitions",
            json!({"jobDefinitions": [definition.clone()]}),
        )
        .await;
    assert_eq!(
        described
            .pointer("/jobDefinitions/0/eksProperties/podProperties/containers/0/image")
            .and_then(Value::as_str),
        Some(REGISTERED_IMAGE),
        "case the registered definition: expected the pod as registered, got {described}"
    );
}
