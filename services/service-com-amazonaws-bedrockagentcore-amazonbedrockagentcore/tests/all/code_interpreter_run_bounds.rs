// SPDX-License-Identifier: CC0-1.0

//! The BOUNDS one `executeCode` run is held to, and what a run therefore answers.
//!
//! The rule under test: **a bound this emulator holds a run of caller-supplied code to is
//! spent by what the RUN did — the work it performs and the waits it asks for — so the span of
//! THIS HOST's own time such a run may take is no bound on the submitted program at all: it is
//! the backstop for a run that delivers no work of its own, and it therefore has to exceed
//! EVERY span the engine spends on one run, including the interpreter it builds for it, the
//! session's context programs re-executed in that interpreter and the imports read there, with
//! room for a host that is slower or busier.** A host span under that sum — or a deadline read
//! off this host's clock at all — decides what a caller is answered by how loaded the host is
//! rather than by what the program did, so the same tool call is served on an idle host and
//! stopped on a busy one.
//!
//! The rows differ along what the rule generalises over: which host-side span is being judged
//! (the ceiling the engine stops a run on, the wait this service holds a caller's call for) and
//! which span it has to cover; which LANGUAGE the submitted program is written in, over both
//! engines this plane runs; and how much HOST work a program costs beside the work of its own
//! it spends (a program that computes inside native calls the engine traces almost nothing
//! during, and one that spends traced events of its own). Each answering row carries a marker
//! of its own and asserts the answer is what the program computed from THAT marker, so no
//! value this emulator holds could pass it.
//!
//! The spans are the crate's own (`state::RUN_HOST_CEILING` and friends), so what is judged is
//! the calibration a run really happens under rather than a copy of it. Nothing here waits a
//! fixed time and nothing is asserted about the wall clock: how long this host takes over a
//! run is exactly what the rule says is not the program's doing, and a wait the program itself
//! asks for is charged to the run's own span with no host time passing over it.

use serde_json::{json, Value};
use std::time::Duration;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    ENVIRONMENT_BUILD_SPAN, INIT_PHASE_LIMIT,
};

use super::code_interpreter_tools::{
    emulator, invoke, is_error, result_event, start_session, structured,
};

/// Every span the ENGINE spends on ONE run, in the run's own time: the interpreter it builds
/// for the program, the kernel's and the program's own imports read in it, and then the
/// program itself. The first two are this emulator's own work on whatever host it is running
/// on, which is why the host-side spans have to cover them.
fn engine_spans_per_run() -> Duration {
    ENVIRONMENT_BUILD_SPAN
        .saturating_add(INIT_PHASE_LIMIT)
        .saturating_add(agentcore::state::RUN_WALL_CLOCK)
}

/// Each host-side span one run is bounded by exceeds the spans it has to cover, so a run is
/// given up on only when the engine's own work for it has had every span the engine allows
/// that work — never while an interpreter is still being stood up for it.
#[test]
fn every_host_span_a_run_takes_exceeds_what_it_has_to_cover() {
    let engine_spans = engine_spans_per_run();
    // (case, the host-side span, what that span has to exceed, what the covered span is)
    let cases: &[(&str, Duration, Duration, &str)] = &[
        (
            "the host ceiling the engine stops a run on",
            agentcore::state::RUN_HOST_CEILING,
            engine_spans,
            "every span the engine spends on one run",
        ),
        (
            "the wait this service holds the caller's call for",
            agentcore::state::RUN_HOST_WAIT,
            engine_spans,
            "every span the engine spends on one run",
        ),
        (
            "the wait, against the ceiling the engine stops a run on",
            agentcore::state::RUN_HOST_WAIT,
            agentcore::state::RUN_HOST_CEILING,
            "the ceiling the engine stops a run on",
        ),
    ];
    for (case, held, covered, what) in cases {
        assert!(
            held > covered,
            "case {case:?}: expected {held:?} to exceed {what} ({covered:?}), got {held:?}"
        );
    }
}

/// The whole step budget spends less than one run's own span, so a program that computes
/// without end is answered by a count of its OWN work and not by a span of time.
#[test]
fn the_step_budget_spends_less_than_one_runs_own_span() {
    let budget = agentcore::state::run_budget();
    let spent = agentcore::state::RUN_CLOCK_TICK
        .saturating_mul(u32::try_from(budget.steps).unwrap_or(u32::MAX));
    assert!(
        spent < agentcore::state::RUN_WALL_CLOCK,
        "case {:?}: the step budget spends {spent:?} of the run's own span, which must stay \
         under {:?}",
        "the whole step budget",
        agentcore::state::RUN_WALL_CLOCK
    );
}

/// How many copies of its own marker a host-working program builds its large string out of,
/// and how many items the Python row sorts: enough native work to cost this host real time,
/// and far inside every bound one run is given.
const HOST_WORK_COPIES: usize = 4_096;
/// See [`HOST_WORK_COPIES`].
const HOST_WORK_SORTED_ITEMS: u64 = 100_000;

/// How many iterations a program that spends work of its OWN runs for: every one of them
/// delivers traced events to the Python engine and asks of the JavaScript one, which is what
/// those engines' bounds are spent by.
const OWN_WORK_PYTHON_ITERATIONS: u64 = 20_000;
/// See [`OWN_WORK_PYTHON_ITERATIONS`]. The JavaScript engine asks its host only once per many
/// of its own operations, so a row that means to spend real work of that kind runs far longer.
const OWN_WORK_JAVASCRIPT_ITERATIONS: u64 = 2_000_000;

