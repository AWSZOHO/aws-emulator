// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the JSONata functions this service's own API documents
//! REFUSE, and for the result types a state's `Output` can carry at all, driven over
//! this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rules under test:
//!
//! 1. `$hash(value, algorithm)` computes a digest only under an algorithm name the
//!    service documents, spelled exactly as the service spells it; every other name —
//!    a documented name written in another case among them — fails the execution
//!    `States.QueryEvaluationError`, with the language's own diagnostic naming the name
//!    that was written and the set it is held to;
//! 2. `$partition(array, size)`'s size is a count of ZERO OR MORE members: a size that
//!    truncates to none produces NOTHING, so a predicate over such a batching evaluates
//!    and the run goes on, while only a size that is no such count is refused;
//! 3. a state's `Output` member whose expression produces a value of a type no document
//!    of the language carries — a FUNCTION value — fails that state with
//!    `States.QueryEvaluationError` on the catchable path, so an enclosing `Catch` takes
//!    it and reads the `Error`/`Cause` pair through `$states.errorOutput`.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`) is
//! the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`. Every wait below is for the CONDITION an execution has left
//! `RUNNING`, through that one reader, rather than for a span.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::EVENT_EXECUTION_FAILED;

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, Emulator,
};

/// The ASL error name an expression that could not be evaluated fails under.
const QUERY_EVALUATION_ERROR: &str = "States.QueryEvaluationError";

/// The id of the history event the FIRST state of a definition is entered at: the events
/// are numbered from one, and an execution opens with its own `ExecutionStarted`.
const ENTERED_AT: i64 = 2;

/// The `HistoryEventType` a `Pass` state that RAN TO ITS END writes, which a state whose
/// `Output` could not be built never reaches. Source: the modelled `HistoryEventType`
/// value set (`smithy_query` query="shape" shape="HistoryEventType").
const PASS_STATE_EXITED: &str = "PassStateExited";

/// The algorithms `$hash` documents, spelled as the service spells each and in the order
/// the refusal of a name outside the set states them. Source: the Step Functions
/// transforming-data documentation of `$hash`, which the refusal below quotes back.
const ALGORITHMS: [&str; 5] = ["SHA-1", "SHA-384", "SHA-256", "SHA-512", "MD5"];

/// The whole cause the service reports for the expression `expression`, written in the
/// field `field` of the state `state` entered at the event [`ENTERED_AT`], that
/// misevaluated for the reason `because`.
fn diagnosis(state: &str, expression: &str, field: &str, because: &str) -> String {
    diagnosis_at(state, ENTERED_AT, expression, field, because)
}

/// The same, for a state entered at the event `entered` — a state nested inside another
/// is entered after the events its enclosing state wrote.
fn diagnosis_at(
    state: &str,
    entered: i64,
    expression: &str,
    field: &str,
    because: &str,
) -> String {
    format!(
        "An error occurred while executing the state '{state}' (entered at the event id \
         #{entered}). The JSONata expression '{expression}' specified for the field \
         '{field}' {because}"
    )
}

/// The id of the event `state` was ENTERED at, read off the execution's own history.
fn entered_at(case: &str, events: &[Value], state: &str) -> i64 {
    events
        .iter()
        .find(|event| {
            event
                .get("stateEnteredEventDetails")
                .and_then(|details| details.get("name"))
                .and_then(Value::as_str)
                == Some(state)
        })
        .and_then(|event| event.get("id"))
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: expected {state} to be entered in {events:?}"))
}

/// A one-state `Pass` definition, written in JSONata, whose `Output` is `output`.
fn one_state(state: &str, output: Value) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": state,
        "States": { state: { "Type": "Pass", "Output": output, "End": true } },
    })
    .to_string()
}

/// The output of a settled execution, as the document it carries.
fn output_of(described: &Value) -> Value {
    described
        .get("output")
        .and_then(Value::as_str)
        .map(|text| serde_json::from_str(text).expect("the output is JSON"))
        .unwrap_or(Value::Null)
}

