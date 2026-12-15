// SPDX-License-Identifier: CC0-1.0

//! What a trail-configuration request may ASK FOR, and in whose words each refusal is
//! worded.
//!
//! `CreateTrail`, `UpdateTrail` and `PutEventSelectors` read the settings a request
//! carries before anything is written, so every rule below is about the REQUEST rather
//! than about any resource it points at:
//!
//! * the parameter combination: a trail that covers every Region delivers global service
//!   events, so a request that asks for a multi-Region trail and turns those events off
//!   is refused (`InvalidParameterCombinationException`) and nothing is stored — the
//!   created trail does not exist afterwards;
//! * the documented bounds on a member, and the sentence the service words each refusal
//!   with: an S3 key prefix past its maximum, and an `S3BucketName` outside the published
//!   Amazon S3 naming rules, whose refusal states WHICH rule the name broke — a length
//!   bound states that bound and the length the request sent, while a rule about the
//!   SHAPE of the name names the value, and each such rule of the published set is a row;
//! * a basic event selector's `DataResources.Values`: "an array of Amazon Resource Name
//!   (ARN) strings or partial ARN strings for the specified resource type", so a value in
//!   no ARN form is refused and the selectors the trail already carried are left exactly
//!   as they were.
//!
//! Each table spans its class rather than restating one row: both operations that set a
//! trail's configuration, each member at its bound and one past it, and each form a data
//! resource value takes.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state;
use service_common::s3_bucket_name::{
    MAX_BUCKET_NAME_CHARS, MIN_BUCKET_NAME_CHARS, RESERVED_PREFIXES, RESERVED_SUFFIXES,
};

use super::emulator::{Emulator, HOME_REGION};

/// The HTTP status CloudTrail answers every refusal in this suite with.
const REFUSED_STATUS: u16 = 400;

/// A trail whose configuration the rows below move, and the bucket it delivers to.
async fn trail(emulator: &Emulator, name: &str) -> String {
    let bucket = format!("{name}-bucket");
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": name, "S3BucketName": bucket}),
        )
        .await
        .expect_ok(&format!("CreateTrail {name}"));
    bucket
}

/// A multi-Region trail INCLUDES global service events: the two members may not be
/// combined the other way, on either operation that sets them, and the create that was
/// refused left no trail behind.
#[tokio::test]
async fn a_multi_region_trail_must_include_global_service_events() {
    let emulator = Emulator::new();
    let held = "combination-held";
    trail(&emulator, held).await;

    // (case, the two members as the request carries them, whether the request is served)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a multi-Region trail excluding global service events",
            json!({"IsMultiRegionTrail": true, "IncludeGlobalServiceEvents": false}),
            false,
        ),
        (
            "a multi-Region trail including them",
            json!({"IsMultiRegionTrail": true, "IncludeGlobalServiceEvents": true}),
            true,
        ),
        (
            "a single-Region trail excluding them",
            json!({"IsMultiRegionTrail": false, "IncludeGlobalServiceEvents": false}),
            true,
        ),
        (
            "a single-Region trail including them",
            json!({"IsMultiRegionTrail": false, "IncludeGlobalServiceEvents": true}),
            true,
        ),
        (
            // Neither member alone states the combination: a request that carries one of
            // them asks nothing about the other.
            "a multi-Region trail saying nothing about global service events",
            json!({"IsMultiRegionTrail": true}),
            true,
        ),
        (
            "global service events excluded, saying nothing about the Regions",
            json!({"IncludeGlobalServiceEvents": false}),
            true,
        ),
    ];

    for (index, (case, members, served)) in rows.into_iter().enumerate() {
        let created = format!("combination-create-{index}");
        for operation in ["CreateTrail", "UpdateTrail"] {
            let case = format!("{operation} with {case}");
            let mut request = match operation {
                "CreateTrail" => json!({
                    "Name": created,
                    "S3BucketName": format!("{created}-bucket"),
                }),
                _ => json!({"Name": held}),
            };
            for (member, value) in members.as_object().expect("the row is an object") {
                request[member] = value.clone();
            }
            let reply = emulator.call(operation, &request).await;

            if served {
                reply.expect_ok(&case);
                continue;
            }
            reply.expect_error(&case, REFUSED_STATUS, "InvalidParameterCombinationException");
            assert_eq!(
                reply.message(),
                state::MULTI_REGION_NEEDS_GLOBAL_SERVICE_EVENTS_MESSAGE,
                "case {case}: expected the sentence that states the rule, got {:?}",
                reply.body
            );
        }

        if served {
            // The create of this row was served, so the trail it created is read back
            // reporting the combination it asked for.
            let read = emulator.call("GetTrail", &json!({"Name": created})).await;
            let trail = read.expect_ok(&format!("GetTrail {created}"))["Trail"].clone();
            assert_eq!(
                trail.get("Name").and_then(Value::as_str),
                Some(created.as_str()),
                "case {case}: expected the created trail to be readable, got {trail:?}"
            );
            continue;
        }
        // A refused create wrote NOTHING: the trail it would have created does not
        // exist, so reading it is the not-found refusal.
        let read = emulator.call("GetTrail", &json!({"Name": created})).await;
        read.expect_error(
            &format!("GetTrail after the refused {case}"),
            state::TRAIL_NOT_FOUND_STATUS,
            "TrailNotFoundException",
        );
        assert_eq!(
            read.message(),
            state::unknown_trail_message(&created),
            "case {case}: expected the refusal to name the trail and the account, got {:?}",
            read.body
        );
    }
}

