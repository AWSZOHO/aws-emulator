// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the facts a job's own TEMPLATE declares about the job: its
//! `description` and the values its job parameters run with.
//!
//! The rules under test:
//!
//! * a job's `description` is the one its template declares, and `descriptionOverride` is
//!   "a custom description to override the job description derived from the job template"
//!   (`smithy_query(query="doc", shape="CreateJobRequest", member="descriptionOverride")`),
//!   so the override stands only where the request carries one;
//! * a job's `parameters` are the values the request supplied OVER the `default` each
//!   parameter the template declares runs with where the request supplied none, each carried
//!   as the `JobParameter` member its declared type names — `INT`/`FLOAT`/`STRING`/`PATH` to
//!   `int`/`float`/`string`/`path` (`smithy_query(query="shape", shape="JobParameter")`).
//!
//! The rows of each table differ along what those rules generalise over: the language the
//! template is written in, whether the request overrides the description, whether it supplies
//! a parameter the template declares and one it does not, the declared type of each
//! parameter, and a declared parameter with no default at all.
//!
//! Every assertion is driven through a request on the harness the other suites use, so
//! routing, deserialization, constraint validation, the handler and serialization all run,
//! exactly as the router does in production.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};

/// An Open Job Description job template as JSON, carrying whatever `declared` says about the
/// job beside the one step every row declares.
fn json_template(name: &str, declared: Value) -> String {
    let mut document = json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [{
            "name": "Render",
            "script": {"actions": {"onRun": {"command": "echo"}}},
        }],
    });
    if let (Some(document), Some(declared)) = (document.as_object_mut(), declared.as_object()) {
        for (member, value) in declared {
            document.insert(member.clone(), value.clone());
        }
    }
    document.to_string()
}

