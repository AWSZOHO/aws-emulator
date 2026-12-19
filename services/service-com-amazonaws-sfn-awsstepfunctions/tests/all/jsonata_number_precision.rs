// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the NUMBERS a JSONata-mode execution puts out, driven over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: a number a state's expression computes is carried into that
//! state's output as the double the language computed — written as the shortest decimal
//! that reads back as exactly that double — so a client reading the output recovers the
//! figure the arithmetic produced, not a neighbouring one. A figure rounded to a fixed
//! number of fractional digits is a DIFFERENT number: the square root of two rounded to
//! fourteen fractional digits squares to something that is not two.
//!
//! The rows differ along what the rule generalises over: which arithmetic produces the
//! figure (a root, a reciprocal power, a quotient, a sum of two decimals, a product), how
//! many significant digits the double needs (the full seventeen, sixteen, one), and
//! whether the figure is a whole number, which the language writes with no fractional part
//! at all.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this
//! file up, so each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// One row: the case, the JSONata expression the state's `Output` computes the figure
/// with, the double it comes to, and the decimal the output document spells it with.
struct Row {
    case: &'static str,
    expression: &'static str,
    figure: f64,
    written: &'static str,
}

/// A JSONata definition whose one state puts out `{ "figure": <expression> }`.
fn computing(expression: &str) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Compute",
        "States": {
            "Compute": {
                "Type": "Pass",
                "Output": format!("{{% {{ \"figure\": {expression} }} %}}"),
                "End": true,
            },
        },
    })
    .to_string()
}

/// RULE: the figure a JSONata expression computes reaches the execution's output as the
/// double it is, spelled by the shortest decimal that reads back as that double.
#[tokio::test]
async fn a_computed_figure_reaches_the_output_as_the_double_the_expression_produced() {
    let rows: [Row; 6] = [
        Row {
            case: "a root needing all seventeen significant digits",
            expression: "$sqrt($states.input.two)",
            figure: ::std::f64::consts::SQRT_2,
            written: "1.4142135623730951",
        },
        Row {
            case: "a reciprocal power",
            expression: "$power($states.input.three, -2)",
            figure: 0.111_111_111_111_111_1,
            written: "0.1111111111111111",
        },
        Row {
            case: "a quotient of two whole numbers",
            expression: "$states.input.two / $states.input.three",
            figure: 2.0 / 3.0,
            written: "0.6666666666666666",
        },
        Row {
            case: "a sum whose double is neither addend's figure",
            expression: "0.1 + 0.2",
            figure: 0.300_000_000_000_000_04,
            written: "0.30000000000000004",
        },
        Row {
            case: "a product of a root and a whole number",
            expression: "$sqrt($states.input.two) * 10",
            figure: 14.142_135_623_730_951,
            written: "14.142135623730951",
        },
        Row {
            case: "a root that is a whole number, which carries no fractional part",
            expression: "$sqrt($states.input.sixteen)",
            figure: 4.0,
            written: "4",
        },
    ];
    // The figures the expressions read, so each row's arithmetic runs over the
    // EXECUTION's input rather than over literals the definition carries.
    let input = json!({ "two": 2, "three": 3, "sixteen": 16 }).to_string();

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("computed-figure-{index}"),
            &computing(row.expression),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let Row {
            case,
            expression,
            figure,
            written,
        } = row;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to succeed, got {described:?}"
        );
        let output = string(&described, "output");
        let expected = format!("{{\"figure\":{written}}}");
        assert_eq!(
            output, expected,
            "case {case:?}: expected the output document {expected:?}, got {output:?}"
        );
        // And the decimal that document spells names exactly the double the arithmetic
        // comes to, read with the standard library's own reader: a decimal of seventeen
        // significant digits is only the figure it reads back as.
        let read: f64 = written.parse().unwrap_or_else(|why| {
            panic!("case {case:?}: expected {written:?} to be a decimal: {why}")
        });
        assert_eq!(
            read, *figure,
            "case {case:?}: expected the decimal {written:?} to name {figure:?}, got {read:?}"
        );
    }
}
