// SPDX-License-Identifier: CC0-1.0

//! The bucket a delivery channel names has to EXIST, and a put that is refused leaves the
//! channel the account already holds exactly as it was.
//!
//! The rule pinned here: **`PutDeliveryChannel` judges every precondition of the channel
//! before it writes anything, so a refused put persists nothing: a channel naming an Amazon
//! S3 bucket S3 answers it does not hold is refused HTTP 400 `NoSuchBucketException` ("The
//! specified Amazon S3 bucket does not exist"), and `DescribeDeliveryChannels` still reports
//! the channel that was there — its bucket, its key prefix and its snapshot delivery
//! frequency — rather than the one the refused call carried.**
//!
//! Config and Amazon S3 are mounted on ONE engine (the harness
//! `config_recorded_resource_compliance` builds), because whether a bucket exists is Amazon
//! S3's own answer, read over the emulator's in-process callback: the rows create the bucket
//! they deliver into through S3's own `CreateBucket`.
//!
//! The rows differ along what the rule generalises over: what the stored channel carries (a
//! key prefix or none, each published snapshot delivery frequency), and what the refused put
//! names (a bucket nothing created, one that was created and then removed, and a bucket name
//! differing from the stored one only in case).

use serde_json::{json, Value};

use crate::config_recorded_resource_compliance::{Emulator, ACCOUNT_ID};

/// The bucket every stored channel below delivers into.
const STORED_BUCKET: &str = "channel-delivery-bucket";

/// The name every channel below is put under, so a second put UPDATES the one channel this
/// account and Region can hold rather than asking for a second one.
const CHANNEL_NAME: &str = "the-channel";

/// Put the customer managed configuration recorder a delivery channel is delivered for.
async fn with_recorder(emulator: &Emulator) {
    emulator
        .config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": "the-recorder",
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                }
            }),
        )
        .await;
}

/// The channel request naming `bucket`, with `prefix` and `frequency` when the row carries
/// them.
fn channel(bucket: &str, prefix: Option<&str>, frequency: Option<&str>) -> Value {
    let mut channel = json!({ "name": CHANNEL_NAME, "s3BucketName": bucket });
    if let Some(prefix) = prefix {
        channel["s3KeyPrefix"] = json!(prefix);
    }
    if let Some(frequency) = frequency {
        channel["configSnapshotDeliveryProperties"] = json!({ "deliveryFrequency": frequency });
    }
    json!({ "DeliveryChannel": channel })
}

/// Every delivery channel this account holds.
async fn held(emulator: &Emulator) -> Vec<Value> {
    let body = emulator
        .config("DescribeDeliveryChannels", &json!({}))
        .await;
    body["DeliveryChannels"]
        .as_array()
        .unwrap_or_else(|| panic!("expected DeliveryChannels, got {body}"))
        .clone()
}

