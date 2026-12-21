// SPDX-License-Identifier: CC0-1.0

//! How a constraint one ELEMENT of a list-valued member broke is stated.
//!
//! Every filter of this service's `Describe` family that narrows by a LIST targets one element
//! shape — `ResourceIdMaxLen1600`, `@length(min: 1, max: 1600)` with
//! `@pattern("^[\u{5c}u0020-...]*$")` — and the constraint belongs to that shape rather than to
//! one position of the list, so the refusal is stated at the LIST member: it quotes the whole
//! list the member held and nests the element shape's WHOLE declared constraint set, however
//! many of its elements broke however many of those constraints.
//!
//! The members and their constraints come from the model
//! (`smithy_query(query="shape",shape="ResourceIdsMaxLen1600",
//! model_path="services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/smithy-model/com-amazonaws-applicationautoscaling-anyscalefrontendservice.json")`,
//! and the three operations' input shapes for which member targets it).

use serde_json::{json, Value};

use crate::emulator::{error_code, error_message, Emulator};

/// The element shape's declared maximum length (`ResourceIdMaxLen1600`, `@length.max`).
const MAX_ELEMENT_CHARS: usize = 1600;

/// Its declared minimum length (`@length.min`), which an EMPTY element is below.
const MIN_ELEMENT_CHARS: usize = 1;

/// Its declared `@pattern`, as this service publishes the expression: the model writes it
/// anchored (`^…$`) and the anchors are the model's wrapping rather than part of the grammar a
/// value has to satisfy, so a refusal quotes it without them.
const ELEMENT_PATTERN: &str = r"[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*";

/// One list-valued filter: the operation that takes it, the member as the API spells it, and
/// the path a clause names that member by.
struct ListFilter {
    operation: &'static str,
    member: &'static str,
    path: &'static str,
}

/// Every filter of this service that is a list of `ResourceIdMaxLen1600`.
const LIST_FILTERS: &[ListFilter] = &[
    ListFilter {
        operation: "DescribeScalableTargets",
        member: "ResourceIds",
        path: "resourceIds",
    },
    ListFilter {
        operation: "DescribeScalingPolicies",
        member: "PolicyNames",
        path: "policyNames",
    },
    ListFilter {
        operation: "DescribeScheduledActions",
        member: "ScheduledActionNames",
        path: "scheduledActionNames",
    },
];

/// The message AWS refuses one such list with: the whole list as the member's value, and the
/// element shape's whole constraint set nested inside `Member must satisfy constraint: [ … ]`.
fn expected_message(path: &str, elements: &[String]) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{path}' failed to satisfy constraint: \
         Member must satisfy constraint: [Member must have length less than or equal to \
         {MAX_ELEMENT_CHARS}, Member must have length greater than or equal to \
         {MIN_ELEMENT_CHARS}, Member must satisfy regular expression pattern: \
         {ELEMENT_PATTERN}]",
        elements.join(", ")
    )
}

/// RULE: a constraint one ELEMENT of a list-valued filter broke is refused at the LIST member,
/// quoting the list the caller submitted and listing every constraint the element shape
/// declares.
///
/// Rows differ along WHICH constraint of the element shape was broken (past the length
/// maximum, far past it, and below its minimum), along how many elements of one list break it,
/// and along where the offending element sits beside legal ones — the clause is the same one in
/// every case, because the constraint belongs to the element shape and names its whole set.
/// Each of the three filters that target that shape is driven, including
/// `DescribeScheduledActions`, whose member the representative recording does not name.
#[tokio::test]
async fn a_list_element_outside_its_constraints_is_refused_at_the_list_member() {
    let emulator = Emulator::empty();

    let over_long = "r".repeat(MAX_ELEMENT_CHARS + 1);
    // Far past the maximum rather than one character past it, so the clause does not depend on
    // how much the element overshot by.
    let far_over_long = "r".repeat(MAX_ELEMENT_CHARS * 2);

    let rows: &[(&str, Vec<String>)] = &[
        (
            "one element past the length maximum",
            vec![over_long.clone()],
        ),
        (
            "an over-long element beside a legal one",
            vec!["table/legal".to_string(), over_long.clone()],
        ),
        (
            "two over-long elements in one list",
            vec![over_long.clone(), over_long.clone()],
        ),
        (
            "an empty element, below the length minimum",
            vec![String::new()],
        ),
        (
            "an element far past the length maximum",
            vec![far_over_long.clone()],
        ),
        (
            "an empty element between two legal ones",
            vec![
                "table/first".to_string(),
                String::new(),
                "table/last".to_string(),
            ],
        ),
        (
            "an empty element beside an over-long one",
            vec![String::new(), over_long.clone()],
        ),
    ];

    for filter in LIST_FILTERS {
        for (case, elements) in rows {
            let case = format!("{case} in {}.{}", filter.operation, filter.member);
            let mut request = json!({"ServiceNamespace": "dynamodb"});
            request[filter.member] = json!(elements);
            let (status, body) = emulator.call(filter.operation, request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {body:?}"
            );
            let expected = expected_message(filter.path, elements);
            let actual = error_message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // AT the published maximum, and at the minimum, the same filter is ACCEPTED: what is
        // refused is the element's constraint and not the member.
        for (case, element) in [
            ("an element at the length maximum", "r".repeat(MAX_ELEMENT_CHARS)),
            ("an element at the length minimum", "r".to_string()),
        ] {
            let case = format!("{case} in {}.{}", filter.operation, filter.member);
            let mut request = json!({"ServiceNamespace": "dynamodb"});
            request[filter.member] = json!([element]);
            let (status, body) = emulator.call(filter.operation, request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the request to be accepted, got {status} {body:?}"
            );
        }
    }
}

/// RULE: a constraint the LIST ITSELF declares keeps its own clause — it is about the member's
/// own value rather than about the element shape — so the two refusals stay distinct.
///
/// `ResourceIdsMaxLen1600` is `@length(min: 0, max: 50)`; a list past that maximum states the
/// collection's own requirement, with no nested element set.
#[tokio::test]
async fn a_list_past_its_own_maximum_states_the_collections_own_requirement() {
    /// The list shape's own declared maximum (`ResourceIdsMaxLen1600`, `@length.max`).
    const MAX_ELEMENTS: usize = 50;

    let emulator = Emulator::empty();
    for filter in LIST_FILTERS {
        let elements: Vec<String> = (0..=MAX_ELEMENTS).map(|index| format!("id-{index}")).collect();
        let mut request: Value = json!({"ServiceNamespace": "dynamodb"});
        request[filter.member] = json!(elements);
        let case = format!(
            "{} entries in {}.{}",
            elements.len(),
            filter.operation,
            filter.member
        );
        let (status, body) = emulator.call(filter.operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{}' failed to satisfy constraint: \
             Member must have length less than or equal to {MAX_ELEMENTS}",
            elements.join(", "),
            filter.path
        );
        let actual = error_message(&body);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the collection's own clause ({expected:?}), got {actual:?}"
        );
    }
}
