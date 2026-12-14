// SPDX-License-Identifier: CC0-1.0

//! A probe of ONE interaction: the stop a client sends with the member a stop does not take.
//!
//! The rule `crate::kinesis_destination_refusal_precedence` owns — a
//! `DisableKinesisStreamingDestination` carrying `EnableKinesisStreamingConfiguration` is
//! refused on that member — is driven there over the configurations the member can carry and
//! the statuses the destination can be in. What this probe adds is the ONE sequence a client
//! runs into it with: a destination replicating, the stop that carries the member, the read
//! that must still report the destination REPLICATING, and the stop without the member that
//! must then be served. A refusal that quietly performed the stop would pass the suite's
//! message assertions and fail here, on the read between the two calls.

use serde_json::json;

use crate::contributor_insights::create_table;
use crate::emulator::{call, emulator, ensure_kinesis_stream, error_code, message, ok};

#[tokio::test]
async fn a_refused_stop_leaves_the_destination_replicating() {
    let router = emulator();
    create_table(&router, "Probed", &[]).await;
    let arn = ensure_kinesis_stream(&router, "cdc").await;
    ok(
        &router,
        "EnableKinesisStreamingDestination",
        json!({"TableName": "Probed", "StreamArn": arn.clone()}),
    )
    .await;
    let described = crate::kinesis_destination_refusal_precedence::destination_when(
        &router, "the probe", "Probed", &arn, "ACTIVE",
    )
    .await;
    assert_eq!(
        described["DestinationStatus"],
        json!("ACTIVE"),
        "the probe replicates before the refused stop, got {described}"
    );

    let (status, body) = call(
        &router,
        "DisableKinesisStreamingDestination",
        json!({
            "TableName": "Probed",
            "StreamArn": arn.clone(),
            "EnableKinesisStreamingConfiguration": {
                "ApproximateCreationDateTimePrecision": "MILLISECOND"
            },
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "the stop that carries the member is refused, got {status} with {body}"
    );
    assert_eq!(
        message(&body),
        "Stream cannot be disabled using EnableKinesisStreamingConfiguration parameters",
        "the refusal states the member's own sentence, got {}",
        message(&body)
    );

    // The refused call performed nothing, so the destination is still replicating — and the
    // same stop WITHOUT the member is served from there.
    let after = ok(
        &router,
        "DescribeKinesisStreamingDestination",
        json!({"TableName": "Probed"}),
    )
    .await;
    assert_eq!(
        after["KinesisDataStreamDestinations"][0]["DestinationStatus"],
        json!("ACTIVE"),
        "a refused stop changes no status, got {after}"
    );
    let answered = ok(
        &router,
        "DisableKinesisStreamingDestination",
        json!({"TableName": "Probed", "StreamArn": arn.clone()}),
    )
    .await;
    assert_eq!(
        (
            answered["TableName"].clone(),
            answered["StreamArn"].clone(),
            answered["DestinationStatus"].clone(),
        ),
        (json!("Probed"), json!(arn), json!("DISABLING")),
        "the stop the client meant is served, got {answered}"
    );
}
