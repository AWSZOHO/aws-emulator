// SPDX-License-Identifier: CC0-1.0

//! What a Run Command HISTORY read says when it refuses a filter: the wording
//! `ListCommands` and `ListCommandInvocations` answer a filter the listing cannot serve
//! with.
//!
//! Every case goes through the front door a client uses: the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.
//!
//! The rules under test, each over a table whose rows differ along the filter KEY, the VALUE
//! it carries, the filter's place in the list and which of the two listings reads it:
//!
//! * a value a filter key cannot take is refused at the FILTER — the value and the key it was
//!   carried for — rather than as a constraint violation of the member it arrived in, so a
//!   client maps the refusal back to the filter it sent. A value that is no instant for one of
//!   the two instant keys is stated as the service prints that filter's values, inside
//!   brackets; a value outside an enumerated key's set is stated on its own;
//! * the two instant keys bound ONE span from either side, so a start that is not before the
//!   end names a window no command could have been invoked in — refused naming both bounds,
//!   written as the service writes an instant.

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::commands;

use crate::parameter_store::{call, error_code, error_message, router};

/// The two listings the rules hold for: the command history, and the invocations of one
/// command.
const LISTINGS: [&str; 2] = ["ListCommands", "ListCommandInvocations"];

/// One filter, as the modelled `CommandFilter` carries it.
fn filter(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": value })
}

/// Assert `response` is the 400 `ValidationException` carrying `expected`.
fn assert_refused(case: &str, status: u16, response: &Value, expected: &str) {
    assert_eq!(
        (status, error_code(response).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {response}"
    );
    let message = error_message(response);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// RULE: a value a filter key cannot take is refused at the filter, naming the value and the
/// key — whichever listing read it, and wherever the filter stood in the list.
#[tokio::test]
async fn a_filter_value_a_key_cannot_take_is_refused_naming_the_key() {
    let router = router();

    // (case, the key, the value, the sentence the refusal carries): both instant keys over
    // values that name no instant, and both enumerated keys over values outside their sets.
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a word where the earlier bound takes an instant",
            "InvokedAfter",
            "yesterday",
            commands::filter_value_is_no_instant("InvokedAfter", "yesterday"),
        ),
        (
            "a date with no time of day, for the later bound",
            "InvokedBefore",
            "2024-07-07",
            commands::filter_value_is_no_instant("InvokedBefore", "2024-07-07"),
        ),
        (
            "an instant whose month is no month",
            "InvokedAfter",
            "2024-13-07T00:00:00Z",
            commands::filter_value_is_no_instant("InvokedAfter", "2024-13-07T00:00:00Z"),
        ),
        (
            "a status no command of this listing reaches",
            "Status",
            "Nonesuch",
            commands::filter_value_outside_the_set("Status", "Nonesuch"),
        ),
        (
            "a stage outside the two a command is at",
            "ExecutionStage",
            "Halfway",
            commands::filter_value_outside_the_set("ExecutionStage", "Halfway"),
        ),
    ];

    for (case, key, value, expected) in rows {
        for listing in LISTINGS {
            // `ExecutionStage` narrows the history by a stage; the sibling listing reads the
            // same key, so both are held to the same set.
            let first = format!("{case}, the only filter, through {listing}");
            let body = json!({ "Filters": [filter(key, value)] });
            let (status, parsed) = call(&router, listing, &body).await;
            assert_refused(&first, status, &parsed, &expected);

            // The same refusal with the filter LATER in the list: what a key admits belongs
            // to the key and the listing, not to the filter's place.
            let later = format!("{case}, the second filter, through {listing}");
            let body = json!({
                "Filters": [filter("DocumentName", AGENT), filter(key, value)],
            });
            let (status, parsed) = call(&router, listing, &body).await;
            assert_refused(&later, status, &parsed, &expected);
        }
    }
}

/// A command document, used as a second filter's value where a row needs one.
const AGENT: &str = "AWS-UpdateSSMAgent";

/// RULE: the two instant keys bound one span, so a start that is not before the end is
/// refused naming both bounds — written the way this service writes an instant.
#[tokio::test]
async fn an_invocation_window_that_holds_no_instant_is_refused_naming_both_bounds() {
    let router = router();

    // (case, the earlier bound, the later bound, the sentence the refusal carries, or `None`
    // for a window the listing is served on): bounds inverted by a year, by a second, equal
    // to each other, and in the order a window holds.
    let rows: Vec<(&str, &str, &str, Option<String>)> = vec![
        (
            "a start a year past the end",
            "2030-01-01T00:00:00Z",
            "2029-01-01T00:00:00Z",
            Some(commands::invoked_window_message(
                "2030-01-01T00:00Z",
                "2029-01-01T00:00Z",
            )),
        ),
        (
            "bounds whose seconds are not zero, so the seconds are written",
            "2030-01-01T00:00:30Z",
            "2029-12-31T23:59:59Z",
            Some(commands::invoked_window_message(
                "2030-01-01T00:00:30Z",
                "2029-12-31T23:59:59Z",
            )),
        ),
        (
            "a start one second past the end",
            "2030-01-01T00:00:01Z",
            "2030-01-01T00:00:00Z",
            Some(commands::invoked_window_message(
                "2030-01-01T00:00:01Z",
                "2030-01-01T00:00Z",
            )),
        ),
        (
            "bounds equal to each other, so the window holds no instant",
            "2030-01-01T12:00:00Z",
            "2030-01-01T12:00:00Z",
            Some(commands::invoked_window_message(
                "2030-01-01T12:00Z",
                "2030-01-01T12:00Z",
            )),
        ),
        (
            "a start before the end, which is a window",
            "2029-01-01T00:00:00Z",
            "2030-01-01T00:00:00Z",
            None,
        ),
    ];

    for (case, after, before, refusal) in rows {
        for listing in LISTINGS {
            let case = format!("{case}, through {listing}");
            let body = json!({
                "Filters": [filter("InvokedAfter", after), filter("InvokedBefore", before)],
            });
            let (status, parsed) = call(&router, listing, &body).await;
            match &refusal {
                Some(expected) => assert_refused(&case, status, &parsed, expected),
                None => assert_eq!(
                    status, 200,
                    "case {case:?}: expected the listing to be served, got {status} with \
                     {parsed}"
                ),
            }
        }
    }

    // ONE of the two bounds states no window to be refused for: a listing narrowed by a
    // single instant key is served.
    for key in ["InvokedAfter", "InvokedBefore"] {
        let body = json!({ "Filters": [filter(key, "2030-01-01T00:00:00Z")] });
        let (status, parsed) = call(&router, "ListCommands", &body).await;
        assert_eq!(
            status, 200,
            "one {key} filter states no window: expected the listing to be served, got \
             {status} with {parsed}"
        );
    }
}
