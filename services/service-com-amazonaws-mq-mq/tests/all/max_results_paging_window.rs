// SPDX-License-Identifier: CC0-1.0

//! The `maxResults` paging window, driven over the wire on every paginated operation of
//! this service.
//!
//! RULE: Amazon MQ serves only a page size inside the window its `maxResults` member
//! documents — "This value must be an integer from 5 to 100", the sentence every
//! paginated request shape of this service carries
//! (`smithy_query(query="shape", shape="ListBrokersRequest,ListConfigurationsRequest,
//! ListConfigurationRevisionsRequest,DescribeBrokerEngineTypesRequest,
//! DescribeBrokerInstanceOptionsRequest")`), the same window the output member that
//! reports the page size back is typed to (`__integerMin5Max100`, `@range(min: 5, max:
//! 100)`). A page size outside that window is REFUSED before anything is reported —
//! `BadRequestException` (400) whose `errorAttribute` names `maxResults` and whose
//! sentence states the rejected value and both bounds — even where the member's own
//! modelled `@range(min: 1, max: 100)` would admit it.
//!
//! The tables span what the rule generalises over: every paginated operation of this
//! service, crossed with each published bound of the window, one and more past each
//! bound, and the sizes between the modelled range's floor and the documented one.

use serde_json::Value;

use crate::broker_lifecycle::{create_body, string_at, Mq};

/// The floor of the documented window, from the `maxResults` member's own documentation
/// quoted in this file's header. Written here rather than read off the crate so the
/// table pins the window the service must serve, not whatever the crate currently holds.
const DOCUMENTED_FLOOR: i32 = 5;

/// The ceiling of the same documented window.
const DOCUMENTED_CEILING: i32 = 100;

/// The input member a refusal must name, for `BadRequestException$errorAttribute`.
const MEMBER: &str = "maxResults";

/// Amazon MQ's sentence for a page size outside the window, as the catalog and
/// configuration listings word it: fixed text with the rejected value from the request
/// between the first brackets and the window's own bounds after it.
fn catalog_sentence(value: i32) -> String {
    format!("Max results value [{value}] must be between [{DOCUMENTED_FLOOR}] and [{DOCUMENTED_CEILING}].")
}

/// The same refusal as the BROKER listing words it: Amazon MQ names what that listing
/// counts, and states the same window.
fn broker_sentence(value: i32) -> String {
    format!(
        "Invalid max results value [{value}]. Number of broker instances should be between \
         [{DOCUMENTED_FLOOR}] and [{DOCUMENTED_CEILING}]."
    )
}

/// One paginated operation: its name, the path it is bound to, the member its answer
/// reports its entries in, whether its output models a `MaxResults` member at all
/// (`ListBrokersResponse` does not, see `smithy_query(query="shape",
/// shape="ListBrokersResponse")`), and the sentence it refuses a page size outside the
/// window with.
struct Paginated {
    operation: &'static str,
    path: String,
    entries: &'static str,
    reports_page_size: bool,
    sentence: fn(i32) -> String,
}

/// Every paginated operation of this service, with the one broker and the one
/// configuration the broker/configuration listings need in order to have something to
/// page at all.
async fn paginated_operations(mq: &Mq) -> Vec<Paginated> {
    let (status, created) = mq.create_broker(create_body("paging-window")).await;
    assert_eq!(
        status, 200,
        "setup: creating a broker expected 200, got {status} {created:?}"
    );
    let (status, code, configuration) = mq.create_configuration("paging-window").await;
    assert_eq!(
        status, 200,
        "setup: creating a configuration expected 200, got {status} {code:?} {configuration:?}"
    );
    let configuration_id = string_at(&configuration, "/id");

    vec![
        Paginated {
            operation: "DescribeBrokerEngineTypes",
            path: "/v1/broker-engine-types".to_string(),
            entries: "brokerEngineTypes",
            reports_page_size: true,
            sentence: catalog_sentence,
        },
        Paginated {
            operation: "DescribeBrokerInstanceOptions",
            path: "/v1/broker-instance-options".to_string(),
            entries: "brokerInstanceOptions",
            reports_page_size: true,
            sentence: catalog_sentence,
        },
        Paginated {
            operation: "ListBrokers",
            path: "/v1/brokers".to_string(),
            entries: "brokerSummaries",
            reports_page_size: false,
            sentence: broker_sentence,
        },
        Paginated {
            operation: "ListConfigurations",
            path: "/v1/configurations".to_string(),
            entries: "configurations",
            reports_page_size: true,
            sentence: catalog_sentence,
        },
        Paginated {
            operation: "ListConfigurationRevisions",
            path: format!("/v1/configurations/{configuration_id}/revisions"),
            entries: "revisions",
            reports_page_size: true,
            sentence: catalog_sentence,
        },
    ]
}

