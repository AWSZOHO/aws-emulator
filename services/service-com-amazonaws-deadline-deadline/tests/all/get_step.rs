// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what `GetStep` reports about the step ITSELF: the facts its
//! job's template declared about it, as opposed to the run its tasks are in.
//!
//! The rules under test:
//!
//! * a step's `description`, the `parameterSpace` its template describes its parameters by —
//!   their names, their types and the expression that associates them — and the
//!   `requiredCapabilities` its `hostRequirements` asks a host for are reported exactly as
//!   the template declared them, and a step whose template declared none of them reports
//!   none;
//! * a declared fact the modeled shape cannot carry (a description past
//!   `StepDescription`'s length, a parameter type outside `StepParameterType`, a chunking
//!   configuration, a capability name or value outside its pattern) is reported as ABSENT
//!   rather than approximated;
//! * every reader of a step agrees about them: a step search reports the same parameter
//!   space the read of that step does, and a job created FROM another job describes its
//!   steps the way the source job's template described them.
//!
//! The harness (`Emulator`) is the one the other suites drive the service with, so these
//! tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Map, Value};

use crate::farm_queue_job::{string_at, Emulator};

/// The longest `description` a step reports: `StepDescription` is `len 1..2048`, from
/// `smithy_query(query="shape", shape="StepDescription")`.
const MAX_STEP_DESCRIPTION: usize = 2048;

/// The longest combination expression a parameter space reports: `CombinationExpression` is
/// `len 1..1280`, from `smithy_query(query="shape", shape="ParameterSpace")`.
const MAX_COMBINATION_EXPRESSION: usize = 1280;

fn jobs_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs")
}

/// An Open Job Description job template declaring `steps`, written in JSON.
fn template(name: &str, steps: Vec<Value>) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// One step declaration and the facts a read of that step must report for it.
struct Case {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The step's name in the template, which is also how the row is found again.
    name: String,
    /// The step as the template declares it, beside its name.
    declared: Map<String, Value>,
    /// The `description` the read must report, or `None` for a step that reports none.
    description: Option<String>,
    /// The `parameterSpace` the read must report, or `None` for a step that reports none.
    parameter_space: Option<Value>,
    /// The `requiredCapabilities` the read must report, or `None` for one that reports none.
    required_capabilities: Option<Value>,
}

impl Case {
    /// A row whose step declares `declared` beside its name.
    fn new(case: &'static str, declared: Value) -> Self {
        let members = match declared {
            Value::Object(members) => members,
            other => panic!("case {case:?}: a step declaration is an object, got {other}"),
        };
        Self {
            case,
            // The step name is the case, so a summary read back names the row it belongs
            // to; `StepName` is `len 1..512`, which every case name here is.
            name: case.to_string(),
            declared: members,
            description: None,
            parameter_space: None,
            required_capabilities: None,
        }
    }

    fn reports_description(mut self, description: String) -> Self {
        self.description = Some(description);
        self
    }

    fn reports_parameter_space(mut self, space: Value) -> Self {
        self.parameter_space = Some(space);
        self
    }

    fn reports_required_capabilities(mut self, capabilities: Value) -> Self {
        self.required_capabilities = Some(capabilities);
        self
    }

    /// The step as it goes into the template: the declaration with the row's name and a
    /// script, which is what makes it a step a worker could run.
    fn declaration(&self) -> Value {
        let mut step = self.declared.clone();
        step.insert("name".to_string(), json!(self.name));
        step.insert(
            "script".to_string(),
            json!({"actions": {"onRun": {"command": "echo"}}}),
        );
        Value::Object(step)
    }
}

