// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DESTINATION a stage's access logs are configured for, over the
//! two kinds of destination the member publishes.
//!
//! The rule under test, one level above the recorded case:
//!
//! > `accessLogSettings.destinationArn` is "the Amazon Resource Name (ARN) of the CloudWatch
//! > Logs log group or Kinesis Data Firehose delivery stream to receive access logs. If you
//! > specify a Kinesis Data Firehose delivery stream, the stream name must begin with
//! > `amazon-apigateway-`" (`AccessLogSettings$destinationArn`). So a destination naming a
//! > delivery stream whose own name is outside that prefix is refused
//! > `BadRequestException` (HTTP 400) with the sentence stating that rule and the rejected
//! > ARN's own resource, and the patch leaves the stage exactly as it was — with no
//! > `accessLogSettings` at all where it carried none — while a stream inside the prefix,
//! > and a log group whatever its name, is accepted and reads back through `GetStage`.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees.
//! Each row drives its OWN stage, so what a refused row leaves behind is the stage's state
//! before that row rather than whatever a previous row configured.
//!
//! The rows differ along what the rule generalises over: the KIND of destination (a log
//! group, a delivery stream), WHERE the published prefix stands in the stream's name (at its
//! start, as the whole name, in the middle, differing in case, absent), and the partition and
//! Region the ARN addresses the destination in. Whether the destination EXISTS is not under
//! test here and no row turns on it: no Firehose is mounted in this suite, and the rule is
//! about the name the request carried.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{assert_failure, create_api, Answer, Gateway};
use crate::stage_lifecycle::{create_deployment, get_stage};

/// The format every row configures beside its destination: the one variable
/// `AccessLogSettings$format` requires a format to name.
const FORMAT: &str = "$context.requestId $context.status";

/// The prefix the name of a delivery stream a stage's access logs are delivered to has to
/// begin with, stated here independently of the service's own constant so the assertions
/// below hold the implementation to the published text rather than to itself.
const STREAM_PREFIX: &str = "amazon-apigateway-";

/// One row: the destination it configures and whether the configuration is accepted.
struct Row {
    case: &'static str,
    /// The stage the row drives, created fresh so what a refusal leaves is this row's own.
    stage: &'static str,
    destination: &'static str,
    accepted: bool,
}

/// `UpdateStage` for `stage_name` of `api`, configuring `destination` as the access-log
/// destination and [`FORMAT`] as the format — the pair a client wires access logging with.
async fn configure(gateway: &Gateway, api: &str, stage_name: &str, destination: &str) -> Answer {
    gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{stage_name}"),
            Some(json!({ "patchOperations": [
                { "op": "replace", "path": "/accessLogSettings/destinationArn", "value": destination },
                { "op": "replace", "path": "/accessLogSettings/format", "value": FORMAT },
            ]})),
        )
        .await
}

/// The sentence API Gateway refuses a delivery stream outside the prefix with: fixed text
/// stating the rule, then the rejected ARN's own resource between single quotes.
fn outside_the_prefix(destination: &str) -> String {
    let resource = destination
        .splitn(6, ':')
        .nth(5)
        .expect("an ARN carries a resource field");
    format!(
        "Kinesis Firehose delivery stream name must begin with the characters \
         '{STREAM_PREFIX}': '{resource}'"
    )
}

#[tokio::test]
async fn a_delivery_stream_destination_is_accepted_only_inside_the_published_prefix() {
    let gateway = Gateway::new();
    let (api, _root) = create_api(&gateway, "access-log-stream-prefix").await;
    let deployment = create_deployment(
        &gateway,
        &api,
        "access log destination prefix",
        json!({}),
    )
    .await;

    let rows: &[Row] = &[
        Row {
            case: "a log group, the other kind of destination",
            stage: "group",
            destination: "arn:aws:logs:us-east-1:000000000000:log-group:api-access",
            accepted: true,
        },
        Row {
            case: "a log group whose own name is outside the stream prefix",
            stage: "groupname",
            destination: "arn:aws:logs:us-east-1:000000000000:log-group:orders",
            accepted: true,
        },
        Row {
            case: "a delivery stream inside the prefix",
            stage: "prefixed",
            destination:
                "arn:aws:firehose:us-east-1:000000000000:deliverystream/amazon-apigateway-access",
            accepted: true,
        },
        Row {
            case: "a delivery stream named exactly the prefix",
            stage: "bareprefix",
            destination:
                "arn:aws:firehose:us-east-1:000000000000:deliverystream/amazon-apigateway-",
            accepted: true,
        },
        Row {
            case: "a delivery stream of another Region inside the prefix",
            stage: "otherregion",
            destination:
                "arn:aws:firehose:eu-west-1:000000000000:deliverystream/amazon-apigateway-eu",
            accepted: true,
        },
        Row {
            case: "a delivery stream outside the prefix",
            stage: "bare",
            destination: "arn:aws:firehose:us-east-1:000000000000:deliverystream/orders",
            accepted: false,
        },
        Row {
            case: "a delivery stream carrying the prefix in the middle of its name",
            stage: "middle",
            destination:
                "arn:aws:firehose:us-east-1:000000000000:deliverystream/logs-amazon-apigateway-1",
            accepted: false,
        },
        Row {
            case: "a delivery stream whose name differs from the prefix in case",
            stage: "miscased",
            destination:
                "arn:aws:firehose:us-west-2:000000000000:deliverystream/AMAZON-APIGATEWAY-logs",
            accepted: false,
        },
        Row {
            case: "a delivery stream of another partition outside the prefix",
            stage: "partition",
            destination:
                "arn:aws-us-gov:firehose:us-gov-west-1:000000000000:deliverystream/orders",
            accepted: false,
        },
        Row {
            case: "a delivery stream named by no name at all",
            stage: "unnamed",
            destination: "arn:aws:firehose:us-east-1:000000000000:deliverystream/",
            accepted: false,
        },
    ];

    for row in rows {
        let Row {
            case,
            stage,
            destination,
            accepted,
        } = row;
        let created = gateway
            .call(
                "POST",
                &format!("/restapis/{api}/stages"),
                Some(json!({ "stageName": stage, "deploymentId": deployment })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "setup {case:?}: expected 201 from CreateStage, got {} with {:?}",
            created.status, created.body
        );

        let answer = configure(&gateway, &api, stage, destination).await;
        let read = get_stage(&gateway, &api, stage).await;
        if *accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200 from UpdateStage for {destination:?}, got {} \
                 with {:?}",
                answer.status, answer.body
            );
            let expected = json!({ "destinationArn": destination, "format": FORMAT });
            assert_eq!(
                answer.body["accessLogSettings"], expected,
                "case {case:?}: expected UpdateStage to report {expected}, got {:?}",
                answer.body["accessLogSettings"]
            );
            assert_eq!(
                read.body["accessLogSettings"], expected,
                "case {case:?}: expected GetStage to read back {expected}, got {:?}",
                read.body["accessLogSettings"]
            );
        } else {
            assert_failure(&answer, 400, "BadRequestException", case);
            let expected = outside_the_prefix(destination);
            assert_eq!(
                answer.body["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.body["message"]
            );
            assert_eq!(
                read.body["accessLogSettings"],
                Value::Null,
                "case {case:?}: a refused destination leaves the stage with no access log \
                 settings, got {:?}",
                read.body["accessLogSettings"]
            );
        }
    }
}