/// The `parameters` of a read job, in an order a comparison does not depend on: each name
/// mapped to the union member it is carried in and the value under it.
fn parameters_of(job: &Value) -> BTreeMap<String, (String, Value)> {
    job.get("parameters")
        .and_then(Value::as_object)
        .map(|parameters| {
            parameters
                .iter()
                .filter_map(|(name, value)| {
                    let (member, carried) = value.as_object()?.iter().next()?;
                    Some((name.clone(), (member.clone(), carried.clone())))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The expected form of [`parameters_of`] for `declared`: each name with the union member and
/// the value it is carried as.
fn expected_parameters(declared: &[(&str, &str, &str)]) -> BTreeMap<String, (String, Value)> {
    declared
        .iter()
        .map(|(name, member, value)| {
            (
                (*name).to_string(),
                ((*member).to_string(), json!(*value)),
            )
        })
        .collect()
}

/// One row of the parameter table: the case, the `CreateJob` request it makes, and the
/// parameters the job must then report, each as its name, the `JobParameter` member it is
/// carried in and the value under it.
type ParameterCase = (&'static str, Value, Vec<(&'static str, &'static str, &'static str)>);

/// Create a job from `request` under `farm_id`/`queue_id` and read it back, which must
/// succeed.
async fn created_job(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    request: Value,
) -> Value {
    let jobs_path = format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs");
    let (status, created) = emulator.post(&jobs_path, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateJob to answer 200, got {status} with {created}"
    );
    let job_id = string_at(&created, "jobId");
    let (status, job) = emulator.get(&format!("{jobs_path}/{job_id}")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
    );
    job
}

#[tokio::test]
async fn a_job_reports_the_description_its_template_declares_unless_the_request_overrides_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("declared descriptions").await;
    let queue_id = emulator.queue(&farm_id, "declared descriptions").await;

    // The rule: the description a read of the job reports is the request's override where it
    // carries one, and otherwise the one the job's own template declared.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a JSON template declaring a description",
            json!({
                "priority": 50,
                "template": json_template("declared", json!({"description": "renders one frame"})),
                "templateType": "JSON",
            }),
            Some("renders one frame"),
        ),
        (
            "the same template written in YAML",
            json!({
                "priority": 50,
                "template": "specificationVersion: jobtemplate-2023-09\nname: yaml\ndescription: renders the whole sequence\nsteps:\n  - name: Render\n    script:\n      actions:\n        onRun:\n          command: echo\n",
                "templateType": "YAML",
            }),
            Some("renders the whole sequence"),
        ),
        (
            "a request overriding the declared description",
            json!({
                "priority": 50,
                "template": json_template("overridden", json!({"description": "from the template"})),
                "templateType": "JSON",
                "descriptionOverride": "from the request",
            }),
            Some("from the request"),
        ),
        (
            "an override for a template that declares none",
            json!({
                "priority": 50,
                "template": json_template("only-the-override", json!({})),
                "templateType": "JSON",
                "descriptionOverride": "only the override",
            }),
            Some("only the override"),
        ),
        (
            "a template declaring none, with no override",
            json!({
                "priority": 50,
                "template": json_template("undescribed", json!({})),
                "templateType": "JSON",
            }),
            None,
        ),
        (
            // `JobDescriptionOverride` is `len 0..2048` while a read reports
            // `JobDescription`, `len 1..2048`, so the empty string overrides nothing.
            "an empty override over a declared description",
            json!({
                "priority": 50,
                "template": json_template("empty-override", json!({"description": "still described"})),
                "templateType": "JSON",
                "descriptionOverride": "",
            }),
            Some("still described"),
        ),
    ];

    for (case, request, expected) in cases {
        let job = created_job(&emulator, case, &farm_id, &queue_id, request).await;
        assert_eq!(
            job.get("description").and_then(Value::as_str),
            expected,
            "case {case:?}: expected description {expected:?}, got {job}"
        );
    }
}

#[tokio::test]
async fn a_job_runs_with_the_parameter_values_its_template_declares_defaults_for() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("declared parameters").await;
    let queue_id = emulator.queue(&farm_id, "declared parameters").await;

    // The rule: the parameters a read of the job reports are the request's values over the
    // defaults the template declares. The rows differ along the declared types, a definition
    // with no default, a value the request supplies for a declared parameter and one for a
    // parameter the template never declared.
    let cases: Vec<ParameterCase> = vec![
        (
            "a string and an integer default",
            json!({
                "priority": 50,
                "template": json_template(
                    "defaults",
                    json!({"parameterDefinitions": [
                        {"name": "Greeting", "type": "STRING", "default": "hello"},
                        {"name": "FrameCount", "type": "INT", "default": 2},
                    ]}),
                ),
                "templateType": "JSON",
            }),
            vec![("Greeting", "string", "hello"), ("FrameCount", "int", "2")],
        ),
        (
            "every declared type, each with a default",
            json!({
                "priority": 50,
                "template": json_template(
                    "every-type",
                    json!({"parameterDefinitions": [
                        {"name": "Scene", "type": "STRING", "default": "kitchen"},
                        {"name": "Output", "type": "PATH", "default": "/mnt/out"},
                        {"name": "Frames", "type": "INT", "default": 12},
                        {"name": "Scale", "type": "FLOAT", "default": "0.5"},
                    ]}),
                ),
                "templateType": "JSON",
            }),
            vec![
                ("Scene", "string", "kitchen"),
                ("Output", "path", "/mnt/out"),
                ("Frames", "int", "12"),
                ("Scale", "float", "0.5"),
            ],
        ),
        (
            "a request value over one default, beside a parameter the template never declared",
            json!({
                "priority": 50,
                "template": json_template(
                    "supplied",
                    json!({"parameterDefinitions": [
                        {"name": "Greeting", "type": "STRING", "default": "hello"},
                        {"name": "FrameCount", "type": "INT", "default": 2},
                    ]}),
                ),
                "templateType": "JSON",
                "parameters": {
                    "Greeting": {"string": "goodbye"},
                    "Quality": {"string": "high"},
                },
            }),
            vec![
                ("Greeting", "string", "goodbye"),
                ("FrameCount", "int", "2"),
                ("Quality", "string", "high"),
            ],
        ),
        (
            "a declared parameter with no default at all",
            json!({
                "priority": 50,
                "template": json_template(
                    "no-default",
                    json!({"parameterDefinitions": [
                        {"name": "Greeting", "type": "STRING"},
                        {"name": "FrameCount", "type": "INT", "default": 4},
                    ]}),
                ),
                "templateType": "JSON",
            }),
            vec![("FrameCount", "int", "4")],
        ),
        (
            "a YAML template declaring a default",
            json!({
                "priority": 50,
                "template": "specificationVersion: jobtemplate-2023-09\nname: yaml-defaults\nparameterDefinitions:\n  - name: Greeting\n    type: STRING\n    default: hola\nsteps:\n  - name: Render\n    script:\n      actions:\n        onRun:\n          command: echo\n",
                "templateType": "YAML",
            }),
            vec![("Greeting", "string", "hola")],
        ),
        (
            "a template declaring no parameters, and a request supplying none",
            json!({
                "priority": 50,
                "template": json_template("bare", json!({})),
                "templateType": "JSON",
            }),
            vec![],
        ),
    ];

    for (case, request, declared) in cases {
        let job = created_job(&emulator, case, &farm_id, &queue_id, request).await;
        let expected = expected_parameters(&declared);
        let actual = parameters_of(&job);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the resolved job parameters {expected:?}, got {actual:?} \
             in {job}"
        );
        // A job that runs with no parameter at all reports the member as absent rather than
        // as an empty map: there is nothing to report for it.
        if declared.is_empty() {
            assert!(
                job.get("parameters").is_none(),
                "case {case:?}: expected no parameters member at all, got {job}"
            );
        }
    }
}
