// SPDX-License-Identifier: CC0-1.0

//! The read-only values an `AWS::CloudWatch::MetricStream` publishes to `Fn::GetAtt`, against
//! what Amazon CloudWatch itself reports for the same stream.
//!
//! RULE under test: **an attribute a resource type publishes that the OWNING service decides is
//! reported as that service reports it** — the type's "Return values" are `Arn`, `CreationDate`,
//! `LastUpdateDate` and `State`, and `GetMetricStream` is what answers all four for the stream a
//! stack created ("Returns information about the metric stream that you specify"), so a stack
//! output taking one of them carries the value that read answers with and the two agree. A
//! stream `PutMetricStream` created is in the `running` state ("When you use PutMetricStream to
//! create a new metric stream, the stream is created in the running state. If you use it to
//! update an existing stream, the state of the stream is not changed"), and an in-place update
//! leaves the instant the stream was CREATED at exactly where it was.
//!
//! The reported case deployed one such stream with an output over `Fn::GetAtt <id>.State`:
//! `GetMetricStream` answered `running` while the output carried no value at all, so a template
//! wiring a stream's state into an output, a condition or another resource's property deployed
//! an empty value.
//!
//! The rows differ along what the rule generalises over rather than restating that one
//! template: the `OutputFormat` the declaration states, over every value
//! `MetricStreamOutputFormat` takes
//! (`smithy_query(query="shape",shape="MetricStreamOutputFormat")`), which namespace filter it
//! carries (an include list, an exclude list, neither), whether it asks for linked-account
//! metrics, and what the in-place update changes.
//!
//! Nothing is waited out: the stack is polled to the status it settles on, and every read of the
//! stream goes over CloudWatch's own `awsJson1_0` wire through the one router `harness.rs`
//! builds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::cloudwatch_alarm_and_ecs_service_resources::cloudwatch;
use crate::declared_cloudwatch_tags_are_reconciled_by_an_update::{firehose_arn, role_arn};
use crate::dynamodb_table_resources::failure_reasons;
use crate::harness::{call, create_stack, member, router, settled_stack, xml_text, REGION};
use crate::stack_lifecycle::output_value;

/// The logical id every template here declares the stream under.
const STREAM_ID: &str = "Stream";

/// The output keys the template publishes the stream's identity and its four return values
/// under: `Ref` of the resource ("Ref returns the name of the metric stream") and one
/// `Fn::GetAtt` per published attribute.
const NAME_OUTPUT: &str = "StreamName";
const ARN_OUTPUT: &str = "StreamArn";
const STATE_OUTPUT: &str = "StreamState";
const CREATION_OUTPUT: &str = "StreamCreationDate";
const LAST_UPDATE_OUTPUT: &str = "StreamLastUpdateDate";

/// The state a stream `PutMetricStream` created is in — one of `MetricStreamState`'s two values
/// ("The possible values are running and stopped", `GetMetricStreamOutput$State`).
const RUNNING: &str = "running";

/// Which namespace filter a row's declaration carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    None,
    Include(&'static str),
    Exclude(&'static str),
}

/// One row: the configuration the create declares and the one the in-place update declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// One of `MetricStreamOutputFormat`'s values, before and after the update.
    format_before: &'static str,
    format_after: &'static str,
    filter: Filter,
    linked_accounts: Option<bool>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a json stream with no namespace filter, re-formatted in place",
        stack: "cw-stream-attrs-json",
        format_before: "json",
        format_after: "opentelemetry1.0",
        filter: Filter::None,
        linked_accounts: None,
    },
    Row {
        case: "an opentelemetry0.7 stream filtered to one namespace",
        stack: "cw-stream-attrs-otel07",
        format_before: "opentelemetry0.7",
        format_after: "opentelemetry1.0",
        filter: Filter::Include("AWS/Lambda"),
        linked_accounts: Some(true),
    },
    Row {
        case: "an opentelemetry1.0 stream excluding one namespace, re-formatted in place",
        stack: "cw-stream-attrs-otel10",
        format_before: "opentelemetry1.0",
        format_after: "json",
        filter: Filter::Exclude("AWS/SQS"),
        linked_accounts: Some(false),
    },
];

