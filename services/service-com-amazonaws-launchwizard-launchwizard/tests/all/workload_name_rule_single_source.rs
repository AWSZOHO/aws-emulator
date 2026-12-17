// SPDX-License-Identifier: CC0-1.0

//! The modelled `WorkloadName` length/pattern rule has ONE statement in this crate —
//! `state::WORKLOAD_NAME_MIN_LEN` / `WORKLOAD_NAME_MAX_LEN` / `WORKLOAD_NAME_PATTERN`,
//! pinned to `smithy-model/` by [`the_workload_name_rule_is_the_models`] and judged by the
//! framework's own constraint walk (`state::is_workload_name`) — and BOTH places that
//! judge a workload name are built from it: the walk the request boundary runs over the
//! `workloadName` an operation carries, and the shape check the ICON ADDRESS of a
//! catalogue entry is read back through.
//!
//! This suite drives the same label through an operation on each side of that shared
//! statement — `GetWorkload`, which names a workload on an input member, and the icon
//! address `GetWorkload` publishes for an entry, whose path segment is read back outside
//! any input shape — and requires the two to agree label for label: a label the rule
//! admits is never answered as a malformed request and always reads back out of the
//! address it was written into, and a label the rule refuses is answered as a malformed
//! request and reads back as no address at all.
//!
//! The rows differ along what the rule generalises over: the LENGTH of the label (the
//! floor, the ceiling and one past it), its leading character (letter, digit, hyphen,
//! underscore), the character set of the rest (the admitted alphanumerics, hyphen and
//! underscore, against space, dot, path and query punctuation, and a character outside
//! ASCII), and the catalogue entry it does or does not name.

use serde_json::{json, Value};

use crate::harness::{catalogue, Harness};
// The tagging suite owns reading this service's model off disk; reached from here rather
// than rebuilt, so two suites cannot disagree about where the model is or how a shape's
// traits are read out of it.
use crate::resource_tagging::{model, shape_traits};
use service_com_amazonaws_launchwizard_launchwizard::state;
use service_com_amazonaws_launchwizard_launchwizard::state::workload_icons::{
    icon_path, workload_in_icon_path,
};

/// The wire error code and HTTP status a refusal about the shape of a member's value
/// carries (`smithy_query(query="shape",shape="ValidationException")`: `errorKind:
/// client`, `httpError: 400`).
const VALIDATION_CODE: &str = "ValidationException";
/// See [`VALIDATION_CODE`].
const VALIDATION_STATUS: u16 = 400;

/// The code and status a lookup of a well-formed name the catalogue does not hold is
/// answered with (`smithy_query(query="shape",shape="ResourceNotFoundException")`:
/// `errorKind: client`, `httpError: 404`).
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";
/// See [`NOT_FOUND_CODE`].
const NOT_FOUND_STATUS: u16 = 404;

/// One label, and whether the ONE statement of the rule admits it.
struct Row {
    case: &'static str,
    label: String,
    admitted: bool,
}

/// The decoded path segments of `path`, as the serving route reads them off a request.
fn path_segments(path: &str) -> Vec<String> {
    path.strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .map(ToString::to_string)
        .collect()
}

/// The `workloadName` the icon address built for `label` reads back, as an owned answer,
/// or `None` when that address names no workload at all.
fn reads_back(label: &str) -> Option<String> {
    workload_in_icon_path(&path_segments(&icon_path(label))).map(ToString::to_string)
}

/// The labels this suite drives through both judgements, built from the restated bounds
/// rather than from literals so a row cannot assert a length the crate does not enforce.
fn rows() -> Vec<Row> {
    let ceiling = state::WORKLOAD_NAME_MAX_LEN as usize;
    let floor = state::WORKLOAD_NAME_MIN_LEN as usize;
    vec![
        Row {
            case: "a label at the length floor",
            label: "a".repeat(floor),
            admitted: true,
        },
        Row {
            case: "a published catalogue key",
            label: "SAP".to_string(),
            admitted: true,
        },
        Row {
            case: "every character class the pattern admits",
            label: "Mixed-Name_1".to_string(),
            admitted: true,
        },
        Row {
            case: "a label at the length ceiling",
            label: "A".repeat(ceiling),
            admitted: true,
        },
        Row {
            case: "a label one character past the length ceiling",
            label: "A".repeat(ceiling + 1),
            admitted: false,
        },
        Row {
            case: "a label far past the length ceiling",
            label: "A".repeat(ceiling * 3),
            admitted: false,
        },
        Row {
            case: "a label below the length floor",
            label: String::new(),
            admitted: false,
        },
        Row {
            case: "a label starting with a digit",
            label: "9SAP".to_string(),
            admitted: false,
        },
        Row {
            case: "a label starting with a hyphen",
            label: "-SAP".to_string(),
            admitted: false,
        },
        Row {
            case: "a label starting with an underscore",
            label: "_SAP".to_string(),
            admitted: false,
        },
        Row {
            case: "a label carrying a space",
            label: "SAP icon".to_string(),
            admitted: false,
        },
        Row {
            case: "a label carrying a dot",
            label: "SAP.v2".to_string(),
            admitted: false,
        },
        Row {
            case: "a label carrying a path separator",
            label: "SAP/extra".to_string(),
            admitted: false,
        },
        Row {
            case: "a label carrying query punctuation",
            label: "SAP?x=1".to_string(),
            admitted: false,
        },
        Row {
            case: "a label of nothing but traversal",
            label: "..".to_string(),
            admitted: false,
        },
        Row {
            case: "a label carrying a character outside ASCII",
            label: "SAP\u{e9}".to_string(),
            admitted: false,
        },
    ]
}