/// An `S3KeyPrefix` past its documented maximum is refused in CloudTrail's own sentence,
/// which names the prefix the request sent — the same sentence from either operation that
/// sets it — and the bound itself is served.
#[tokio::test]
async fn an_s3_key_prefix_past_its_maximum_is_refused_naming_the_prefix() {
    let emulator = Emulator::new();
    let held = "prefix-held";
    trail(&emulator, held).await;

    // (case, the prefix, whether it is served) — the documented bound
    // (`state::S3_KEY_PREFIX_MAX_LEN`, "The maximum length is 200 characters") and one
    // character either side of it.
    let rows: Vec<(&str, String, bool)> = vec![
        ("a prefix well inside the bound", "logs/prod".to_string(), true),
        (
            "a prefix one character short of the bound",
            "p".repeat(state::S3_KEY_PREFIX_MAX_LEN - 1),
            true,
        ),
        (
            "a prefix at the bound",
            "p".repeat(state::S3_KEY_PREFIX_MAX_LEN),
            true,
        ),
        (
            "a prefix one character past the bound",
            "p".repeat(state::S3_KEY_PREFIX_MAX_LEN + 1),
            false,
        ),
        (
            "a prefix far past the bound",
            "p".repeat(state::S3_KEY_PREFIX_MAX_LEN * 3),
            false,
        ),
    ];

    for (index, (case, prefix, served)) in rows.into_iter().enumerate() {
        for operation in ["CreateTrail", "UpdateTrail"] {
            let case = format!("{operation} with {case}");
            let request = match operation {
                "CreateTrail" => json!({
                    "Name": format!("prefix-create-{index}"),
                    "S3BucketName": format!("prefix-create-{index}-bucket"),
                    "S3KeyPrefix": prefix,
                }),
                _ => json!({"Name": held, "S3KeyPrefix": prefix}),
            };
            let reply = emulator.call(operation, &request).await;
            if served {
                reply.expect_ok(&case);
                continue;
            }
            reply.expect_error(&case, REFUSED_STATUS, "InvalidS3PrefixException");
            assert_eq!(
                reply.message(),
                format!("S3 prefix is longer than maximum length: {prefix}"),
                "case {case}: expected the prefix inside the service's own sentence, got \
                 {:?}",
                reply.body
            );
        }
    }
}