/// One row's template at the stated output format: the stream, publishing its name and every
/// value the type's "Return values" names.
fn template(row: &Row, format: &str) -> String {
    let mut properties = json!({
        "FirehoseArn": firehose_arn(row.stack),
        "RoleArn": role_arn(row.stack),
        "OutputFormat": format,
    });
    match row.filter {
        Filter::None => {}
        Filter::Include(namespace) => {
            properties["IncludeFilters"] = json!([{ "Namespace": namespace }]);
        }
        Filter::Exclude(namespace) => {
            properties["ExcludeFilters"] = json!([{ "Namespace": namespace }]);
        }
    }
    if let Some(linked) = row.linked_accounts {
        properties["IncludeLinkedAccountsMetrics"] = json!(linked);
    }
    json!({
        "Resources": {
            STREAM_ID: {
                "Type": "AWS::CloudWatch::MetricStream",
                "Properties": properties,
            },
        },
        "Outputs": {
            NAME_OUTPUT: { "Value": { "Ref": STREAM_ID } },
            ARN_OUTPUT: { "Value": { "Fn::GetAtt": [STREAM_ID, "Arn"] } },
            STATE_OUTPUT: { "Value": { "Fn::GetAtt": [STREAM_ID, "State"] } },
            CREATION_OUTPUT: { "Value": { "Fn::GetAtt": [STREAM_ID, "CreationDate"] } },
            LAST_UPDATE_OUTPUT: { "Value": { "Fn::GetAtt": [STREAM_ID, "LastUpdateDate"] } },
        },
    })
    .to_string()
}

/// What `GetMetricStream` reports for the stream `name` — the read a client makes.
async fn reported_stream(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (code, read) = cloudwatch(router, "GetMetricStream", &json!({ "Name": name })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetMetricStream({name:?}) must answer 200, got {code} {read}"
    );
    read
}

/// One instant in epoch MICROSECONDS, which is the precision a reader of a timestamp carried as
/// a number keeps: two sides of a comparison are the same instant when they agree there, up to
/// the one microsecond two decompositions of an `f64` second can disagree by.
fn microseconds_of(seconds: f64) -> i64 {
    (seconds * 1_000_000.0).round() as i64
}

/// One timestamp an awsJson answer carries, in epoch seconds, however that wire wrote it: a JSON
/// protocol carries a timestamp as epoch seconds unless the member's own format makes it a
/// date-time string, and either form denotes the same instant.
fn reported_instant(stream: &Value, member: &str) -> f64 {
    let reported = stream
        .get(member)
        .unwrap_or_else(|| panic!("no {member} in the reported stream {stream}"));
    if let Some(seconds) = reported.as_f64() {
        return seconds;
    }
    let text = reported.as_str().unwrap_or_default();
    aws_smithy_types::DateTime::from_str(text, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("the reported {member} {text:?} is no instant: {error}"))
        .as_secs_f64()
}

/// Assert the published attribute `key` is the ISO-8601 spelling of the instant the reported
/// stream carries in `member`, and answer the instant it denotes.
fn assert_published_instant(
    case: &str,
    phase: &str,
    described: &str,
    key: &str,
    stream: &Value,
    member: &str,
) -> f64 {
    let published = output_value(described, key).unwrap_or_else(|| {
        panic!("case {case:?} ({phase}): expected the stack to publish {key}, got {described}")
    });
    let parsed = aws_smithy_types::DateTime::from_str(
        &published,
        aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| {
        panic!(
            "case {case:?} ({phase}): expected the published {key} {published:?} to parse as an \
             ISO-8601 instant, got {error}"
        )
    });
    let reported = reported_instant(stream, member);
    let drift = microseconds_of(parsed.as_secs_f64()) - microseconds_of(reported);
    assert!(
        drift.abs() <= 1,
        "case {case:?} ({phase}): expected the published {key} to be the instant CloudWatch \
         reports as {member} ({reported}) to the microsecond, got {published:?} ({drift} \
         microseconds apart) against {stream}"
    );
    parsed.as_secs_f64()
}