/// One call, reporting the status, the error type the restJson1 header names and the
/// body. The error type is read from `x-amzn-errortype`, the header a client branches
/// on, so an absent header reads as no code at all.
async fn call(mq: &Mq, path: &str, query: &str) -> (u16, String, Value) {
    let path = if query.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{query}")
    };
    let (status, headers, bytes) = mq.call_raw("GET", &path, None).await;
    let code = headers
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, code, body)
}

/// RULE, refusal half: a page size outside the documented window is refused by every
/// paginated operation, naming the member and stating the window.
#[tokio::test]
async fn a_page_size_outside_the_documented_window_is_refused_naming_the_member() {
    let mq = Mq::new("us-east-1");
    let operations = paginated_operations(&mq).await;

    // Each bound's outside: one past it, further past it, and — below the floor — the
    // sizes the member's own modelled `@range` would still admit (1..=4), which is where
    // the documented window is tighter than the model.
    let outside: Vec<(&str, i32)> = vec![
        ("one below the floor", DOCUMENTED_FLOOR - 1),
        ("two below the floor", DOCUMENTED_FLOOR - 2),
        ("the modelled range's own floor", 1),
        ("zero", 0),
        ("negative", -1),
        ("one above the ceiling", DOCUMENTED_CEILING + 1),
        ("far above the ceiling", DOCUMENTED_CEILING * 10),
    ];

    for operation in &operations {
        for (what, value) in &outside {
            let case = format!("{} / {what} (maxResults={value})", operation.operation);
            let (status, code, body) = call(&mq, &operation.path, &format!("maxResults={value}")).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                code, "BadRequestException",
                "case {case:?}: expected the modelled error type in x-amzn-errortype, \
                 got {code:?} {body:?}"
            );
            assert_eq!(
                body.get("errorAttribute").and_then(Value::as_str),
                Some(MEMBER),
                "case {case:?}: the refusal must name the member at fault, got {body:?}"
            );
            assert_eq!(
                body.get("message").and_then(Value::as_str),
                Some((operation.sentence)(*value).as_str()),
                "case {case:?}: unexpected sentence in {body:?}"
            );
            assert!(
                body.get(operation.entries).is_none(),
                "case {case:?}: a refused request reports no entries, got {body:?}"
            );
        }
    }
}

/// RULE, service half: every page size INSIDE the window is served, the published bounds
/// included, and the answer reports the page size it used.
#[tokio::test]
async fn every_page_size_inside_the_documented_window_is_served() {
    let mq = Mq::new("eu-west-1");
    let operations = paginated_operations(&mq).await;

    // Both published bounds, one inside each, and the documented default.
    let inside = [
        DOCUMENTED_FLOOR,
        DOCUMENTED_FLOOR + 1,
        20,
        DOCUMENTED_CEILING - 1,
        DOCUMENTED_CEILING,
    ];

    for operation in &operations {
        for size in inside {
            let case = format!("{} / maxResults={size}", operation.operation);
            let (status, code, body) = call(&mq, &operation.path, &format!("maxResults={size}")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a page size inside the window must be served, \
                 got {status} {code:?} {body:?}"
            );
            assert_eq!(
                body.get("maxResults").and_then(Value::as_i64),
                operation.reports_page_size.then_some(i64::from(size)),
                "case {case:?}: the answer must report the page size it used wherever its \
                 output models one, got {body:?}"
            );
            let entries = body.get(operation.entries).and_then(Value::as_array);
            assert!(
                entries.is_some_and(|entries| entries.len() <= usize::try_from(size).unwrap_or(0)),
                "case {case:?}: expected at most {size} entries in {}, got {body:?}",
                operation.entries
            );
        }
    }
}

/// RULE, corollary: the page size an answer reports is always one the same operation
/// would serve back, so a client that echoes it is never refused. Reading it back for
/// every operation whose output models the member also pins that no listing reports a
/// size outside the window when the request named none.
#[tokio::test]
async fn the_page_size_an_answer_reports_is_one_the_service_accepts() {
    let mq = Mq::new("ap-southeast-2");
    let operations = paginated_operations(&mq).await;

    for operation in operations.iter().filter(|op| op.reports_page_size) {
        let case = format!("{} / no maxResults", operation.operation);
        let (status, code, body) = call(&mq, &operation.path, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {code:?} {body:?}"
        );
        let reported = body
            .get("maxResults")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: expected a maxResults in {body:?}"));
        assert!(
            (i64::from(DOCUMENTED_FLOOR)..=i64::from(DOCUMENTED_CEILING)).contains(&reported),
            "case {case:?}: the reported page size must be inside \
             [{DOCUMENTED_FLOOR}, {DOCUMENTED_CEILING}], got {reported}"
        );

        let echoed = format!("maxResults={reported}");
        let (status, code, body) = call(&mq, &operation.path, &echoed).await;
        assert_eq!(
            status, 200,
            "case {case:?}: echoing the reported page size {reported} must be served, \
             got {status} {code:?} {body:?}"
        );
    }
}
