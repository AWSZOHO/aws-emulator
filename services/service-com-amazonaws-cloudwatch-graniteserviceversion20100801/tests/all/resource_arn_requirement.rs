// SPDX-License-Identifier: CC0-1.0

//! How the operations that address a resource by ARN refuse a `ResourceARN` that names none.
//!
//! The rule under test: **a `ResourceARN` that is not the ARN of a resource this service tags
//! is refused HTTP 400 with the parameter-value fault the operation declares, BEFORE any
//! lookup of the resource — and a value whose resource NAME is not one a resource of the kind
//! the ARN addresses could carry is such an ARN, however long the ARN itself is.** An ARN
//! names no resource of that kind rather than naming one that happens to be absent, so the
//! answer is the bad value (400) and never the not-found (404) a well-formed ARN earns.
//!
//! WHICH SENTENCE it carries follows from WHICH of the two questions asked of the value it
//! failed. A value that is not this service's ARN at all — no ARN, or an ARN of another
//! service — belongs to no CloudWatch resource whatever its resource part says, and every one
//! of the three operations states the requirement the member carries and quotes the value
//! ([`requirement`]). A value that IS a CloudWatch ARN whose resource part addresses no
//! taggable resource is answered by each WRITE in fixed text of its own ([`ARN_IS_INVALID`],
//! [`RESOURCE_ARN_IS_INVALID`] — they are not the same sentence), where the READ, whose
//! refusal is recorded nowhere, states the requirement for that too.
//!
//! The rows differ along what the rule generalises over: HOW the value misses being such an ARN
//! (text that is no ARN at all, an ARN of another vendor's service, an ARN of this service
//! naming a resource kind it does not tag, one whose resource part is empty, one truncated
//! before the resource part, and one whose resource name is longer than that kind's names may
//! be or holds a character they may not), WHICH kind the ARN addresses, and which operation
//! carried it. A second test takes every kind's published name bound: a name AT the bound makes
//! a well-formed ARN (so the refusal is the not-found), and one character past it does not.

use serde_json::{json, Value};

use crate::harness::{build_router, call, error_code, error_message};

/// The error SHAPE each of the three operations declares for a value it cannot use.
const PARAMETER_VALUE_SHAPE: &str = "InvalidParameterValueException";

/// The error SHAPE each declares for a well-formed ARN this store holds no resource for.
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The three operations that take a `ResourceARN`, with the rest of the request each needs.
const RESOURCE_ARN_OPERATIONS: [&str; 3] = ["TagResource", "UntagResource", "ListTagsForResource"];

/// How `TagResource` states a CloudWatch ARN that addresses no resource it tags: fixed text,
/// naming neither the member nor the value.
const ARN_IS_INVALID: &str = "ARN is invalid.";

/// How `UntagResource` states the same condition — its own fixed text, naming the member in
/// lower camel case, which is NOT the sentence `TagResource` states.
const RESOURCE_ARN_IS_INVALID: &str = "resourceARN is invalid.";

/// The sentence stating the requirement the member carries, with the value the request
/// supplied as its only variable part: what every one of the three operations answers a value
/// that is not this service's ARN at all with, and what the READ answers both faults with.
fn requirement(arn: &str) -> String {
    format!("ResourceARN must be valid and belong to a CloudWatch resource: {arn}")
}

/// The sentence `operation` refuses `arn` with, where `this_services_arn` says whether the
/// value is a well-formed ARN of CloudWatch (so the resource part is what is wrong with it).
fn sentence(operation: &str, arn: &str, this_services_arn: bool) -> String {
    match (operation, this_services_arn) {
        (_, false) => requirement(arn),
        ("TagResource", true) => ARN_IS_INVALID.to_string(),
        ("UntagResource", true) => RESOURCE_ARN_IS_INVALID.to_string(),
        _ => requirement(arn),
    }
}

/// The request `operation` carries `arn` in.
fn request_for(operation: &str, arn: &str) -> Value {
    match operation {
        "TagResource" => json!({"ResourceARN": arn, "Tags": [{"Key": "Env", "Value": "prod"}]}),
        "UntagResource" => json!({"ResourceARN": arn, "TagKeys": ["Env"]}),
        _ => json!({"ResourceARN": arn}),
    }
}

/// The account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The maximum length of the member itself: `AmazonResourceName @length 1..1024`
/// (`smithy_query(query="shape",shape="AmazonResourceName")`). A value longer than this is
/// refused by the boundary validator, so every row below stays at or inside it.
const RESOURCE_ARN_MAX: usize = 1024;

/// One taggable kind: how its ARN addresses a resource, and how long its names may be.
struct Kind {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// Everything of the ARN before the resource's name.
    prefix: String,
    /// The longest name a resource of this kind can carry.
    max_name: usize,
}

/// The four kinds this service tags, with the resource-part form of each
/// (`TagResourceInput$ResourceARN`) and the bound its names are published with.
fn kinds() -> Vec<Kind> {
    vec![
        // `AlarmName @length 1..255` (`smithy_query(query="shape",shape="AlarmName")`).
        Kind {
            case: "an alarm",
            prefix: format!("arn:aws:cloudwatch:us-east-1:{ACCOUNT}:alarm:"),
            max_name: 255,
        },
        // "The maximum length is 255, and valid characters are A-Z, a-z, 0-9, \"-\", and \"_\"."
        // (`smithy_query(query="doc",shape="PutDashboardInput",member="DashboardName")`), and a
        // dashboard's ARN carries no Region.
        Kind {
            case: "a dashboard",
            prefix: format!("arn:aws:cloudwatch::{ACCOUNT}:dashboard/"),
            max_name: 255,
        },
        // `MetricStreamName @length 1..255`
        // (`smithy_query(query="shape",shape="MetricStreamName")`).
        Kind {
            case: "a metric stream",
            prefix: format!("arn:aws:cloudwatch:us-east-1:{ACCOUNT}:metric-stream/"),
            max_name: 255,
        },
        // `InsightRuleName @length 1..128`
        // (`smithy_query(query="shape",shape="InsightRuleName")`).
        Kind {
            case: "a Contributor Insights rule",
            prefix: format!("arn:aws:cloudwatch:us-east-1:{ACCOUNT}:insight-rule/"),
            max_name: 128,
        },
    ]
}