/// The status, error and cause a settled execution reports.
fn outcome(described: &Value) -> (Option<&str>, Option<&str>, Option<&str>) {
    (
        described.get("status").and_then(Value::as_str),
        described.get("error").and_then(Value::as_str),
        described.get("cause").and_then(Value::as_str),
    )
}

/// `$hash` computes a digest only under a name the service documents, spelled as the
/// service spells it, and fails the execution for every other name.
///
/// The rows differ along what the name IS: each documented name (which computes a digest
/// of its own), each documented name written in another case, a spelling without the
/// separator, digest names outside the set — one of the same family, one of another —
/// and a name that is no digest at all. The algorithm is a member of the execution's own
/// input, so every row runs ONE definition and the name comes from the request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hash_algorithm_outside_the_documented_set_fails_the_execution() {
    // (case, the algorithm name the input carries, whether a digest is computed)
    let mut rows: Vec<(String, String, bool)> = ALGORITHMS
        .iter()
        .map(|named| {
            (
                format!("the documented name {named}"),
                (*named).to_string(),
                true,
            )
        })
        .collect();
    rows.extend(ALGORITHMS.iter().map(|named| {
        (
            format!("the documented name {named} in lower case"),
            named.to_lowercase(),
            false,
        )
    }));
    for (case, named) in [
        ("a documented name in mixed case", "Sha-256"),
        ("a documented name written without its separator", "SHA256"),
        ("a digest of the same family outside the set", "SHA-224"),
        ("a digest of another family outside the set", "SHA3-256"),
        ("a name that is no digest at all", "CRC32"),
        ("no name at all", ""),
    ] {
        rows.push((case.to_string(), named.to_string(), false));
    }

    let expression = "$hash($states.input.text, $states.input.algorithm)";
    let definition = one_state("Digest", json!({ "digest": format!("{{% {expression} %}}") }));
    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "hash-algorithm", &definition).await;

    // Every row's execution is started before any is read, so the rows settle on the
    // clock the service owes them rather than one after another.
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, named, _)) in rows.iter().enumerate() {
        let input = json!({ "text": "abc", "algorithm": named }).to_string();
        started.push(start_execution(&emulator, &machine, &format!("run-{index}"), &input).await);
    }

    for ((case, named, computed), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        let events = history(&emulator, &execution, json!({})).await;
        if *computed {
            assert_eq!(
                outcome(&described).0,
                Some("SUCCEEDED"),
                "case {case:?}: expected a digest under {named:?}, got {described:?}"
            );
            let produced = output_of(&described);
            let digest = produced
                .get("digest")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                digest.len() >= 32 && digest.chars().all(|written| written.is_ascii_hexdigit()),
                "case {case:?}: expected a hexadecimal digest, got {produced}"
            );
            continue;
        }

        let expected = diagnosis(
            "Digest",
            expression,
            "Output/digest",
            &format!(
                "threw an error during evaluation. D3137: Hash algorithm '{named}' must be one \
                 of {}",
                ALGORITHMS.join(", ")
            ),
        );
        assert_eq!(
            outcome(&described),
            (
                Some("FAILED"),
                Some(QUERY_EVALUATION_ERROR),
                Some(expected.as_str())
            ),
            "case {case:?}: expected the execution to fail on {named:?} with {expected:?}, got \
             {described:?}"
        );
        assert!(
            described.get("output").is_none_or(Value::is_null),
            "case {case:?}: a failed execution carries no output, got {described:?}"
        );
        // The history says the same thing, and the state never reached its end.
        let failed: Vec<&Value> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(Value::as_str) == Some(EVENT_EXECUTION_FAILED)
            })
            .collect();
        assert_eq!(
            failed.len(),
            1,
            "case {case:?}: expected exactly one {EVENT_EXECUTION_FAILED}, got {events:?}"
        );
        assert_eq!(
            failed[0].get("executionFailedEventDetails"),
            Some(&json!({ "error": QUERY_EVALUATION_ERROR, "cause": expected })),
            "case {case:?}: expected the same pair on the event, got {:?}",
            failed[0]
        );
        assert!(
            !events
                .iter()
                .any(|event| event.get("type").and_then(Value::as_str) == Some(PASS_STATE_EXITED)),
            "case {case:?}: expected no {PASS_STATE_EXITED}, got {events:?}"
        );
    }
}

