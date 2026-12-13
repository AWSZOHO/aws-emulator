// SPDX-License-Identifier: CC0-1.0

//! The unit tests of [`super`], moved out of it unchanged.

use super::*;

/// One selected field, as a case writes one.
fn selected(key: &str, name: &str, arguments: Json, selections: Vec<SelectedField>) -> SelectedField {
    SelectedField {
        key: key.to_string(),
        name: name.to_string(),
        arguments: arguments.as_object().cloned().unwrap_or_default(),
        selections,
        location: None,
    }
}

/// `info.selectionSetGraphQL` is the SELECTION, so it carries what the list of names does
/// not: the alias a selection answers under, the arguments it selects with and the
/// sub-selection of each selected field. A field that selects nothing has no selection set.
#[test]
fn the_selection_set_is_written_as_the_document_wrote_it() {
    // The rows differ along what the selection carries: nothing, plain fields, an alias,
    // arguments of every literal form, and a nested sub-selection.
    let cases: [(&str, Vec<SelectedField>, &str); 6] = [
        ("a scalar field, which selects nothing", Vec::new(), ""),
        (
            "two plain fields",
            vec![
                selected("id", "id", Json::Null, Vec::new()),
                selected("name", "name", Json::Null, Vec::new()),
            ],
            "{\n  id\n  name\n}",
        ),
        (
            "a selection answering under an alias",
            vec![selected("mine", "id", Json::Null, Vec::new())],
            "{\n  mine: id\n}",
        ),
        (
            "arguments of each literal form",
            vec![selected(
                "item",
                "item",
                json!({"id": "a", "size": 2, "live": true, "tags": ["x", "y"]}),
                Vec::new(),
            )],
            "{\n  item(id: \"a\", size: 2, live: true, tags: [\"x\", \"y\"])\n}",
        ),
        (
            "an input object, whose members GraphQL writes bare",
            vec![selected("item", "item", json!({"by": {"id": "a"}}), Vec::new())],
            "{\n  item(by: {id: \"a\"})\n}",
        ),
        (
            "a nested sub-selection",
            vec![selected(
                "author",
                "author",
                Json::Null,
                vec![
                    selected("name", "name", Json::Null, Vec::new()),
                    selected(
                        "posts",
                        "posts",
                        Json::Null,
                        vec![selected("title", "title", Json::Null, Vec::new())],
                    ),
                ],
            )],
            "{\n  author {\n    name\n    posts {\n      title\n    }\n  }\n}",
        ),
    ];
    for (case, selections, expected) in cases {
        let written = selection_set_graphql(&selections, 0);
        assert_eq!(
            written, expected,
            "case {case:?}: expected {expected:?}, got {written:?}"
        );
    }
}

/// A field-level log record leaves the request's own fields out, whatever else the event
/// carries, because that is where a caller presents its authorization material.
#[test]
fn a_logged_event_carries_everything_but_the_requests_own_fields() {
    let event = json!({
        "arguments": {"id": "a"},
        "identity": {"resolverContext": {"who": "someone"}},
        "source": Json::Null,
        "request": {"headers": {"authorization": "a-token-a-caller-presented"}},
        "info": {"fieldName": "item"},
        "stash": {},
        "prev": Json::Null,
    });
    let logged = loggable_event(&event);
    assert_eq!(
        logged.get("request"),
        None,
        "case a logged event: expected the request's own fields to be left out, got {logged}"
    );
    for member in ["arguments", "identity", "source", "info", "stash", "prev"] {
        assert_eq!(
            logged.get(member),
            event.get(member),
            "case a logged event: expected {member:?} to be carried as the event has it, \
                 got {logged}"
        );
    }
    assert!(
        !logged.to_string().contains("a-token-a-caller-presented"),
        "case a logged event: expected no part of the material a caller presented, got \
             {logged}"
    );
}