/// The rows: one step declaration per form a template can state these facts in, and per form
/// the modeled shapes cannot carry.
///
/// The capability names are written the way a host requirement is written — the modeled
/// `^([a-zA-Z][a-zA-Z0-9]{0,63}:)?amount(\.[a-zA-Z][a-zA-Z0-9]{0,63})+$`, and the `attr` form
/// for an attribute (`smithy_query(query="shape", shape="StepAmountCapability")`).
fn cases() -> Vec<Case> {
    let longest_description = "d".repeat(MAX_STEP_DESCRIPTION);
    let over_long_description = "d".repeat(MAX_STEP_DESCRIPTION + 1);
    let longest_combination = "F".repeat(MAX_COMBINATION_EXPRESSION);
    let over_long_combination = "F".repeat(MAX_COMBINATION_EXPRESSION + 1);
    let frame_and_layer = json!([
        {"name": "Frame", "type": "INT", "range": "1-3"},
        {"name": "Layer", "type": "STRING", "range": ["bg", "fg"]},
    ]);
    let frame_and_layer_reported = json!({
        "parameters": [
            {"name": "Frame", "type": "INT"},
            {"name": "Layer", "type": "STRING"},
        ],
    });

    vec![
        Case::new("a step declaring nothing about itself", json!({})),
        Case::new("a described step", json!({"description": "Renders the frames."}))
            .reports_description("Renders the frames.".to_string()),
        Case::new(
            "a description at the modeled maximum",
            json!({"description": longest_description}),
        )
        .reports_description(longest_description.clone()),
        Case::new(
            "a description one past the modeled maximum",
            json!({"description": over_long_description}),
        ),
        Case::new(
            "a parameter space of two parameters",
            json!({"parameterSpace": {"taskParameterDefinitions": frame_and_layer}}),
        )
        .reports_parameter_space(frame_and_layer_reported.clone()),
        Case::new(
            "a parameter space with a combination expression",
            json!({
                "parameterSpace": {
                    "taskParameterDefinitions": frame_and_layer,
                    "combination": "Frame * Layer",
                },
            }),
        )
        .reports_parameter_space(json!({
            "parameters": [
                {"name": "Frame", "type": "INT"},
                {"name": "Layer", "type": "STRING"},
            ],
            "combination": "Frame * Layer",
        })),
        Case::new(
            "a combination expression at the modeled maximum",
            json!({
                "parameterSpace": {
                    "taskParameterDefinitions": [{"name": "Frame", "type": "INT", "range": "1-2"}],
                    "combination": longest_combination,
                },
            }),
        )
        .reports_parameter_space(json!({
            "parameters": [{"name": "Frame", "type": "INT"}],
            "combination": longest_combination,
        })),
        Case::new(
            "a combination expression one past the modeled maximum",
            json!({
                "parameterSpace": {
                    "taskParameterDefinitions": [{"name": "Frame", "type": "INT", "range": "1-2"}],
                    "combination": over_long_combination,
                },
            }),
        ),
        Case::new(
            "a FLOAT and a PATH parameter",
            json!({
                "parameterSpace": {
                    "taskParameterDefinitions": [
                        {"name": "Scale", "type": "FLOAT", "range": ["0.5", "1.0"]},
                        {"name": "Scene", "type": "PATH", "range": ["/assets/a.usd"]},
                    ],
                },
            }),
        )
        .reports_parameter_space(json!({
            "parameters": [
                {"name": "Scale", "type": "FLOAT"},
                {"name": "Scene", "type": "PATH"},
            ],
        })),
        Case::new(
            "a parameter typed outside the modeled enum",
            json!({
                "parameterSpace": {
                    "taskParameterDefinitions": [
                        {"name": "Palette", "type": "COLOR", "range": ["warm"]},
                    ],
                },
            }),
        ),
        Case::new(
            "a chunked parameter",
            json!({
                "parameterSpace": {
                    "taskParameterDefinitions": [
                        {
                            "name": "Frame",
                            "type": "INT",
                            "range": "1-8",
                            "chunks": {"defaultTaskCount": 4},
                        },
                    ],
                },
            }),
        ),
        Case::new(
            "host requirements of attributes and amounts",
            json!({
                "hostRequirements": {
                    "attributes": [
                        {"name": "attr.worker.os.family", "anyOf": ["linux"]},
                        {"name": "attr.worker.renderer", "allOf": ["blender", "nuke"]},
                    ],
                    "amounts": [
                        {"name": "amount.worker.vcpu", "min": 4, "max": 8},
                        {"name": "amount.worker.gpu", "value": 1},
                    ],
                },
            }),
        )
        .reports_required_capabilities(json!({
            "attributes": [
                {"name": "attr.worker.os.family", "anyOf": ["linux"]},
                {"name": "attr.worker.renderer", "allOf": ["blender", "nuke"]},
            ],
            "amounts": [
                {"name": "amount.worker.vcpu", "min": 4.0, "max": 8.0},
                {"name": "amount.worker.gpu", "value": 1.0},
            ],
        })),
        Case::new(
            "a vendor-prefixed capability name",
            json!({
                "hostRequirements": {
                    "attributes": [{"name": "acme:attr.gpu.driver", "anyOf": ["open_570-1"]}],
                    "amounts": [{"name": "acme:amount.license.seats", "min": 2}],
                },
            }),
        )
        .reports_required_capabilities(json!({
            "attributes": [{"name": "acme:attr.gpu.driver", "anyOf": ["open_570-1"]}],
            "amounts": [{"name": "acme:amount.license.seats", "min": 2.0}],
        })),
        Case::new(
            "host requirements of amounts only",
            json!({
                "hostRequirements": {
                    "amounts": [{"name": "amount.worker.memory", "min": 2048}],
                },
            }),
        )
        .reports_required_capabilities(json!({
            "attributes": [],
            "amounts": [{"name": "amount.worker.memory", "min": 2048.0}],
        })),
        Case::new(
            "a capability named outside the modeled pattern",
            json!({
                "hostRequirements": {
                    "attributes": [{"name": "os.family", "anyOf": ["linux"]}],
                },
            }),
        ),
        Case::new(
            "an attribute value outside the modeled pattern",
            json!({
                "hostRequirements": {
                    "attributes": [{"name": "attr.worker.os.family", "anyOf": ["li nux"]}],
                },
            }),
        ),
        Case::new(
            "every declared fact at once",
            json!({
                "description": "Composites the rendered frames.",
                "parameterSpace": {"taskParameterDefinitions": frame_and_layer},
                "hostRequirements": {
                    "amounts": [{"name": "amount.worker.vcpu", "min": 2}],
                },
            }),
        )
        .reports_description("Composites the rendered frames.".to_string())
        .reports_parameter_space(frame_and_layer_reported)
        .reports_required_capabilities(json!({
            "attributes": [],
            "amounts": [{"name": "amount.worker.vcpu", "min": 2.0}],
        })),
    ]
}