#[tokio::test]
async fn an_arn_naming_no_cloudwatch_resource_is_refused_as_a_bad_value() {
    // (case, the value the request carries, whether the value is a well-formed CloudWatch
    // ARN). The last rows are the recorded class: a value INSIDE the member's own 1..1024
    // whose resource name is not a name of its kind.
    let long_dashboard = {
        let prefix = format!("arn:aws:cloudwatch::{ACCOUNT}:dashboard/");
        let name = "d".repeat(RESOURCE_ARN_MAX - prefix.chars().count());
        format!("{prefix}{name}")
    };
    let rows: Vec<(&str, String, bool)> = vec![
        ("text that is no ARN at all", "not-an-arn".to_string(), false),
        (
            "an ARN of another vendor's service",
            "arn:aws:logs:us-east-1:000000000000:log-group:/app".to_string(),
            false,
        ),
        (
            "an ARN of this service naming a kind it does not tag",
            "arn:aws:cloudwatch:us-east-1:000000000000:anomaly-detector/one".to_string(),
            true,
        ),
        (
            "an ARN of this service whose resource part is empty",
            "arn:aws:cloudwatch:us-east-1:000000000000:alarm:".to_string(),
            true,
        ),
        (
            "an ARN truncated before the resource part",
            "arn:aws:cloudwatch:us-east-1:000000000000".to_string(),
            false,
        ),
        (
            "an ARN of another partition's other service",
            "arn:aws-cn:sns:cn-north-1:000000000000:topic".to_string(),
            false,
        ),
        (
            "a dashboard name padded to the member's own maximum",
            long_dashboard,
            true,
        ),
        (
            "a dashboard name holding a character no dashboard name admits",
            format!("arn:aws:cloudwatch::{ACCOUNT}:dashboard/sales dash"),
            true,
        ),
        (
            "a metric-stream name holding a character no stream name admits",
            format!("arn:aws:cloudwatch:us-east-1:{ACCOUNT}:metric-stream/exports/live"),
            true,
        ),
        (
            "a Contributor Insights rule name of a single character",
            format!("arn:aws:cloudwatch:us-east-1:{ACCOUNT}:insight-rule/r"),
            true,
        ),
    ];

    let router = build_router();
    for (case, arn, this_services_arn) in rows {
        assert!(
            arn.chars().count() <= RESOURCE_ARN_MAX,
            "case {case:?}: the row must stay inside the member's own maximum, got {} characters",
            arn.chars().count()
        );
        for operation in RESOURCE_ARN_OPERATIONS {
            let (status, body) = call(&router, operation, &request_for(operation, &arn)).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, PARAMETER_VALUE_SHAPE),
                "case {case:?} ({operation}): expected HTTP 400 {PARAMETER_VALUE_SHAPE}, got \
                 {status} with {body}"
            );
            let expected = sentence(operation, &arn, this_services_arn);
            let stated = error_message(&body);
            assert_eq!(
                stated, expected,
                "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_at_its_kinds_bound_makes_a_well_formed_arn_and_one_past_it_does_not() {
    let router = build_router();
    for Kind {
        case,
        prefix,
        max_name,
    } in kinds()
    {
        // At the bound the ARN is well formed, so the only thing wrong with it is that this
        // store holds no such resource: the not-found, not the bad value.
        let at_the_bound = format!("{prefix}{}", "n".repeat(max_name));
        for operation in RESOURCE_ARN_OPERATIONS {
            let (status, body) =
                call(&router, operation, &request_for(operation, &at_the_bound)).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (404, NOT_FOUND_SHAPE),
                "case {case:?} at {max_name} characters ({operation}): expected HTTP 404 \
                 {NOT_FOUND_SHAPE}, got {status} with {body}"
            );
        }

        // One character past it, no resource of this kind could carry the name, so the ARN
        // addresses nothing and the request is refused as the bad value it is.
        let past_the_bound = format!("{prefix}{}", "n".repeat(max_name + 1));
        assert!(
            past_the_bound.chars().count() <= RESOURCE_ARN_MAX,
            "case {case:?}: the row must stay inside the member's own maximum, got {} characters",
            past_the_bound.chars().count()
        );
        for operation in RESOURCE_ARN_OPERATIONS {
            let (status, body) =
                call(&router, operation, &request_for(operation, &past_the_bound)).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, PARAMETER_VALUE_SHAPE),
                "case {case:?} at {} characters ({operation}): expected HTTP 400 \
                 {PARAMETER_VALUE_SHAPE}, got {status} with {body}",
                max_name + 1
            );
            let expected = sentence(operation, &past_the_bound, true);
            let stated = error_message(&body);
            assert_eq!(
                stated, expected,
                "case {case:?} past its bound ({operation}): expected {expected:?}, got \
                 {stated:?}"
            );
        }
    }
}
