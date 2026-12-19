// SPDX-License-Identifier: CC0-1.0

//! A step that evaluates a Glue data quality ruleset over its own frame, end to end over the
//! wire.
//!
//! THE RULE: a cluster whose release installs Spark installs that engine's Python runtime, and
//! that runtime carries the Glue Data Quality library beside the `pyspark` package — so a
//! `spark-submit` of a program that imports it finds it. What an evaluation it performs
//! produces is real: the ruleset's rules are DECIDED over the frame's own rows, and the result
//! is PUBLISHED to AWS Glue under the evaluation context the program named, so the `ResultId`
//! it answers with is a result Glue's own reads resolve — keyed by that context, and reported
//! with the per-rule answers and the metrics the checks measured. A rule whose truth those rows
//! cannot decide FAILS the step carrying that error rather than passing it, and publishes
//! nothing.
//!
//! The rows differ along what the rule generalises over: which release the cluster runs (an
//! `emr-<major>.<minor>.<patch>` release bundling the ecosystem and one of the Spark-only
//! family), which rule types the ruleset declares (a count of rows, a count of columns, a fixed
//! completeness and uniqueness, those two under a condition, a count of distinct values, a
//! condition on the values, a span and a set), how many rules it declares, whether the frame
//! satisfies them, whether a column holds a missing or a repeated value, how the evaluation
//! context is named, and whether the ruleset is one no rule can be decided out of at all — a
//! rule type this runtime does not read, a rule truncated before its operand, one naming a
//! column the frame does not declare, text declaring no rule list, a list left unterminated,
//! one nested past what the reading follows, and one longer than it reads.
//!
//! Every call drives the real HTTP path through the router's `dispatch`, against one emulator
//! carrying Amazon EMR, AWS Glue and Amazon S3 over one shared engine
//! (`crate::glue_metastore_steps::Pairing`): the program that runs is the object Amazon S3
//! holds, and every result is read back through Glue's own data quality reads rather than out
//! of any service's state.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::glue_metastore_steps::{command_step, Pairing};
use crate::job_flow_lifecycle::{at, INSTANCE_PROFILE, SERVICE_ROLE};

/// The bucket this suite's program and its reports live in.
const BUCKET: &str = "emr-data-quality-evaluations";

/// Where the program itself is.
const PROGRAM_KEY: &str = "programs/evaluate.py";

/// How long a poll for a cluster or a step keeps asking: far above the spans this service owes
/// a cluster coming up (two phases of 3 s), a step's own run and one application run, so a
/// loaded host delays a wait rather than failing it. The condition is POLLED, so a wait that is
/// over costs nothing.
const SETTLE_BUDGET: Duration = Duration::from_secs(90);

/// How long a poll waits between asks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What every data quality result id begins with, which the ids these evaluations publish are
/// asserted to carry. How WIDE the token after it is is the Glue crate's own spelling of a
/// published handle, pinned by that crate's suites, so nothing here measures it: what this
/// suite holds the id to is that it is such a handle and that Glue's reads resolve it.
const RESULT_ID_PREFIX: &str = "dqresult-";

/// How far a measured metric or a score may sit from the value this suite computed for it: a
/// ratio travels as a double, so the two agree to the last bits rather than exactly.
const TOLERANCE: f64 = 1e-9;

/// The program every step of this suite submits: it evaluates the ruleset its command named
/// over a frame it builds from the rows that command carried, and writes the id and the score
/// of the evaluation where the command told it to.
///
/// The frame is built in the program rather than read from anywhere, so what the rules are
/// decided over is the program's own data; the report is written through the Hadoop filesystem,
/// so the suite reads an object the store really holds. A ruleset the command names as an
/// `s3://` address is READ from that object, the way a job too large to carry its ruleset on a
/// command line names one.
const PROGRAM: &str = r#"
import json
import sys

from awsdataquality import EvaluateDataQuality
from pyspark.sql import SparkSession