/// An `S3BucketName` no bucket can carry is refused with the RULE it broke: a name
/// shorter or longer than the published length bounds states that bound and the length
/// the request sent, a request that named no bucket at all states that, and a name that
/// breaks a rule about its shape names the value.
#[tokio::test]
async fn an_invalid_s3_bucket_name_is_refused_with_the_rule_it_broke() {
    let emulator = Emulator::new();
    let held = "bucket-name-held";
    trail(&emulator, held).await;

    // (case, the name, the expected sentence or `None` when the name is served) — one row
    // per class of the published rules, at each length bound and one character past it.
    let rows: Vec<(&str, String, Option<String>)> = vec![
        (
            "no name at all",
            String::new(),
            Some(state::S3_BUCKET_NAME_BLANK_MESSAGE.to_string()),
        ),
        (
            "one character",
            "b".to_string(),
            Some(format!(
                "S3 bucket name too short. Minimum allowed length: \
                 {MIN_BUCKET_NAME_CHARS} characters. Specified name length: 1 characters."
            )),
        ),
        (
            "one character short of the minimum",
            "b".repeat(MIN_BUCKET_NAME_CHARS - 1),
            Some(format!(
                "S3 bucket name too short. Minimum allowed length: \
                 {MIN_BUCKET_NAME_CHARS} characters. Specified name length: {} characters.",
                MIN_BUCKET_NAME_CHARS - 1
            )),
        ),
        (
            "a name at the minimum",
            "b".repeat(MIN_BUCKET_NAME_CHARS),
            None,
        ),
        (
            "a name at the maximum",
            "b".repeat(MAX_BUCKET_NAME_CHARS),
            None,
        ),
        (
            "one character past the maximum",
            "b".repeat(MAX_BUCKET_NAME_CHARS + 1),
            Some(format!(
                "S3 bucket name too long. Maximum allowed length: \
                 {MAX_BUCKET_NAME_CHARS} characters. Specified name length: {} characters.",
                MAX_BUCKET_NAME_CHARS + 1
            )),
        ),
        (
            // A rule about the SHAPE of the name rather than its size: the published
            // character set ("can consist only of lowercase letters, numbers, dots (.),
            // and hyphens (-)"), whose refusal names the value.
            "an upper-case letter",
            "Invalid-Bucket".to_string(),
            Some("S3 bucket name Invalid-Bucket is not valid".to_string()),
        ),
        (
            "two adjacent dots",
            "two..dots".to_string(),
            Some("S3 bucket name two..dots is not valid".to_string()),
        ),
    ];

    for (index, (case, bucket, expected)) in rows.into_iter().enumerate() {
        for operation in ["CreateTrail", "UpdateTrail"] {
            let case = format!("{operation} with {case}");
            let request = match operation {
                "CreateTrail" => json!({
                    "Name": format!("bucket-name-create-{index}"),
                    "S3BucketName": bucket,
                }),
                _ => json!({"Name": held, "S3BucketName": bucket}),
            };
            let reply = emulator.call(operation, &request).await;
            let Some(expected) = expected.as_deref() else {
                reply.expect_ok(&case);
                continue;
            };
            reply.expect_error(&case, REFUSED_STATUS, "InvalidS3BucketNameException");
            assert_eq!(
                reply.message(),
                expected,
                "case {case}: expected the sentence for the rule the name broke, got {:?}",
                reply.body
            );
        }
    }
}