/// One element of a batched answer is the ANSWER of the sibling it belongs to: the per-item
/// envelope's own `data` where AppSync itself reads the element onto the field, the element
/// as the function returned it where the step's definition renders the field from it, and
/// either way the error an item that failed reports.
#[test]
fn one_element_of_a_batched_answer_is_read_as_the_envelope_or_as_the_value() {
    /// One row: what a failing assertion calls it, who reads the element onto the field, the
    /// element read, and what the sibling it belongs to resolved to — `Err` carrying
    /// `(errorType, message)` for the sibling that did not resolve.
    type Element = (
        &'static str,
        ItemMapping,
        Json,
        Result<Json, (Option<&'static str>, &'static str)>,
    );

    // The rows differ along the FORM of the element — the envelope carrying a value, the
    // envelope reporting an error of its own item (with and without a class), an envelope
    // whose value is nothing, and the values an answer carries as they stand (an object, a
    // scalar, an empty object and one that only looks like an envelope) — and along WHO
    // reads it onto the field.
    let cases: [Element; 12] = [
        (
            "an envelope carrying the item's value",
            ItemMapping::Envelope,
            json!({"data": {"id": "a"}}),
            Ok(json!({"id": "a"})),
        ),
        (
            "an envelope a definition renders the field from",
            ItemMapping::Definition,
            json!({"data": {"id": "a"}}),
            Ok(json!({"data": {"id": "a"}})),
        ),
        (
            "an envelope reporting an error of its own item",
            ItemMapping::Envelope,
            json!({"data": null, "errorMessage": "no such item", "errorType": "NotFound"}),
            Err((Some("NotFound"), "no such item")),
        ),
        (
            "an error of its own item a definition would have been handed",
            ItemMapping::Definition,
            json!({"data": null, "errorMessage": "no such item", "errorType": "NotFound"}),
            Err((Some("NotFound"), "no such item")),
        ),
        (
            "an error of its own item that named no class",
            ItemMapping::Envelope,
            json!({"errorMessage": "no such item"}),
            Err((None, "no such item")),
        ),
        (
            "an envelope whose value is nothing",
            ItemMapping::Envelope,
            json!({"data": null}),
            Ok(Json::Null),
        ),
        (
            "an envelope with no error and every member spelled out",
            ItemMapping::Envelope,
            json!({"data": 7, "errorMessage": null, "errorType": null}),
            Ok(json!(7)),
        ),
        (
            "the same envelope a definition renders the field from",
            ItemMapping::Definition,
            json!({"data": 7, "errorMessage": null, "errorType": null}),
            Ok(json!({"data": 7, "errorMessage": null, "errorType": null})),
        ),
        (
            "the item's value as it stands",
            ItemMapping::Envelope,
            json!({"id": "a", "title": "a post"}),
            Ok(json!({"id": "a", "title": "a post"})),
        ),
        (
            "a value carrying a member of its own beside the envelope's",
            ItemMapping::Envelope,
            json!({"data": {"id": "a"}, "id": "a"}),
            Ok(json!({"data": {"id": "a"}, "id": "a"})),
        ),
        (
            "a value that is not an object at all",
            ItemMapping::Envelope,
            json!("a scalar"),
            Ok(json!("a scalar")),
        ),
        (
            "an object with no members, which reports no item",
            ItemMapping::Envelope,
            json!({}),
            Ok(json!({})),
        ),
    ];
    for (case, mapping, element, expected) in cases {
        let actual = batched_item(element, mapping);
        match (&actual, &expected) {
            (Ok(value), Ok(wanted)) => assert_eq!(
                value, wanted,
                "case {case:?}: expected the value {wanted}, got {value}"
            ),
            (Err(Failure::Raised(raised)), Err((error_type, message))) => assert_eq!(
                (raised.error_type.as_deref(), raised.message.as_str()),
                (*error_type, *message),
                "case {case:?}: expected the error {error_type:?}/{message:?}, got {raised:?}"
            ),
            _ => panic!("case {case:?}: expected {expected:?}, got {actual:?}"),
        }
    }
}