ruleset, context, rows, destination = sys.argv[1:5]
spark = SparkSession.builder.appName("data-quality").getOrCreate()
if ruleset.startswith("s3://"):
    ruleset = "\n".join(spark.sparkContext.textFile(ruleset).collect())
frame = spark.createDataFrame(
    [list(row) for row in json.loads(rows)], ["id", "name", "amount"]
)
evaluation = EvaluateDataQuality.apply(
    frame=frame,
    ruleset=ruleset,
    publishing_options={
        "dataQualityEvaluationContext": context,
        "enableDataQualityResultsPublishing": True,
    },
)
# The transform answers the rule OUTCOMES as a frame, so the program reads them off it the way
# it reads any other frame's rows.
outcomes = [[row["Rule"], row["Outcome"]] for row in evaluation.collect()]
report = json.dumps(
    {"ResultId": evaluation.ResultId, "Score": evaluation.score, "Outcomes": outcomes}
)
path = spark._jvm.org.apache.hadoop.fs.Path(destination)
out = path.getFileSystem(spark._jsc.hadoopConfiguration()).create(path, True)
out.write(bytearray(report.encode("utf-8")))
out.close()
spark.stop()
"#;

/// The rows of the frame a case evaluates its ruleset over, as the program takes them.
fn frame(rows: Vec<Value>) -> String {
    Value::Array(rows).to_string()
}

/// Three complete rows whose ids are distinct: the frame most rows below are evaluated over.
fn three_rows() -> String {
    frame(vec![
        json!([1, "ada", 10.5]),
        json!([2, "grace", 20.0]),
        json!([3, "alan", 30.25]),
    ])
}

/// What a refusal of text no rule can be read out of says: an evaluation is over a ruleset
/// declaring at least one rule, so text declaring none is refused rather than scored as a
/// ruleset nothing evaluated.
const DECLARES_NO_RULE: &str = "declaring at least one rule";