/// Every published naming rule about the SHAPE of a bucket name — the character set, the
/// first and last character, the IP-address form, and each reserved prefix and suffix —
/// refuses a trail destination in the one sentence that names the value, from both
/// operations that set a destination; a name that only comes CLOSE to a reserved affix is
/// served, and no refused name becomes the destination the trail reports.
///
/// The affixes are read from the catalogs the published rules are recorded in
/// (`service_common::s3_bucket_name::RESERVED_PREFIXES` / `RESERVED_SUFFIXES`), so each
/// one is a row here by construction rather than by a list written out again — including
/// the ones no recorded request carries.
#[tokio::test]
async fn a_bucket_name_breaking_a_shape_rule_is_refused_naming_the_value() {
    let emulator = Emulator::new();
    let held = "bucket-shape-held";
    // The destination the held trail is configured with, which only a SERVED row moves.
    let mut destination = trail(&emulator, held).await;

    // (case, the name, whether the request is served) — each reserved affix and a name
    // that carries all but one character of it, then the rules about the characters
    // themselves.
    let mut rows: Vec<(String, String, bool)> = Vec::new();
    for prefix in RESERVED_PREFIXES {
        rows.push((
            format!("the reserved prefix {prefix}"),
            format!("{prefix}probe-bucket"),
            false,
        ));
        rows.push((
            format!("a name that only opens like the prefix {prefix}"),
            format!("{}probe-bucket", &prefix[..prefix.len() - 1]),
            true,
        ));
    }
    for suffix in RESERVED_SUFFIXES {
        rows.push((
            format!("the reserved suffix {suffix}"),
            format!("probe-bucket{suffix}"),
            false,
        ));
        rows.push((
            format!("a name that only ends like the suffix {suffix}"),
            format!("probe-bucket{}", &suffix[1..]),
            true,
        ));
    }
    for (case, bucket, served) in [
        ("a name formatted as an IP address", "192.168.5.4", false),
        ("a name that only looks like one", "192.168.5.4a", true),
        ("a leading hyphen", "-probe-bucket", false),
        ("a trailing hyphen", "probe-bucket-", false),
        ("a leading dot", ".probe-bucket", false),
        ("a trailing dot", "probe-bucket.", false),
        ("a character outside the published set", "probe_bucket", false),
        ("a name every rule admits", "probe-bucket", true),
    ] {
        rows.push((case.to_string(), bucket.to_string(), served));
    }

    for (index, (case, bucket, served)) in rows.into_iter().enumerate() {
        for operation in ["CreateTrail", "UpdateTrail"] {
            let case = format!("{operation} with {case}");
            let request = match operation {
                "CreateTrail" => json!({
                    "Name": format!("bucket-shape-create-{index}"),
                    "S3BucketName": bucket,
                }),
                _ => json!({"Name": held, "S3BucketName": bucket}),
            };
            let reply = emulator.call(operation, &request).await;

            if served {
                let body = reply.expect_ok(&case).clone();
                assert_eq!(
                    body["S3BucketName"],
                    json!(bucket),
                    "case {case}: expected the served destination to be reported, got {body:?}"
                );
                if operation == "UpdateTrail" {
                    destination.clone_from(&bucket);
                }
                continue;
            }
            reply.expect_error(&case, REFUSED_STATUS, "InvalidS3BucketNameException");
            assert_eq!(
                reply.message(),
                format!("S3 bucket name {bucket} is not valid"),
                "case {case}: expected the sentence that names the value, got {:?}",
                reply.body
            );
        }

        // Read back: the held trail reports the destination it is configured with, so a
        // refused name never became one.
        let read = emulator.call("GetTrail", &json!({"Name": held})).await;
        let trail = read.expect_ok(&format!("GetTrail after {case}"))["Trail"].clone();
        assert_eq!(
            trail["S3BucketName"],
            json!(destination),
            "case {case}: expected the trail to keep destination {destination}, got {trail:?}"
        );
    }
}

