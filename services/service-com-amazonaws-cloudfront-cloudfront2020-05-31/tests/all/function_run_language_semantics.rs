// SPDX-License-Identifier: CC0-1.0

//! What the engine a CloudFront function runs in COMPUTES, over the language a function's code
//! is written in.
//!
//! A function is "code that you write and that CloudFront runs", so every value a run reports
//! is the one the JavaScript it was handed evaluates to: the collection, iterator, generator
//! and string-interning paths of the engine answer what the language defines for them, and a
//! run that uses them reports no error. The rows below differ along WHICH of those paths the
//! program drives — a map emptied while an iterator over it is live, the same for a set, a
//! generator driven past the end of its body, and a long substring used as a property key —
//! because the rule is a property of the engine running the language rather than of any one
//! script.
//!
//! Each program hands its computed value back through a header of the request event object, so
//! the assertion reads what the ENGINE produced out of the result document `TestFunction`
//! serves, through the same path a client takes.

use ::serde_json::Value as Json;

use crate::distribution_lifecycle::{emulator, Node};
use crate::function_test_run::{create_one, test_function, VIEWER_REQUEST_EVENT};

/// The request header each program reports its computed value in. A header of the event
/// object, because a function's result IS the event object it returned.
const PROBE_HEADER: &str = "x-probe";

/// One program the engine is asked to compute, and the value its computation must come to.
struct Program {
    case: &'static str,
    /// The body of the handler, which reports its value in [`PROBE_HEADER`].
    body: &'static str,
    /// The value that header must carry, which is what the language defines for the program.
    probe: &'static str,
}

/// Every rule below is asserted over these programs.
fn programs() -> Vec<Program> {
    vec![
        Program {
            // `Map.prototype.clear` "removes all key/value pairs from the Map object", and an
            // iterator taken before it is left with nothing further to visit.
            case: "a map emptied while an iterator over it is live",
            body: "\x20   var map = new Map([['a', 1], ['b', 2], ['c', 3]]);\n\
                   \x20   var entries = map.entries();\n\
                   \x20   var first = entries.next().value.join('=');\n\
                   \x20   map.clear();\n\
                   \x20   var done = entries.next().done;\n\
                   \x20   map.set('d', 4);\n\
                   \x20   var value = first + '|' + done + '|' + map.size + '|' +\n\
                   \x20       Array.from(map.keys()).join(',');\n\
                   \x20   event.request.headers['x-probe'] = { value: value };\n",
            probe: "a=1|true|1|d",
        },
        Program {
            // `Set.prototype.clear` "removes all elements from the Set object": the same rule
            // on the other collection the engine serves it for.
            case: "a set emptied while an iterator over it is live",
            body: "\x20   var set = new Set(['a', 'b', 'c']);\n\
                   \x20   var values = set.values();\n\
                   \x20   var first = values.next().value;\n\
                   \x20   set.clear();\n\
                   \x20   var done = values.next().done;\n\
                   \x20   set.add('d');\n\
                   \x20   var value = first + '|' + done + '|' + set.size + '|' +\n\
                   \x20       Array.from(set).join(',');\n\
                   \x20   event.request.headers['x-probe'] = { value: value };\n",
            probe: "a|true|1|d",
        },
        Program {
            // A generator is suspended at each `yield` and is done once its body returns, so
            // one driven by hand, then by a spread, then once more past its end reports what
            // it yielded in order and then nothing.
            case: "a generator driven past the end of its body",
            body: "\x20   function* counter(limit) {\n\
                   \x20       for (var index = 0; index < limit; index++) { yield index; }\n\
                   \x20   }\n\
                   \x20   var generator = counter(4);\n\
                   \x20   var taken = [generator.next().value, generator.next().value];\n\
                   \x20   var rest = Array.from(generator);\n\
                   \x20   var value = taken.join(',') + '|' + rest.join(',') + '|' +\n\
                   \x20       generator.next().done;\n\
                   \x20   event.request.headers['x-probe'] = { value: value };\n",
            probe: "0,1|2,3|true",
        },
        Program {
            // A property key is a string however long it is, so a long substring names the
            // same property it was written with and reads back as itself.
            case: "a long substring used as a property key",
            body: "\x20   var text = 'k'.repeat(5000) + 'tail';\n\
                   \x20   var key = text.substring(0, 4100);\n\
                   \x20   var holder = {};\n\
                   \x20   holder[key] = 'held';\n\
                   \x20   var names = Object.keys(holder);\n\
                   \x20   var value = key.length + '|' + holder[key] + '|' +\n\
                   \x20       (names.length === 1 && names[0] === key);\n\
                   \x20   event.request.headers['x-probe'] = { value: value };\n",
            probe: "4100|held|true",
        },
    ]
}

/// The value the result document reports in [`PROBE_HEADER`] of the returned request object.
fn probed(result: &Node, case: &str, raw: &str) -> String {
    let output = result
        .text_at("FunctionOutput")
        .unwrap_or_else(|| panic!("case {case:?}: the result carries no FunctionOutput: {raw}"));
    let document: Json = ::serde_json::from_str(output)
        .unwrap_or_else(|error| panic!("case {case:?}: expected JSON, got {output:?} ({error})"));
    document
        .pointer(&format!("/request/headers/{PROBE_HEADER}/value"))
        .and_then(Json::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the returned event object carries no probe: {output}")
        })
        .to_string()
}

/// RULE: the value a run reports is what the JavaScript it ran evaluates to, over every path
/// of the engine the program drives, and such a run reports no error.
#[tokio::test]
async fn the_engine_computes_what_the_language_defines_for_the_program_it_runs() {
    let router = emulator();

    for (index, program) in programs().into_iter().enumerate() {
        let case = program.case;
        let name = format!("computed_{index}");
        let code = format!(
            "function handler(event) {{\n{}\x20   return event.request;\n}}\n",
            program.body
        );
        let etag = create_one(&router, &name, &code).await;

        let answer =
            test_function(&router, &name, None, VIEWER_REQUEST_EVENT.as_bytes(), &etag).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200 from the test, got {} with {}",
            answer.status, answer.raw
        );
        let result = answer.root();
        let message = result.text_at("FunctionErrorMessage").unwrap_or_default();
        assert_eq!(
            message, "",
            "case {case:?}: a run of this program reports no error, got {message:?}"
        );
        let value = probed(result, case, &answer.raw);
        assert_eq!(
            value, program.probe,
            "case {case:?}: expected the computed value {:?}, got {value:?}",
            program.probe
        );
    }
}