/// Assert the four values the type publishes agree with the stream CloudWatch reports, and
/// answer the instant the published `CreationDate` denotes.
async fn assert_published_attributes(
    router: &MultiServiceRouter,
    case: &str,
    phase: &str,
    described: &str,
    name: &str,
) -> f64 {
    let stream = reported_stream(router, case, name).await;
    for (key, member) in [(ARN_OUTPUT, "Arn"), (STATE_OUTPUT, "State")] {
        let published = output_value(described, key).unwrap_or_else(|| {
            panic!("case {case:?} ({phase}): expected the stack to publish {key}, got {described}")
        });
        let reported = stream.get(member).and_then(Value::as_str).unwrap_or_default();
        assert_eq!(
            published, reported,
            "case {case:?} ({phase}): expected the published {key} to be the {member} CloudWatch \
             reports ({reported:?}), got {published:?} against {stream}"
        );
    }
    // ...and that state is the one a stream a put created is in, which is also the value the
    // reported case found the output empty for.
    assert_eq!(
        stream.get("State").and_then(Value::as_str),
        Some(RUNNING),
        "case {case:?} ({phase}): expected CloudWatch to report the stream {RUNNING}, got {stream}"
    );
    assert_published_instant(
        case,
        phase,
        described,
        LAST_UPDATE_OUTPUT,
        &stream,
        "LastUpdateDate",
    );
    assert_published_instant(
        case,
        phase,
        described,
        CREATION_OUTPUT,
        &stream,
        "CreationDate",
    )
}

#[tokio::test]
async fn a_deployed_metric_stream_publishes_what_cloudwatch_reports_for_it() {
    for row in ROWS {
        let case = row.case;
        let router = router();

        let (code, body) =
            create_stack(&router, row.stack, &template(row, row.format_before), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {described} because {:?}",
            failure_reasons(&router, row.stack).await
        );
        let name = output_value(&described, NAME_OUTPUT).unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish {NAME_OUTPUT}, got {described}")
        });

        let created_at =
            assert_published_attributes(&router, case, "after the create", &described, &name).await;

        // A deployment that changes the configuration re-puts THAT stream, so the values it
        // publishes are the ones CloudWatch reports for it afterwards — and the instant the
        // stream was created at is not one of them to move.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &template(row, row.format_after)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must be accepted, got {code} {body}"
        );
        let redescribed = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&redescribed, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the update to complete, got {redescribed} because {:?}",
            failure_reasons(&router, row.stack).await
        );
        let republished = output_value(&redescribed, NAME_OUTPUT).unwrap_or_default();
        assert_eq!(
            republished, name,
            "case {case:?}: an in-place update keeps the name the stack published ({name:?}), got \
             {republished:?}"
        );
        let updated_creation = assert_published_attributes(
            &router,
            case,
            "after the in-place update",
            &redescribed,
            &name,
        )
        .await;
        assert!(
            microseconds_of(updated_creation - created_at).abs() <= 1,
            "case {case:?}: expected the published CreationDate to stay the instant the stream \
             was created at ({created_at}), got {updated_creation}"
        );
        // The configuration the update declared is the one CloudWatch holds, which is what says
        // the values above were read off the stream this deployment really put.
        let stream = reported_stream(&router, case, &name).await;
        assert_eq!(
            stream.get("OutputFormat").and_then(Value::as_str),
            Some(row.format_after),
            "case {case:?}: expected the declared OutputFormat {:?}, got {stream}",
            row.format_after
        );
    }
}