/// RULE: a Lambda data source's request object names WHICH invocation is made — the `operation`
/// says whether the event is one resolution's own or the list of the merged ones, and the
/// `invocationType` whether the field resolves from the function's answer at all — and a value
/// outside the ones AppSync performs is a request the data source cannot act on, which is
/// refused rather than invoked.
#[test]
fn a_lambda_request_names_the_invocation_or_is_refused() {
    /// One row: what a failing assertion calls it, the request object, the resolver's own
    /// batching size, and either the `(batched, waits)` the invocation is or the sentence the
    /// request is refused with.
    type Row = (
        &'static str,
        Json,
        i32,
        Result<(bool, bool), &'static str>,
    );

    // The rows span what the rule generalises over: each value of either member, the member
    // being absent, a batching size that batches the call itself, and a value of neither
    // member's own set — including one that is not a string at all. Source: the
    // `{"version", "operation", "payload"}` request AppSync documents for a Lambda data
    // source, its `invocationType`, and `InvokeType`'s own two values
    // (`smithy_query(query="shape", shape="InvokeType")`).
    let cases: [Row; 12] = [
        ("an unbatched invocation", json!({"operation": "Invoke"}), 0, Ok((false, true))),
        (
            "the same request under a batching size",
            json!({"operation": "Invoke"}),
            5,
            Ok((true, true)),
        ),
        (
            "a batched invocation",
            json!({"operation": "BatchInvoke"}),
            0,
            Ok((true, true)),
        ),
        (
            "a request naming no operation",
            json!({"payload": {"id": "a"}}),
            0,
            Ok((false, true)),
        ),
        (
            "the synchronous invocation type, stated",
            json!({"operation": "Invoke", "invocationType": "RequestResponse"}),
            0,
            Ok((false, true)),
        ),
        (
            "the fire-and-forget invocation type",
            json!({"operation": "Invoke", "invocationType": "Event"}),
            0,
            Ok((false, false)),
        ),
        (
            "a batched fire-and-forget invocation",
            json!({"operation": "BatchInvoke", "invocationType": "Event"}),
            0,
            Ok((true, false)),
        ),
        (
            "an invocation type stated as null, which states none",
            json!({"operation": "Invoke", "invocationType": Json::Null}),
            0,
            Ok((false, true)),
        ),
        (
            "the operation in the wrong case",
            json!({"operation": "invoke"}),
            0,
            Err("Unsupported operation 'invoke'."),
        ),
        (
            "an operation no data source performs",
            json!({"operation": "Describe"}),
            0,
            Err("Unsupported operation 'Describe'."),
        ),
        (
            "an invocation type outside the two",
            json!({"operation": "Invoke", "invocationType": "DryRun"}),
            0,
            Err("Unsupported invocation type 'DryRun'."),
        ),
        (
            "an invocation type that is not a string at all",
            json!({"operation": "Invoke", "invocationType": 7}),
            0,
            Err("Unsupported invocation type '7'."),
        ),
    ];
    for (case, requested, max_batch_size, expected) in cases {
        let actual = LambdaInvocation::of(&requested, max_batch_size);
        match (&actual, &expected) {
            (Ok(invocation), Ok((batched, waits))) => assert_eq!(
                (invocation.batched, invocation.waits),
                (*batched, *waits),
                "case {case:?}: expected batched {batched} and waiting {waits}, got {invocation:?}"
            ),
            (Err(message), Err(expected)) => assert_eq!(
                message, expected,
                "case {case:?}: expected the refusal {expected:?}, got {message:?}"
            ),
            _ => panic!("case {case:?}: expected {expected:?}, got {actual:?}"),
        }
    }
}

/// RULE: the answer of a batched invocation has to match in size and order the batch it was
/// given, so a list of any other length is refused with the size it had to be and the size it
/// was.
#[test]
fn a_batched_answer_of_the_wrong_length_names_both_sizes() {
    /// One row: what a failing assertion calls it, the size the batch was, the size the answer
    /// was, and the sentence AWS refuses it with, written out.
    type Row = (&'static str, usize, usize, &'static str);

    // The rows differ along how the answer's length misses the batch's: shorter, longer, empty,
    // and a batch of one.
    let cases: [Row; 4] = [
        (
            "an answer shorter than the batch",
            3,
            2,
            "Response from Lambda for Batch invocation must match in size and order the given \
             input batch. Expected list of size 3 but got a list of size 2 instead.",
        ),
        (
            "an answer longer than the batch",
            2,
            5,
            "Response from Lambda for Batch invocation must match in size and order the given \
             input batch. Expected list of size 2 but got a list of size 5 instead.",
        ),
        (
            "an empty answer",
            4,
            0,
            "Response from Lambda for Batch invocation must match in size and order the given \
             input batch. Expected list of size 4 but got a list of size 0 instead.",
        ),
        (
            "a batch of one answered with two",
            1,
            2,
            "Response from Lambda for Batch invocation must match in size and order the given \
             input batch. Expected list of size 1 but got a list of size 2 instead.",
        ),
    ];
    for (case, expected, answered, wanted) in cases {
        let message = batch_size_mismatch(expected, answered);
        assert_eq!(
            message, wanted,
            "case {case:?}: expected {wanted:?}, got {message:?}"
        );
    }
}