#[test]
fn the_workload_name_rule_is_the_models() {
    // The rule is RESTATED in Rust because the value it judges on the icon-address side
    // reaches this service outside any operation input — the catalogue key in a request
    // path — so no generated schema carries the shape's constraints for it. This pins the
    // restatement to the model, so a model refresh that moved a bound fails here instead
    // of leaving the emulator judging an address by a stale rule.
    let model = model();
    let traits = shape_traits(&model, "WorkloadName");
    assert_eq!(
        traits["smithy.api#length"]["min"],
        json!(state::WORKLOAD_NAME_MIN_LEN),
        "WorkloadName's modelled length floor must be the one this crate judges by, got \
         {traits}"
    );
    assert_eq!(
        traits["smithy.api#length"]["max"],
        json!(state::WORKLOAD_NAME_MAX_LEN),
        "WorkloadName's modelled length ceiling must be the one this crate judges by, got \
         {traits}"
    );
    assert_eq!(
        traits["smithy.api#pattern"],
        json!(state::WORKLOAD_NAME_PATTERN),
        "WorkloadName's modelled pattern must be the one this crate judges by, got {traits}"
    );
}

#[tokio::test]
async fn both_workload_name_judgements_follow_the_same_statement_of_the_rule() {
    let harness = Harness::new();
    let published = catalogue(&harness).await;
    assert!(
        !published.is_empty(),
        "the catalogue must publish an entry for a row to name one, got {published:?}"
    );

    for row in rows() {
        let case = row.case;
        let label = row.label.as_str();

        // The statement itself, as the crate holds it.
        assert_eq!(
            state::is_workload_name(label),
            row.admitted,
            "case {case:?}: expected the rule to {} this label, got the opposite",
            if row.admitted { "admit" } else { "refuse" }
        );

        // Side one: the ICON ADDRESS of a catalogue entry, whose name segment is read
        // back out of a request path.
        let read_back = reads_back(label);
        let expected = row.admitted.then_some(label);
        assert_eq!(
            read_back.as_deref(),
            expected,
            "case {case:?}: expected the icon address to read back {expected:?}, got \
             {read_back:?}"
        );

        // Side two: `GetWorkload`, which names a workload on an input member the request
        // boundary runs the same walk over. A label the rule refuses is a malformed
        // request; a label it admits is judged by the catalogue instead — the entry when
        // it holds one, the modelled 404 when it does not, never a malformed request.
        let request = json!({"workloadName": label});
        let reply = harness.send("POST", "/getWorkload", Some(&request)).await;
        if row.admitted {
            let resolves = published.iter().any(|name| name == label);
            let (status, code) = if resolves {
                (200, None)
            } else {
                (NOT_FOUND_STATUS, Some(NOT_FOUND_CODE))
            };
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (status, code),
                "case {case:?}: expected GetWorkload to answer HTTP {status} {code:?} for a \
                 label the rule admits, got HTTP {} {:?} with body {}",
                reply.status,
                reply.error_code,
                reply.body
            );
            if resolves {
                let reported = reply.body["workload"]["workloadName"].as_str();
                assert_eq!(
                    reported,
                    Some(label),
                    "case {case:?}: expected the entry named by the label, got {reported:?}"
                );
            }
        } else {
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (VALIDATION_STATUS, Some(VALIDATION_CODE)),
                "case {case:?}: expected GetWorkload to answer HTTP {VALIDATION_STATUS} \
                 {VALIDATION_CODE:?} for a label the rule refuses, got HTTP {} {:?} with body \
                 {}",
                reply.status,
                reply.error_code,
                reply.body
            );
            // A refusal states the rule, not the rejected label.
            let message = reply
                .body
                .get("message")
                .or_else(|| reply.body.get("Message"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                !message.is_empty(),
                "case {case:?}: a refusal must word what was wrong with the request, got body \
                 {}",
                reply.body
            );
        }
    }
}

#[tokio::test]
async fn every_published_entry_is_a_label_the_shared_rule_admits() {
    // The rule is what the catalogue's own keys are: every entry the service publishes is
    // addressable, which is the property the icon address of an entry rests on. One row
    // per published entry, so this holds for the catalogue rather than for one entry.
    let harness = Harness::new();
    for name in catalogue(&harness).await {
        assert!(
            state::is_workload_name(&name),
            "case {name:?}: a published catalogue key must be a label the rule admits"
        );
        let read_back = reads_back(&name);
        assert_eq!(
            read_back.as_deref(),
            Some(name.as_str()),
            "case {name:?}: the icon address of a published entry must read back that \
             entry, got {read_back:?}"
        );
    }
}