/// What one case expects of its step.
enum Expect {
    /// The rules were decided: this score, these `(rule name, result)` answers and these
    /// `(metric, value)` measurements.
    Evaluated {
        score: f64,
        answers: Vec<(&'static str, &'static str)>,
        metrics: Vec<(&'static str, f64)>,
    },
    /// The ruleset holds a rule the rows cannot decide: the step fails carrying this fragment,
    /// and nothing is published.
    Undecided(&'static str),
}

/// One case: the release its cluster runs, the ruleset it evaluates, the frame it evaluates it
/// over, the context it publishes under, and what it must come to.
struct Case {
    label: &'static str,
    release: &'static str,
    ruleset: String,
    rows: String,
    context: &'static str,
    expect: Expect,
}

/// A DQDL ruleset declaring `rules`, in the form a ruleset is written in.
fn ruleset(rules: &[&str]) -> String {
    format!("Rules = [\n    {}\n]", rules.join(",\n    "))
}

/// The releases these cases launch clusters on: one of the family that bundles the whole
/// ecosystem, and one of the Spark-only family (`emr-spark-<major>.<minor>.<patch>`, published
/// by `ListReleaseLabels`).
const ECOSYSTEM_RELEASE: &str = "emr-6.15.0";
const SPARK_RELEASE: &str = "emr-spark-8.1.0";

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a ruleset every row satisfies",
            release: SPARK_RELEASE,
            ruleset: ruleset(&["RowCount = 3", "IsComplete \"name\"", "IsUnique \"id\""]),
            rows: three_rows(),
            context: "contexts-all-pass",
            expect: Expect::Evaluated {
                score: 1.0,
                answers: vec![
                    ("Rule_1", "PASS"),
                    ("Rule_2", "PASS"),
                    ("Rule_3", "PASS"),
                ],
                metrics: vec![
                    ("Dataset.*.RowCount", 3.0),
                    ("Column.name.Completeness", 1.0),
                    ("Column.id.Uniqueness", 1.0),
                ],
            },
        },
        Case {
            label: "a row count the frame does not have",
            release: SPARK_RELEASE,
            ruleset: ruleset(&["RowCount = 4"]),
            rows: three_rows(),
            context: "contexts-row-count",
            expect: Expect::Evaluated {
                score: 0.0,
                answers: vec![("Rule_1", "FAIL")],
                metrics: vec![("Dataset.*.RowCount", 3.0)],
            },
        },
        Case {
            label: "a column holding a missing value and one holding a repeated one",
            release: SPARK_RELEASE,
            ruleset: ruleset(&[
                "IsComplete \"name\"",
                "IsUnique \"id\"",
                "ColumnCount = 3",
            ]),
            rows: frame(vec![
                json!([1, "ada", 10.5]),
                json!([1, Value::Null, 20.0]),
                json!([3, "alan", 30.25]),
            ]),
            context: "contexts-incomplete",
            expect: Expect::Evaluated {
                // One of the three rules passed.
                score: 1.0 / 3.0,
                answers: vec![
                    ("Rule_1", "FAIL"),
                    ("Rule_2", "FAIL"),
                    ("Rule_3", "PASS"),
                ],
                metrics: vec![
                    // Two of three rows hold a name, and two of the three ids occur once.
                    ("Column.name.Completeness", 2.0 / 3.0),
                    ("Column.id.Uniqueness", 1.0 / 3.0),
                    ("Dataset.*.ColumnCount", 3.0),
                ],
            },
        },
        Case {
            label: "the measured rule types under a condition, on an ecosystem release",
            release: ECOSYSTEM_RELEASE,
            ruleset: ruleset(&[
                "Completeness \"name\" >= 0.5",
                "Uniqueness \"id\" > 0.9",
                "DistinctValuesCount \"name\" = 3",
                "RowCount between 2 and 4",
            ]),
            rows: three_rows(),
            context: "contexts-measured",
            expect: Expect::Evaluated {
                score: 1.0,
                answers: vec![
                    ("Rule_1", "PASS"),
                    ("Rule_2", "PASS"),
                    ("Rule_3", "PASS"),
                    ("Rule_4", "PASS"),
                ],
                metrics: vec![
                    ("Column.name.Completeness", 1.0),
                    ("Column.id.Uniqueness", 1.0),
                    ("Column.name.DistinctValuesCount", 3.0),
                    ("Dataset.*.RowCount", 3.0),
                ],
            },
        },
        Case {
            label: "conditions on the values themselves, on an ecosystem release",
            release: ECOSYSTEM_RELEASE,
            ruleset: ruleset(&[
                "ColumnValues \"amount\" > 10",
                "ColumnValues \"name\" in [ \"ada\", \"grace\", \"alan\" ]",
                "ColumnValues \"id\" <= 2",
                "ColumnExists \"amount\"",
            ]),
            rows: three_rows(),
            context: "contexts-values",
            expect: Expect::Evaluated {
                // Three of the four passed: the third asks every id to be at most two, and
                // one row holds three.
                score: 0.75,
                answers: vec![
                    ("Rule_1", "PASS"),
                    ("Rule_2", "PASS"),
                    ("Rule_3", "FAIL"),
                    ("Rule_4", "PASS"),
                ],
                metrics: vec![
                    // A condition bounding the values from below is decided by the smallest
                    // value, and one bounding them from above by the largest.
                    ("Column.amount.Minimum", 10.5),
                    ("Column.id.Maximum", 3.0),
                ],
            },
        },
        Case {
            label: "a ruleset holding a rule this runtime cannot decide",
            release: SPARK_RELEASE,
            ruleset: ruleset(&["RowCount = 3", "ColumnLength \"name\" > 2"]),
            rows: three_rows(),
            context: "contexts-undecidable",
            expect: Expect::Undecided("ColumnLength"),
        },
        Case {
            label: "a rule truncated before the value its condition admits",
            release: SPARK_RELEASE,
            ruleset: ruleset(&["RowCount ="]),
            rows: three_rows(),
            context: "contexts-truncated",
            expect: Expect::Undecided("RowCount ="),
        },
        Case {
            label: "a rule naming a column the frame does not declare",
            release: SPARK_RELEASE,
            ruleset: ruleset(&["IsComplete \"ghost\""]),
            rows: three_rows(),
            context: "contexts-absent-column",
            expect: Expect::Undecided("ghost"),
        },
        Case {
            label: "text declaring no rule list at all",
            release: SPARK_RELEASE,
            ruleset: "Analyzers = [ Completeness \"name\" ]".to_string(),
            rows: three_rows(),
            context: "contexts-no-rules",
            expect: Expect::Undecided(DECLARES_NO_RULE),
        },
        Case {
            label: "a rule list left unterminated by a truncated text",
            release: SPARK_RELEASE,
            ruleset: "Rules = [ RowCount = 3".to_string(),
            rows: three_rows(),
            context: "contexts-unterminated",
            expect: Expect::Undecided(DECLARES_NO_RULE),
        },
        Case {
            label: "a rule list nested deeper than this runtime follows",
            release: SPARK_RELEASE,
            ruleset: format!(
                "Rules = [ ColumnValues \"id\" in {}1{} ]",
                "[".repeat(40),
                "]".repeat(40)
            ),
            rows: three_rows(),
            context: "contexts-nested",
            expect: Expect::Undecided(DECLARES_NO_RULE),
        },
        Case {
            label: "a ruleset longer than this runtime reads",
            release: SPARK_RELEASE,
            // The rule list opens, and its close sits past the characters one reading walks,
            // so no rule can be read out of the text.
            ruleset: format!(
                "Rules = [ RowCount = 3{} ]",
                format!("\n# {}", "pad".repeat(40)).repeat(600)
            ),
            rows: three_rows(),
            context: "contexts-oversized",
            expect: Expect::Undecided(DECLARES_NO_RULE),
        },
    ]
}