/// `$partition`'s size is a count of zero or more members: a size naming no member at all
/// produces NOTHING — so a predicate over the batching evaluates and the run succeeds —
/// and only a size that is no such count fails the execution, with the language's own
/// diagnostic for that argument.
///
/// The rows differ along the size, either side of the edge the rule turns on: the counts
/// that name batches, the figures that truncate to none (zero itself and a fraction of a
/// member), and the negative figures that name no count. Each size is read through THREE
/// definitions — the batching as the `Output` member's own value, a predicate over it, and
/// a count of it — so what the size produces is read where an undefined value fails the
/// state and where it does not.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_partition_size_naming_no_member_produces_nothing() {
    /// What a size names.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Names {
        /// The batches the size cuts, as the `Output` member carries them.
        Batches,
        /// No member at all, which is a value that is not there.
        Nothing,
        /// No count of members at all, which the call is refused for.
        NoCount,
    }

    // (case, the size the input carries, what it names, the batches it cuts)
    let rows: [(&str, Value, Names, Value); 7] = [
        (
            "a size of one member",
            json!(1),
            Names::Batches,
            json!([[11], [12], [13], [14]]),
        ),
        (
            "a size of two members",
            json!(2),
            Names::Batches,
            json!([[11, 12], [13, 14]]),
        ),
        (
            "a size wider than the members",
            json!(9),
            Names::Batches,
            json!([[11, 12, 13, 14]]),
        ),
        ("a size of no members at all", json!(0), Names::Nothing, Value::Null),
        (
            "a size truncating to no members",
            json!(0.5),
            Names::Nothing,
            Value::Null,
        ),
        ("a size of fewer than no members", json!(-1), Names::NoCount, Value::Null),
        (
            "a negative size truncating past none",
            json!(-2.5),
            Names::NoCount,
            Value::Null,
        ),
    ];

    let batching = "$partition($states.input.ids, $states.input.per)";
    let emulator = Emulator::new();
    let groups = create_machine(
        &emulator,
        "partition-groups",
        &one_state("Split", json!({ "groups": format!("{{% {batching} %}}") })),
    )
    .await;
    let present = create_machine(
        &emulator,
        "partition-present",
        &one_state(
            "Split",
            json!({ "present": format!("{{% $exists({batching}) %}}") }),
        ),
    )
    .await;
    let counted = create_machine(
        &emulator,
        "partition-counted",
        &one_state(
            "Split",
            json!({ "batches": format!("{{% $count({batching}) %}}") }),
        ),
    )
    .await;

    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, size, _, _)) in rows.iter().enumerate() {
        let input = json!({ "ids": [11, 12, 13, 14], "per": size }).to_string();
        let mut runs = Vec::with_capacity(3);
        for machine in [&groups, &present, &counted] {
            runs.push(start_execution(&emulator, machine, &format!("run-{index}"), &input).await);
        }
        started.push(runs);
    }

    for ((case, size, names, batches), runs) in rows.iter().zip(started) {
        let [of_groups, of_present, of_counted] = <[String; 3]>::try_from(runs)
            .unwrap_or_else(|runs| panic!("case {case:?}: expected three runs, got {runs:?}"));
        let described = settled_execution(&emulator, case, &of_groups).await;
        let refused = diagnosis(
            "Split",
            batching,
            "Output/groups",
            "threw an error during evaluation. D3137: Second argument must be zero or greater",
        );
        let nothing = diagnosis(
            "Split",
            batching,
            "Output/groups",
            "returned nothing (undefined).",
        );
        match names {
            // The batching itself, as the member's own value.
            Names::Batches => {
                assert_eq!(
                    outcome(&described).0,
                    Some("SUCCEEDED"),
                    "case {case:?}: expected the batches of {size}, got {described:?}"
                );
                let produced = output_of(&described);
                assert_eq!(
                    produced.get("groups"),
                    Some(batches),
                    "case {case:?}: expected {batches}, got {produced}"
                );
            }
            // A member whose expression produced nothing is the UNDEFINED-result failure,
            // which says nothing of an error during evaluation.
            Names::Nothing => assert_eq!(
                outcome(&described),
                (
                    Some("FAILED"),
                    Some(QUERY_EVALUATION_ERROR),
                    Some(nothing.as_str())
                ),
                "case {case:?}: expected {nothing:?}, got {described:?}"
            ),
            Names::NoCount => assert_eq!(
                outcome(&described),
                (
                    Some("FAILED"),
                    Some(QUERY_EVALUATION_ERROR),
                    Some(refused.as_str())
                ),
                "case {case:?}: expected {refused:?}, got {described:?}"
            ),
        }

        // The same size read through a PREDICATE over the batching, and through a count of
        // it: a size naming no member evaluates to a value that is not there, so both run
        // to their end, while a size that is no count refuses the call wherever it is
        // written.
        let probed = settled_execution(&emulator, case, &of_present).await;
        let tallied = settled_execution(&emulator, case, &of_counted).await;
        if *names == Names::NoCount {
            for (reader, described) in [("$exists", &probed), ("$count", &tallied)] {
                assert_eq!(
                    outcome(described).1,
                    Some(QUERY_EVALUATION_ERROR),
                    "case {case:?}: expected {reader} over {size} to fail, got {described:?}"
                );
            }
            continue;
        }
        assert_eq!(
            outcome(&probed).0,
            Some("SUCCEEDED"),
            "case {case:?}: expected the predicate over {size} to evaluate, got {probed:?}"
        );
        assert_eq!(
            output_of(&probed).get("present"),
            Some(&json!(*names == Names::Batches)),
            "case {case:?}: expected the predicate to answer whether {size} names a batching, \
             got {:?}",
            output_of(&probed)
        );
        assert_eq!(
            outcome(&tallied).0,
            Some("SUCCEEDED"),
            "case {case:?}: expected the count over {size} to evaluate, got {tallied:?}"
        );
        let expected_count = batches.as_array().map_or(0, Vec::len);
        assert_eq!(
            output_of(&tallied).get("batches"),
            Some(&json!(expected_count)),
            "case {case:?}: expected {expected_count} batches, got {:?}",
            output_of(&tallied)
        );
    }
}