#[tokio::test]
async fn a_refused_put_leaves_the_stored_channel_intact() {
    // Rows differ along what the stored channel carries and what the refused put names.
    // The frequencies are `MaximumExecutionFrequency` values (`smithy_query(query="shape",
    // shape="MaximumExecutionFrequency")`: One_Hour, Three_Hours, Six_Hours, Twelve_Hours,
    // TwentyFour_Hours).
    /// One row: the channel the account holds, and the put that is refused over it.
    struct Row {
        /// What the row is called in every assertion of it.
        case: &'static str,
        /// The key prefix the stored channel delivers under, if any.
        prefix: Option<&'static str>,
        /// The snapshot delivery frequency the stored channel configures, if any.
        frequency: Option<&'static str>,
        /// The bucket the refused put names.
        absent: &'static str,
        /// Whether that bucket is created and then removed before the put, rather than
        /// never created at all.
        create_then_remove: bool,
    }

    let rows = [
        Row {
            case: "a prefixed channel at the daily frequency, put over a bucket nothing created",
            prefix: Some("snapshots"),
            frequency: Some("TwentyFour_Hours"),
            absent: "channel-absent-bucket",
            create_then_remove: false,
        },
        Row {
            case: "a channel with no prefix, put over a bucket nothing created",
            prefix: None,
            frequency: Some("Six_Hours"),
            absent: "channel-absent-bucket",
            create_then_remove: false,
        },
        Row {
            case: "a channel with no frequency, put over a bucket nothing created",
            prefix: Some("audit/2026"),
            frequency: None,
            absent: "channel-absent-bucket",
            create_then_remove: false,
        },
        Row {
            case: "a channel put over a bucket that was created and then removed",
            prefix: Some("snapshots"),
            frequency: Some("One_Hour"),
            absent: "channel-removed-bucket",
            create_then_remove: true,
        },
        Row {
            case: "a channel put over the stored bucket's name in capitals",
            prefix: Some("snapshots"),
            frequency: Some("Twelve_Hours"),
            absent: "CHANNEL-DELIVERY-BUCKET",
            create_then_remove: false,
        },
    ];

    for row in rows {
        let Row {
            case,
            prefix,
            frequency,
            absent,
            create_then_remove,
        } = row;
        let emulator = Emulator::new();
        with_recorder(&emulator).await;
        emulator.create_delivery_bucket(STORED_BUCKET).await;

        // The channel the account holds, read back through the operation that reports it.
        emulator
            .config(
                "PutDeliveryChannel",
                &channel(STORED_BUCKET, prefix, frequency),
            )
            .await;
        let stored = held(&emulator).await;
        assert_eq!(
            stored.len(),
            1,
            "case {case:?}: the channel that was put is held, got {stored:?}"
        );
        let before = stored[0].clone();

        if create_then_remove {
            emulator.create_delivery_bucket(absent).await;
            emulator.delete_bucket(absent).await;
        }

        // The put naming a bucket S3 does not hold is refused, and the refusal names that
        // bucket.
        let (status, body) = emulator
            .call(
                "config",
                "StarlingDoveService",
                "1.1",
                "PutDeliveryChannel",
                &channel(absent, None, None),
            )
            .await;
        let code = body["__type"]
            .as_str()
            .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
            .unwrap_or("<no __type>");
        let expected = format!("No such s3 bucket with name '{absent}'.");
        assert_eq!(
            (status, code, body["message"].as_str()),
            (400, "NoSuchBucketException", Some(expected.as_str())),
            "case {case:?}: expected HTTP 400 NoSuchBucketException and {expected:?}, got \
             {status} with {body}"
        );

        // The read path serves the channel that was there, every member of it unchanged.
        let after = held(&emulator).await;
        assert_eq!(
            after,
            vec![before.clone()],
            "case {case:?}: a refused put leaves the stored channel exactly as it was, \
             expected {before:?}, got {after:?}"
        );
        assert_eq!(
            after[0]["s3BucketName"],
            json!(STORED_BUCKET),
            "case {case:?}: the held channel still names the stored bucket, got {:?}",
            after[0]
        );
        assert_eq!(
            after[0]["s3KeyPrefix"].as_str(),
            prefix,
            "case {case:?}: the held channel still carries its key prefix, got {:?}",
            after[0]
        );
        assert_eq!(
            after[0]["configSnapshotDeliveryProperties"]["deliveryFrequency"].as_str(),
            frequency,
            "case {case:?}: the held channel still carries its delivery frequency, got {:?}",
            after[0]
        );
    }
}

#[tokio::test]
async fn a_channel_naming_a_bucket_s3_holds_is_taken_and_read_back() {
    // Rows differ along the bucket the channel delivers into, so acceptance is not read off
    // one name: two buckets this account creates, each with the policy a delivery needs.
    for bucket in ["channel-first-bucket", "channel-second-bucket"] {
        let emulator = Emulator::new();
        with_recorder(&emulator).await;
        emulator.create_delivery_bucket(bucket).await;

        emulator
            .config(
                "PutDeliveryChannel",
                &channel(bucket, Some("snapshots"), Some("TwentyFour_Hours")),
            )
            .await;
        let held = held(&emulator).await;
        assert_eq!(
            held.len(),
            1,
            "case {bucket:?}: the channel is held, got {held:?}"
        );
        assert_eq!(
            (
                held[0]["s3BucketName"].as_str(),
                held[0]["s3KeyPrefix"].as_str(),
                held[0]["configSnapshotDeliveryProperties"]["deliveryFrequency"].as_str(),
            ),
            (Some(bucket), Some("snapshots"), Some("TwentyFour_Hours")),
            "case {bucket:?}: every member the put carried comes back, got {:?}",
            held[0]
        );
    }
}