/// Launch a cluster on `release` that stays up when it has no steps, and wait for it to reach a
/// state that runs steps the way a client does.
async fn launch(pairing: &Pairing, name: &str, release: &str) -> String {
    let launched = pairing
        .emr(
            "RunJobFlow",
            json!({
                "Name": name,
                "ReleaseLabel": release,
                "Applications": [{ "Name": "Spark" }],
                "JobFlowRole": INSTANCE_PROFILE,
                "ServiceRole": SERVICE_ROLE,
                "StepConcurrencyLevel": 10,
                "Instances": {
                    "InstanceCount": 1,
                    "MasterInstanceType": "m5.xlarge",
                    "KeepJobFlowAliveWhenNoSteps": true,
                },
            }),
        )
        .await;
    let cluster_id = launched["JobFlowId"]
        .as_str()
        .unwrap_or_else(|| panic!("RunJobFlow must answer a JobFlowId, got {launched}"))
        .to_string();
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let described = pairing
            .emr("DescribeCluster", json!({ "ClusterId": cluster_id }))
            .await;
        let state = at(&described, &["Cluster", "Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == "RUNNING" || state == "WAITING" {
            return cluster_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {name:?}: the cluster must reach a state that runs steps, last saw \
             {state:?} in {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create this suite's bucket and put the program in it.
async fn stage(pairing: &Pairing) {
    for (what, uri, body) in [
        ("CreateBucket", format!("/{BUCKET}"), ""),
        (
            "PutObject",
            format!("/{BUCKET}/{PROGRAM_KEY}"),
            PROGRAM,
        ),
    ] {
        let (status, answered) =
            crate::spark_step_application::s3(pairing.router(), "PUT", &uri, body.as_bytes()).await;
        assert!(
            (200..300).contains(&status),
            "{what} must succeed, got {status} {}",
            String::from_utf8_lossy(&answered)
        );
    }
}

/// The report object a case's program wrote, or `None` when the store holds none.
async fn report(pairing: &Pairing, context: &str) -> Option<Value> {
    let (status, answered) = crate::spark_step_application::s3(
        pairing.router(),
        "GET",
        &format!("/{BUCKET}/reports/{context}.json"),
        &[],
    )
    .await;
    if !(200..300).contains(&status) {
        return None;
    }
    serde_json::from_slice(&answered).ok()
}

/// How many characters ONE argument of a step's command may carry: `XmlString`'s own
/// `@length`, which the submit holds every argument to. A ruleset longer than that is named on
/// the command line as the object that holds it instead ([`ruleset_argument`]).
const MOST_ARGUMENT_CHARS: usize = 10_280;

/// The ruleset argument one case's command carries: the ruleset itself where it fits in one
/// argument, and otherwise the `s3://` address of the object this stages it at.
async fn ruleset_argument(pairing: &Pairing, case: &Case) -> String {
    if case.ruleset.chars().count() <= MOST_ARGUMENT_CHARS {
        return case.ruleset.clone();
    }
    let key = format!("rulesets/{}.dqdl", case.context);
    let (status, answered) = crate::spark_step_application::s3(
        pairing.router(),
        "PUT",
        &format!("/{BUCKET}/{key}"),
        case.ruleset.as_bytes(),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case {:?}: staging the ruleset must succeed, got {status} {}",
        case.label,
        String::from_utf8_lossy(&answered)
    );
    format!("s3://{BUCKET}/{key}")
}

/// The step one case submits: a `spark-submit` of the program, with the ruleset, the context,
/// the frame's rows and where the report goes on its command line.
fn step_of(case: &Case, ruleset: &str) -> Value {
    command_step(
        case.label,
        json!([
            "spark-submit",
            format!("s3://{BUCKET}/{PROGRAM_KEY}"),
            ruleset,
            case.context,
            case.rows,
            format!("s3://{BUCKET}/reports/{}.json", case.context),
        ]),
    )
}

/// The `EvaluatedMetrics` every rule result of `result` reports, as one map.
fn measured(result: &Value) -> BTreeMap<String, f64> {
    let mut held = BTreeMap::new();
    for rule in result["RuleResults"].as_array().cloned().unwrap_or_default() {
        for (name, value) in rule["EvaluatedMetrics"].as_object().cloned().unwrap_or_default() {
            if let Some(measured) = value.as_f64() {
                held.insert(name, measured);
            }
        }
    }
    held
}

/// Every row: the step runs the evaluation and settles on what it came to, and what Glue holds
/// for the published result is what the rules decided over the frame's own rows.
#[tokio::test]
async fn a_step_evaluating_a_ruleset_publishes_what_the_rules_decided() {
    let pairing = Pairing::new();
    stage(&pairing).await;
    let cases = cases();

    // One cluster per release the rows name, launched before any step is submitted.
    let mut clusters: BTreeMap<&str, String> = BTreeMap::new();
    for case in &cases {
        if !clusters.contains_key(case.release) {
            let cluster_id = launch(&pairing, case.release, case.release).await;
            clusters.insert(case.release, cluster_id);
        }
    }

    // Every step submitted before any is waited on, so the cases run together.
    let mut submitted: Vec<(&Case, String, String)> = Vec::new();
    for case in &cases {
        let cluster_id = clusters[case.release].clone();
        let ruleset = ruleset_argument(&pairing, case).await;
        let step_ids = pairing
            .add_steps(&cluster_id, vec![step_of(case, &ruleset)])
            .await;
        let step_id = step_ids
            .first()
            .unwrap_or_else(|| panic!("case {:?}: a step id must be minted", case.label))
            .clone();
        submitted.push((case, cluster_id, step_id));
    }

    for (case, cluster_id, step_id) in &submitted {
        let label = case.label;
        let step = pairing
            .await_terminal_step(label, cluster_id, step_id)
            .await;
        let state = at(&step, &["Status", "State"]).as_str().unwrap_or_default();
        match &case.expect {
            Expect::Undecided(fragment) => {
                assert_eq!(
                    state, "FAILED",
                    "case {label:?}: a rule the rows cannot decide fails the step, got {step}"
                );
                let message = at(&step, &["Status", "FailureDetails", "Message"])
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    message.contains(fragment),
                    "case {label:?}: expected the failure to name {fragment:?}, got {message:?}"
                );
                assert!(
                    report(&pairing, case.context).await.is_none(),
                    "case {label:?}: an evaluation that decided nothing publishes nothing"
                );
                continue;
            }
            Expect::Evaluated {
                score,
                answers,
                metrics,
            } => {
                assert_eq!(
                    state, "COMPLETED",
                    "case {label:?}: a program that ran to its end completes its step, got {step}"
                );
                let report = report(&pairing, case.context)
                    .await
                    .unwrap_or_else(|| panic!("case {label:?}: the program must write its report"));
                let result_id = report["ResultId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {label:?}: the evaluation must answer a ResultId, got {report}")
                    })
                    .to_string();
                let token = result_id
                    .strip_prefix(RESULT_ID_PREFIX)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {label:?}: expected a published result id, got {result_id:?}"
                        )
                    });
                assert!(
                    !token.is_empty() && token.chars().all(|held| held.is_ascii_hexdigit()),
                    "case {label:?}: expected the published id's own token, got {result_id:?}"
                );

                // What GLUE holds for it: the context it was published under, the score over
                // the rules, the per-rule answers and the metrics the checks measured.
                let held = pairing
                    .glue("GetDataQualityResultV2", json!({ "ResultId": result_id }))
                    .await;
                assert_eq!(
                    held["EvaluationContext"].as_str(),
                    Some(case.context),
                    "case {label:?}: the result is keyed by the context it was published \
                     under, got {held}"
                );
                let reported = held["Score"].as_f64().unwrap_or_default();
                assert!(
                    (reported - score).abs() < TOLERANCE,
                    "case {label:?}: expected the score {score}, got {reported} in {held}"
                );
                assert!(
                    (report["Score"].as_f64().unwrap_or_default() - score).abs() < TOLERANCE,
                    "case {label:?}: the program reads back the score it published, got {report}"
                );
                let answered: Vec<(String, String)> = held["RuleResults"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|rule| {
                        (
                            rule["Name"].as_str().unwrap_or_default().to_string(),
                            rule["Result"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect();
                let expected: Vec<(String, String)> = answers
                    .iter()
                    .map(|(name, result)| (name.to_string(), result.to_string()))
                    .collect();
                assert_eq!(
                    answered, expected,
                    "case {label:?}: expected the per-rule answers {expected:?}, got {held}"
                );
                let measured = measured(&held);
                for (metric, value) in metrics {
                    let held_metric = measured.get(*metric).copied().unwrap_or(f64::NAN);
                    assert!(
                        (held_metric - value).abs() < TOLERANCE,
                        "case {label:?}: expected {metric} to measure {value}, got \
                         {held_metric} in {measured:?}"
                    );
                }
                // The frame the transform answered the program: one row per rule, each naming
                // the rule as its author wrote it and how it came out.
                let outcomes = report["Outcomes"].as_array().cloned().unwrap_or_default();
                assert_eq!(
                    outcomes.len(),
                    answers.len(),
                    "case {label:?}: expected one outcome row per rule, got {report}"
                );
                for (outcome, (_, result)) in outcomes.iter().zip(answers) {
                    let rule = outcome[0].as_str().unwrap_or_default();
                    assert!(
                        !rule.is_empty() && case.ruleset.contains(rule),
                        "case {label:?}: an outcome names the rule it is of, got {outcome}"
                    );
                    assert_eq!(
                        outcome[1].as_str(),
                        Some(if *result == "PASS" { "Passed" } else { "Failed" }),
                        "case {label:?}: the outcome of {rule:?} must agree with its published \
                         answer, got {outcome}"
                    );
                }
                // The dimensions identify WHERE the evaluation ran: this cluster, and the step
                // whose application performed it.
                assert_eq!(
                    held["Dimensions"]["cluster"].as_str(),
                    Some(cluster_id.as_str()),
                    "case {label:?}: the result names the cluster it ran on, got {held}"
                );
                assert_eq!(
                    held["Dimensions"]["step"].as_str(),
                    Some(step_id.as_str()),
                    "case {label:?}: the result names the step that performed it, got {held}"
                );
            }
        }
    }
}

/// One ruleset over one frame under TWO evaluation contexts is two results, each keyed by its
/// own context — and both are readable through Glue's batch read of data quality results.
#[tokio::test]
async fn results_of_one_ruleset_are_keyed_by_their_evaluation_context() {
    let pairing = Pairing::new();
    stage(&pairing).await;
    let cluster_id = launch(&pairing, "keyed by context", SPARK_RELEASE).await;

    // The same rules over the same rows, evaluated under two contexts.
    let rules = ruleset(&["RowCount = 3", "IsComplete \"name\"", "IsUnique \"id\""]);
    let contexts = ["keyed-first", "keyed-second"];
    let mut steps: Vec<(&str, String)> = Vec::new();
    for context in contexts {
        let case = Case {
            label: "keyed by context",
            release: SPARK_RELEASE,
            ruleset: rules.clone(),
            rows: three_rows(),
            context,
            expect: Expect::Evaluated {
                score: 1.0,
                answers: Vec::new(),
                metrics: Vec::new(),
            },
        };
        let step_ids = pairing
            .add_steps(&cluster_id, vec![step_of(&case, &case.ruleset)])
            .await;
        steps.push((
            context,
            step_ids
                .first()
                .unwrap_or_else(|| panic!("case {context:?}: a step id must be minted"))
                .clone(),
        ));
    }

    let mut published: Vec<(&str, String)> = Vec::new();
    for (context, step_id) in &steps {
        let step = pairing
            .await_terminal_step(context, &cluster_id, step_id)
            .await;
        assert_eq!(
            at(&step, &["Status", "State"]).as_str(),
            Some("COMPLETED"),
            "case {context:?}: the evaluation step must complete, got {step}"
        );
        let report = report(&pairing, context)
            .await
            .unwrap_or_else(|| panic!("case {context:?}: the program must write its report"));
        published.push((
            context,
            report["ResultId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {context:?}: expected a ResultId, got {report}"))
                .to_string(),
        ));
    }

    assert_ne!(
        published[0].1, published[1].1,
        "two evaluations are two results, got {published:?}"
    );

    // The batch read resolves both, and each reports the context it was evaluated under.
    let ids: Vec<String> = published.iter().map(|(_, id)| id.clone()).collect();
    let batch = pairing
        .glue(
            "BatchGetDataQualityResultV2",
            json!({ "ResultIds": ids.clone() }),
        )
        .await;
    let results = batch["Results"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        results.len(),
        ids.len(),
        "the batch read resolves every published id, got {batch}"
    );
    for (context, result_id) in &published {
        let held = results
            .iter()
            .find(|result| result["ResultId"].as_str() == Some(result_id.as_str()))
            .unwrap_or_else(|| panic!("case {context:?}: the batch must report {result_id}"));
        assert_eq!(
            held["EvaluationContext"].as_str(),
            Some(*context),
            "case {context:?}: each result keeps its own context, got {held}"
        );
    }

    // And the one data quality result namespace of the account resolves them too: the V1 batch
    // read takes the same ids.
    let namespace = pairing
        .glue("BatchGetDataQualityResult", json!({ "ResultIds": ids }))
        .await;
    let listed: Vec<&str> = namespace["Results"]
        .as_array()
        .map(|results| {
            results
                .iter()
                .filter_map(|result| result["ResultId"].as_str())
                .collect()
        })
        .unwrap_or_default();
    for (context, result_id) in &published {
        assert!(
            listed.contains(&result_id.as_str()),
            "case {context:?}: the account's data quality reads resolve {result_id}, got \
             {namespace}"
        );
    }
}