/// An `Output` member whose expression produces a value of a type no document of the
/// language carries — a FUNCTION value — fails its state with
/// `States.QueryEvaluationError`, on the catchable path, while the same value handed to
/// `$type` is a string the state carries.
///
/// The rows differ along how the function value is reached and along the member it is
/// written in — the `Output` of a `Pass`, an element of an array that `Output` carries,
/// and the `Assign` a state makes — which is what the rule generalises over.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_function_valued_output_member_fails_the_state_catchably() {
    // (case, the member the Output declares, the expression written in it, the field the
    //  failure names)
    let rows: [(&str, Value, &str, &str); 4] = [
        (
            "a library function a call left unapplied",
            json!({ "held": "{% $distinct($uppercase) %}" }),
            "$distinct($uppercase)",
            "Output/held",
        ),
        (
            "a library function read by its own name",
            json!({ "held": "{% $uppercase %}" }),
            "$uppercase",
            "Output/held",
        ),
        (
            "a function an expression of its own defines",
            json!({ "held": "{% function($x) { $x } %}" }),
            "function($x) { $x }",
            "Output/held",
        ),
        (
            "a function written as an element of an array",
            json!({ "held": ["ok", "{% $sum %}"] }),
            "$sum",
            "Output/held[1]",
        ),
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, output, _, _)) in rows.iter().enumerate() {
        let definition = one_state("Raw", output.clone());
        let machine = create_machine(&emulator, &format!("unsupported-{index}"), &definition).await;
        started.push(start_execution(&emulator, &machine, "only", "{}").await);
    }

    for ((case, _, expression, field), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        let expected = diagnosis(
            "Raw",
            expression,
            field,
            "returned an unsupported result type.",
        );
        assert_eq!(
            outcome(&described),
            (
                Some("FAILED"),
                Some(QUERY_EVALUATION_ERROR),
                Some(expected.as_str())
            ),
            "case {case:?}: expected {expected:?}, got {described:?}"
        );
        assert!(
            described.get("output").is_none_or(Value::is_null),
            "case {case:?}: a failed execution carries no output, got {described:?}"
        );
    }

    // And the failure is the state's own, so a `Catch` over it takes the state: the
    // catcher is entered, reads the Error/Cause pair through `$states.errorOutput`, and
    // the state the failure came from contributes no result of its own. The same function
    // value handed to `$type` is a string, which the state carries.
    let definition = json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Guarded",
        "States": {
            "Guarded": {
                "Type": "Parallel",
                "Branches": [{
                    "StartAt": "Shape",
                    "States": {
                        "Shape": {
                            "Type": "Choice",
                            "Choices": [{
                                "Condition": "{% $states.input.shape = 'raw' %}",
                                "Next": "Raw",
                            }],
                            "Default": "Named",
                        },
                        "Raw": {
                            "Type": "Pass",
                            "Output": { "held": "{% $distinct($uppercase) %}" },
                            "End": true,
                        },
                        "Named": {
                            "Type": "Pass",
                            "Output": { "held": "{% $type($distinct($uppercase)) %}" },
                            "End": true,
                        },
                    },
                }],
                "Output": { "result": "{% $states.result[0].held %}" },
                "Catch": [{
                    "ErrorEquals": ["States.ALL"],
                    "Output": { "caught": "{% $states.errorOutput %}" },
                    "Next": "Recovered",
                }],
                "Next": "Recovered",
            },
            "Recovered": { "Type": "Pass", "End": true },
        },
    })
    .to_string();
    let machine = create_machine(&emulator, "guarded", &definition).await;
    let named = start_execution(&emulator, &machine, "named", r#"{"shape":"named"}"#).await;
    let raw = start_execution(&emulator, &machine, "raw", r#"{"shape":"raw"}"#).await;

    let described = settled_execution(&emulator, "a function value named by $type", &named).await;
    assert_eq!(
        outcome(&described).0,
        Some("SUCCEEDED"),
        "case \"a function value named by $type\": expected the run to succeed, got {described:?}"
    );
    assert_eq!(
        output_of(&described),
        json!({ "result": "function" }),
        "case \"a function value named by $type\": expected the type's own name, got {:?}",
        output_of(&described)
    );

    let described = settled_execution(&emulator, "a function value as a member", &raw).await;
    assert_eq!(
        outcome(&described).0,
        Some("SUCCEEDED"),
        "case \"a function value as a member\": expected the catcher to recover the run, got \
         {described:?}"
    );
    let events = history(&emulator, &raw, json!({})).await;
    let entered = entered_at("a function value as a member", &events, "Raw");
    let produced = output_of(&described);
    let caught = produced.get("caught").cloned().unwrap_or(Value::Null);
    assert_eq!(
        caught,
        json!({
            "Error": QUERY_EVALUATION_ERROR,
            "Cause": diagnosis_at(
                "Raw",
                entered,
                "$distinct($uppercase)",
                "Output/held",
                "returned an unsupported result type.",
            ),
        }),
        "case \"a function value as a member\": expected the Error/Cause pair the catcher \
         reads, got {produced}"
    );
    assert!(
        produced.get("result").is_none(),
        "case \"a function value as a member\": the branch produced no result of its own, got \
         {produced}"
    );
}