/// A Python program that spends real HOST work inside native calls — building a large string
/// out of this row's own marker and sorting a large list — which deliver almost no traced
/// event, and then reports what it computed.
fn python_host_work(marker: &str) -> String {
    format!(
        "marker = {marker:?}\nheld = marker * {HOST_WORK_COPIES}\ndescending = \
         sorted(range({HOST_WORK_SORTED_ITEMS}), reverse=True)\nprint(len(held), \
         descending[0])"
    )
}

/// A Python program that spends real work of its OWN: a loop whose every iteration delivers
/// traced events, which is what the span one run is given is spent by.
fn python_own_work() -> String {
    format!(
        "total = 0\nfor n in range({OWN_WORK_PYTHON_ITERATIONS}):\n    total += n\nprint(total)"
    )
}

/// The JavaScript counterpart of [`python_host_work`]: one native call over this row's own
/// marker, which the engine asks its host nothing during.
fn javascript_host_work(marker: &str) -> String {
    format!(
        "var marker = {marker:?};\nvar held = marker.repeat({HOST_WORK_COPIES});\n\
         console.log(held.length);"
    )
}

/// The JavaScript counterpart of [`python_own_work`].
fn javascript_own_work() -> String {
    format!(
        "var total = 0;\nfor (var n = 0; n < {OWN_WORK_JAVASCRIPT_ITERATIONS}; n++) {{ total += \
         n; }}\nconsole.log(total);"
    )
}

/// The sum every `own work` row computes: the one the language's own arithmetic produces for
/// a loop over `iterations`, which only a run that really performed it can report.
fn sum_below(iterations: u64) -> u64 {
    iterations.saturating_mul(iterations.saturating_sub(1)) / 2
}

/// What a run answers is what the submitted program computed, however much of THIS host's own
/// time the run cost and whichever engine ran it.
#[tokio::test]
async fn a_run_answers_what_the_program_computed_whatever_host_work_it_cost() {
    let (router, _engine) = emulator();
    let session = start_session(&router, json!({})).await;

    let python_marker = "python-host-work-marker";
    let javascript_marker = "javascript-host-work-marker";
    // (case, language, the submitted program, the output the program's own computation makes)
    let cases: Vec<(&str, &str, String, String)> = vec![
        (
            "a python program that spends host work in native calls",
            "python",
            python_host_work(python_marker),
            format!(
                "{} {}\n",
                python_marker.len() * HOST_WORK_COPIES,
                HOST_WORK_SORTED_ITEMS - 1
            ),
        ),
        (
            "a python program that spends traced events of its own",
            "python",
            python_own_work(),
            format!("{}\n", sum_below(OWN_WORK_PYTHON_ITERATIONS)),
        ),
        (
            "a javascript program that spends host work in one native call",
            "javascript",
            javascript_host_work(javascript_marker),
            format!("{}\n", javascript_marker.len() * HOST_WORK_COPIES),
        ),
        (
            "a javascript program that spends work of its own",
            "javascript",
            javascript_own_work(),
            format!("{}\n", sum_below(OWN_WORK_JAVASCRIPT_ITERATIONS)),
        ),
    ];

    for (case, language, program, expected) in cases {
        let call = invoke(
            &router,
            Some(&session),
            "executeCode",
            json!({"code": program, "language": language}),
        )
        .await;
        let result = result_event(case, &call);
        assert!(
            !is_error(&result),
            "case {case:?}: a program that computed its answer is no error, got {result}"
        );
        assert_eq!(
            structured_text(&result, "stdout"),
            expected,
            "case {case:?}: expected the program's own computation, got {result}"
        );
        assert_eq!(
            structured(&result, "exitCode").as_i64(),
            Some(0),
            "case {case:?}: expected the status a program that finished ended with, got {result}"
        );
    }
}

/// The other side of the rule: the run's span IS spent by what the program asks for, so a
/// program that asks to wait longer than that span runs out of it and is stopped on it —
/// worded on the span it ran past, and reached without this host waiting any of it out.
#[tokio::test]
async fn a_program_that_waits_past_the_runs_own_span_is_stopped_on_that_span() {
    let (router, _engine) = emulator();
    let session = start_session(&router, json!({})).await;

    let span = agentcore::state::RUN_WALL_CLOCK.as_secs();
    // (case, how long the program asks to wait for, in seconds)
    let cases: &[(&str, u64)] = &[
        (
            "a program that asks to wait just past the run's own span",
            span + 1,
        ),
        (
            "a program that asks to wait far longer than any run is given",
            span * 60,
        ),
    ];
    for (case, asked) in cases {
        let call = invoke(
            &router,
            Some(&session),
            "executeCode",
            json!({
                "code": format!("import time\ntime.sleep({asked})\nprint('never-printed')"),
                "language": "python",
            }),
        )
        .await;
        let result = result_event(case, &call);
        assert!(
            is_error(&result),
            "case {case:?}: a program stopped on a bound is an error, got {result}"
        );
        assert!(
            structured_text(&result, "stderr").contains(&format!("stopped after {span} seconds")),
            "case {case:?}: expected the stop to be worded on the span the program ran past, \
             got {result}"
        );
        assert_eq!(
            structured(&result, "exitCode").as_i64(),
            Some(1),
            "case {case:?}: expected the status a stopped run ends with, got {result}"
        );
    }
}

/// The text of `member` in a result's `structuredContent`.
fn structured_text(result: &Value, member: &str) -> String {
    structured(result, member)
        .as_str()
        .unwrap_or_default()
        .to_string()
}