/// `value` with every JSON number rendered as its `f64`.
///
/// A capability's `min`/`max`/`value` are `Double` on the wire, so a bound of four compares
/// equal whether it is written `4` or `4.0`.
fn doubles(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64().unwrap_or_default()),
        Value::Array(items) => Value::Array(items.iter().map(doubles).collect()),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, member)| (name.clone(), doubles(member)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Assert that `document` reports `expected` for `member`, where `None` is a member the
/// document must leave out.
fn assert_member(case: &str, what: &str, document: &Value, member: &str, expected: Option<&Value>) {
    let actual = document.get(member);
    match expected {
        Some(expected) => assert_eq!(
            actual.map(doubles),
            Some(doubles(expected)),
            "case {case:?}: expected {what} to report {member} as {expected}, got {actual:?}"
        ),
        None => assert!(
            actual.is_none_or(Value::is_null),
            "case {case:?}: expected {what} to report no {member}, got {actual:?}"
        ),
    }
}

/// Assert that `document` reports every declared fact `case` states.
fn assert_declared_facts(case: &Case, what: &str, document: &Value) {
    let description = case.description.as_ref().map(|text| json!(text));
    assert_member(
        case.case,
        what,
        document,
        "description",
        description.as_ref(),
    );
    assert_member(
        case.case,
        what,
        document,
        "parameterSpace",
        case.parameter_space.as_ref(),
    );
    assert_member(
        case.case,
        what,
        document,
        "requiredCapabilities",
        case.required_capabilities.as_ref(),
    );
}

/// A farm and a queue to create the jobs of one test under.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        Self {
            emulator,
            farm_id,
            queue_id,
        }
    }

    /// Create a job from the template declaring `steps` and return its id.
    async fn job(&self, name: &str, steps: Vec<Value>) -> String {
        let (status, created) = self
            .emulator
            .post(
                &jobs_path(&self.farm_id, &self.queue_id),
                json!({
                    "template": template(name, steps),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateJob {name:?}: expected 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// The step ids of `job_id`, in declared order, from `ListSteps`.
    async fn step_ids(&self, what: &str, job_id: &str) -> Vec<String> {
        let (status, body) = self
            .emulator
            .get(&format!(
                "{}/{job_id}/steps?maxResults=100",
                jobs_path(&self.farm_id, &self.queue_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "{what}: expected ListSteps to answer 200, got {status} with {body}"
        );
        body["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("{what}: expected a steps list in {body}"))
            .iter()
            .map(|summary| string_at(summary, "stepId"))
            .collect()
    }

    /// `GetStep` for one step, which must succeed.
    async fn get_step(&self, what: &str, job_id: &str, step_id: &str) -> Value {
        let (status, body) = self
            .emulator
            .get(&format!(
                "{}/{job_id}/steps/{step_id}",
                jobs_path(&self.farm_id, &self.queue_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "{what}: expected GetStep to answer 200, got {status} with {body}"
        );
        body
    }

    /// One `SearchSteps` over the steps of `job_id`, which must succeed.
    async fn search_steps(&self, what: &str, job_id: &str) -> Value {
        let (status, body) = self
            .emulator
            .post(
                &format!("/2023-10-12/farms/{}/search/steps", self.farm_id),
                json!({
                    "queueIds": [self.queue_id],
                    "jobId": job_id,
                    "itemOffset": 0,
                    "pageSize": 100,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "{what}: expected SearchSteps to answer 200, got {status} with {body}"
        );
        body
    }
}

/// The rows a job of every case declares, and the steps that job holds, in declared order.
async fn declared_job(fixture: &Fixture, name: &str, cases: &[Case]) -> (String, Vec<String>) {
    let job_id = fixture
        .job(name, cases.iter().map(Case::declaration).collect())
        .await;
    let step_ids = fixture.step_ids(name, &job_id).await;
    assert_eq!(
        step_ids.len(),
        cases.len(),
        "{name}: expected one step per declared step, got {step_ids:?}"
    );
    (job_id, step_ids)
}

#[tokio::test]
async fn a_step_reports_the_facts_its_template_declared_about_it() {
    let fixture = Fixture::new("declared-facts").await;
    let cases = cases();
    let (job_id, step_ids) = declared_job(&fixture, "declared-facts", &cases).await;

    for (case, step_id) in cases.iter().zip(step_ids.iter()) {
        let document = fixture.get_step(case.case, &job_id, step_id).await;
        assert_eq!(
            string_at(&document, "name"),
            case.name,
            "case {:?}: expected the read of the step this row declared, got {document}",
            case.case
        );
        assert_declared_facts(case, "the read of the step", &document);
    }
}

#[tokio::test]
async fn a_step_search_reports_the_declared_parameter_space_the_read_reports() {
    let fixture = Fixture::new("searched-space").await;
    // The rows that describe a parameter space at all, plus the ones that describe one the
    // modeled shape cannot carry: a search has to agree with the read about both.
    let cases: Vec<Case> = cases()
        .into_iter()
        .filter(|case| case.declared.contains_key("parameterSpace"))
        .collect();
    let (job_id, _) = declared_job(&fixture, "searched-space", &cases).await;

    let answer = fixture.search_steps("searched-space", &job_id).await;
    let summaries = answer["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a steps list in {answer}"));
    assert_eq!(
        summaries.len(),
        cases.len(),
        "expected the search to report every step of the job, got {answer}"
    );
    for (case, summary) in cases.iter().zip(summaries.iter()) {
        assert_eq!(
            string_at(summary, "name"),
            case.name,
            "case {:?}: expected the searched step this row declared, got {summary}",
            case.case
        );
        assert_member(
            case.case,
            "the searched step",
            summary,
            "parameterSpace",
            case.parameter_space.as_ref(),
        );
    }
}

#[tokio::test]
async fn a_job_created_from_another_job_describes_its_steps_the_same_way() {
    let fixture = Fixture::new("copied-facts").await;
    // The rows that declare something to carry over: a copy of a step that describes
    // nothing would say nothing about whether the description travelled.
    let cases: Vec<Case> = cases()
        .into_iter()
        .filter(|case| {
            case.description.is_some()
                || case.parameter_space.is_some()
                || case.required_capabilities.is_some()
        })
        .collect();
    let (source, _) = declared_job(&fixture, "copied-facts", &cases).await;

    let (status, created) = fixture
        .emulator
        .post(
            &jobs_path(&fixture.farm_id, &fixture.queue_id),
            json!({"priority": 25, "sourceJobId": source}),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateJob from a source job: expected 200, got {status} with {created}"
    );
    let copy = string_at(&created, "jobId");
    let step_ids = fixture.step_ids("the copied job", &copy).await;
    assert_eq!(
        step_ids.len(),
        cases.len(),
        "expected the copy to hold the source job's steps, got {step_ids:?}"
    );

    for (case, step_id) in cases.iter().zip(step_ids.iter()) {
        let document = fixture.get_step(case.case, &copy, step_id).await;
        assert_declared_facts(case, "the read of the copied step", &document);
    }
}