/// A `KmsKeyId` longer than a key identifier may be names no key anywhere, so it is
/// refused as a malformed PARAMETER naming the value as written — not as a key that could
/// not be found, which is what every identifier WITHIN that bound is refused as.
#[tokio::test]
async fn a_kms_key_identifier_past_its_maximum_length_is_an_invalid_parameter() {
    use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::referenced_resources
        as referenced;

    let emulator = Emulator::without_provisioned_destinations();
    let bucket = "key-length-bucket";
    emulator.provision_bucket(bucket, HOME_REGION);
    let held = "key-length-held";
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": held, "S3BucketName": bucket}),
        )
        .await
        .expect_ok("CreateTrail for the key-length rows");

    // (case, the identifier, the expected error code) — the bound
    // (`referenced::KEY_IDENTIFIER_MAX_LEN`) and one character past it, from both
    // operations that set the member.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "an identifier at the longest a key identifier may be",
            "k".repeat(referenced::KEY_IDENTIFIER_MAX_LEN),
            "KmsKeyNotFoundException",
        ),
        (
            "an identifier one character past that bound",
            "k".repeat(referenced::KEY_IDENTIFIER_MAX_LEN + 1),
            "InvalidKmsKeyIdException",
        ),
        (
            "an identifier far past that bound",
            "k".repeat(referenced::KEY_IDENTIFIER_MAX_LEN * 2),
            "InvalidKmsKeyIdException",
        ),
    ];

    for (index, (case, key_id, code)) in rows.into_iter().enumerate() {
        for operation in ["CreateTrail", "UpdateTrail"] {
            let case = format!("{operation} with {case}");
            let request = match operation {
                "CreateTrail" => json!({
                    "Name": format!("key-length-create-{index}"),
                    "S3BucketName": bucket,
                    "KmsKeyId": key_id,
                }),
                _ => json!({"Name": held, "KmsKeyId": key_id}),
            };
            let reply = emulator.call(operation, &request).await;
            reply.expect_error(&case, REFUSED_STATUS, code);
            if code == "InvalidKmsKeyIdException" {
                assert_eq!(
                    reply.message(),
                    referenced::invalid_kms_key_id_message(&key_id),
                    "case {case}: expected the refusal to name the identifier as written, \
                     got a {}-character message",
                    reply.message().chars().count()
                );
            }
        }
        // No refusal left a key on the held trail.
        let read = emulator.call("GetTrail", &json!({"Name": held})).await;
        let trail = read.expect_ok("GetTrail after the refusals")["Trail"].clone();
        assert_eq!(
            trail.get("KmsKeyId").cloned().unwrap_or(Value::Null),
            Value::Null,
            "case {case}: a refused identifier must leave the trail without a key, got \
             {trail:?}"
        );
    }
}

/// A basic data resource is named by "ARN strings or partial ARN strings", so a value
/// that opens an ARN is stored and one in no ARN form is refused — and the refusal leaves
/// the selectors the trail already carried exactly as they were, `ReadWriteType`
/// included.
#[tokio::test]
async fn a_data_resource_value_must_be_an_arn_or_a_partial_arn() {
    let emulator = Emulator::new();
    let name = "selector-values";
    let bucket = trail(&emulator, name).await;

    // The selector the trail carries before any refusal: a read/write scope the request
    // chose rather than the documented default, and a data resource named by an ARN.
    let held = json!({
        "ReadWriteType": "WriteOnly",
        "IncludeManagementEvents": false,
        "DataResources": [{
            "Type": "AWS::S3::Object",
            "Values": [format!("arn:aws:s3:::{bucket}/held-prefix")],
        }],
    });
    emulator
        .call(
            "PutEventSelectors",
            &json!({"TrailName": name, "EventSelectors": [held]}),
        )
        .await
        .expect_ok("PutEventSelectors with the held selector");

    // (case, the resource type, the value, whether it names resources) — each form the
    // model's own examples give, and each way a value names nothing.
    let rows: Vec<(&str, &str, String, bool)> = vec![
        (
            "a whole service",
            "AWS::S3::Object",
            "arn:aws:s3".to_string(),
            true,
        ),
        (
            "a bucket with an empty object prefix",
            "AWS::S3::Object",
            format!("arn:aws:s3:::{bucket}/"),
            true,
        ),
        (
            "a bucket and an object prefix",
            "AWS::S3::Object",
            format!("arn:aws:s3:::{bucket}/example-images"),
            true,
        ),
        (
            "every function of the account",
            "AWS::Lambda::Function",
            "arn:aws:lambda".to_string(),
            true,
        ),
        (
            "one function's own ARN",
            "AWS::Lambda::Function",
            "arn:aws:lambda:us-east-1:000000000000:function:helloworld".to_string(),
            true,
        ),
        (
            "one table's own ARN",
            "AWS::DynamoDB::Table",
            "arn:aws:dynamodb:us-east-1:000000000000:table/orders".to_string(),
            true,
        ),
        (
            "another partition",
            "AWS::S3::Object",
            "arn:aws-cn:s3".to_string(),
            true,
        ),
        (
            "a bare bucket and prefix",
            "AWS::S3::Object",
            format!("{bucket}/unused-prefix/"),
            false,
        ),
        (
            "a bare bucket name",
            "AWS::S3::Object",
            bucket.clone(),
            false,
        ),
        (
            "a bare function name",
            "AWS::Lambda::Function",
            "helloworld".to_string(),
            false,
        ),
        (
            "the ARN scheme alone",
            "AWS::S3::Object",
            "arn".to_string(),
            false,
        ),
        (
            "the ARN scheme and nothing after it",
            "AWS::S3::Object",
            "arn:".to_string(),
            false,
        ),
        (
            "a partition with no service after it",
            "AWS::S3::Object",
            "arn:aws".to_string(),
            false,
        ),
        (
            "an empty service segment",
            "AWS::S3::Object",
            "arn:aws:".to_string(),
            false,
        ),
        (
            "an empty partition",
            "AWS::S3::Object",
            "arn::s3".to_string(),
            false,
        ),
        (
            "the empty value",
            "AWS::S3::Object",
            String::new(),
            false,
        ),
    ];

    for (case, resource_type, value, names_resources) in rows {
        let selector = json!({
            "ReadWriteType": "All",
            "IncludeManagementEvents": true,
            "DataResources": [{"Type": resource_type, "Values": [value]}],
        });
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({"TrailName": name, "EventSelectors": [selector]}),
            )
            .await;

        if names_resources {
            let put = reply.expect_ok(case).clone();
            assert_eq!(
                put["EventSelectors"][0]["DataResources"][0]["Values"][0],
                json!(value),
                "case {case}: expected the value to be stored as sent, got {put:?}"
            );
            // Put it back the way it was, so the refused rows below are judged against
            // the held selector rather than against the row before them.
            emulator
                .call(
                    "PutEventSelectors",
                    &json!({"TrailName": name, "EventSelectors": [held]}),
                )
                .await
                .expect_ok("PutEventSelectors restoring the held selector");
            continue;
        }

        reply.expect_error(case, REFUSED_STATUS, "InvalidEventSelectorsException");
        assert_eq!(
            reply.message(),
            state::value_not_valid_message("DataResources.Values", &value),
            "case {case}: expected the refusal to name the member and the value, got {:?}",
            reply.body
        );

        // The refused request stored NOTHING: the trail still reports the selector it
        // carried, in the form it was stored in and with the scope it was given.
        let read = emulator
            .call("GetEventSelectors", &json!({"TrailName": name}))
            .await;
        let selectors = read.expect_ok(case)["EventSelectors"].clone();
        assert_eq!(
            selectors[0]["DataResources"][0]["Values"][0],
            json!(format!("arn:aws:s3:::{bucket}/held-prefix")),
            "case {case}: a refused selector must leave the stored one alone, got \
             {selectors:?}"
        );
        assert_eq!(
            selectors[0]["ReadWriteType"],
            json!("WriteOnly"),
            "case {case}: the stored read/write scope must not fall back to the default, \
             got {selectors:?}"
        );
    }
}
