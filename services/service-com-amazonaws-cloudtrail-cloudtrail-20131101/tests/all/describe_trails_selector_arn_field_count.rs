// SPDX-License-Identifier: CC0-1.0

//! Where `DescribeTrails` draws the line between an entry it READS as a CloudTrail ARN
//! and one it can only SELECT with, taken along the ARN's FIELD COUNT.
//!
//! The rule: `DescribeTrails` selects the trails to report, so an entry it cannot read as
//! a CloudTrail resource ARN — `arn:<partition>:cloudtrail:<region>:<account>:<resource>`,
//! every field present and the Region and the account non-empty — is only a selector, and
//! a selector matching no trail of the account narrows the answer instead of failing the
//! request; an entry it DOES read as a CloudTrail ARN and cannot read a trail name out of
//! refuses the whole call with the modelled ARN error.
//!
//! The rows here differ along how many colon-separated fields the entry holds: the trail's
//! own ARN truncated to each field count below the six an ARN is written with, the
//! complete six (which reads as the ARN it is and selects the trail), and more than six
//! (the resource part carrying colons, still read as an ARN). Beside them, the other
//! dimensions of "not a readable CloudTrail ARN": another vendor in the third field and a
//! first field that is not `arn` at all.
//!
//! The ARN form the rows are built from is the one the model states for this member —
//! `smithy_query(query="doc", shape="DescribeTrailsRequest", member="trailNameList")`:
//! "The format of a trail ARN is: arn:aws:cloudtrail:us-east-2:123456789012:trail/MyTrail".

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;
use service_common::arn::ARN_FIELDS;

use super::emulator::{Emulator, HOME_REGION};

/// The bucket the trail here delivers into, provisioned by the harness.
const BUCKET: &str = "field-count-bucket";

/// The one trail every case selects against.
const TRAIL: &str = "field-count-trail";

/// `arn` truncated to its first `fields` colon-separated fields.
fn truncated_to(arn: &str, fields: usize) -> String {
    arn.split(':').take(fields).collect::<Vec<_>>().join(":")
}

/// The `Name` of every trail a reply reports, in the order the reply carries them.
fn reported(body: &Value) -> Vec<String> {
    body["trailList"]
        .as_array()
        .map(|trails| {
            trails
                .iter()
                .map(|trail| trail["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The emulator with `TRAIL` created in the home Region, as a client creates it.
async fn emulator_with_the_trail() -> Emulator {
    let emulator = Emulator::new();
    emulator.provision_bucket(BUCKET, HOME_REGION);
    emulator
        .call_in(
            "CreateTrail",
            HOME_REGION,
            &json!({ "Name": TRAIL, "S3BucketName": BUCKET }),
        )
        .await
        .expect_ok("CreateTrail");
    emulator
}

/// RULE: an entry holding fewer fields than an ARN is written with spells no CloudTrail
/// resource, so it is a selector that matches nothing — alone it answers an empty
/// `trailList`, and beside an entry naming the stored trail it narrows the answer to that
/// trail. So does a complete ARN naming another vendor, and a value whose first field is
/// not `arn`.
#[tokio::test]
async fn an_entry_short_of_the_arn_field_count_only_narrows_the_selection() {
    let emulator = emulator_with_the_trail().await;
    let complete = trail_arn(HOME_REGION, TRAIL);

    let mut entries: Vec<(String, String)> = (1..ARN_FIELDS)
        .map(|fields| {
            (
                format!("the trail's own ARN truncated to {fields} field(s)"),
                truncated_to(&complete, fields),
            )
        })
        .collect();
    entries.extend([
        // The form the issue this suite pins recorded: four fields, the fourth junk.
        (
            "four fields, the Region field unreadable".to_string(),
            "arn:aws:cloudtrail:bad".to_string(),
        ),
        // Every field present, but the vendor is not this service, so the value names no
        // CloudTrail resource for the operation to read.
        (
            "a complete ARN naming another vendor".to_string(),
            complete.replacen("cloudtrail", "cloudtrails", 1),
        ),
        // All six fields, spelled with a first field that is not `arn`.
        (
            "a complete trail ARN whose first field is not arn".to_string(),
            complete.replacen("arn:", "urn:", 1),
        ),
    ]);

    for (case, entry) in entries {
        for (shape, list, expected) in [
            ("alone", vec![entry.clone()], Vec::<String>::new()),
            (
                "beside the stored trail",
                vec![TRAIL.to_string(), entry.clone()],
                vec![TRAIL.to_string()],
            ),
        ] {
            let case = format!("{case}, {shape}: {entry:?}");
            let reply = emulator
                .call("DescribeTrails", &json!({ "trailNameList": list }))
                .await;
            let names = reported(reply.expect_ok(&case));
            assert_eq!(
                names, expected,
                "case {case}: expected {expected:?}, got {names:?}"
            );
        }
    }
}

/// The boundary in the other direction: the complete ARN — exactly the six fields — IS
/// read as the trail's ARN and selects the trail, however the rest of the list is written.
#[tokio::test]
async fn the_complete_trail_arn_selects_the_trail() {
    let emulator = emulator_with_the_trail().await;
    let complete = trail_arn(HOME_REGION, TRAIL);

    for list in [
        vec![complete.clone()],
        vec![TRAIL.to_string(), complete.clone()],
        // An unreadable selector beside it takes nothing away from the trail it names.
        vec![complete.clone(), "arn:aws:cloudtrail:bad".to_string()],
    ] {
        let case = format!("DescribeTrails with {list:?}");
        let reply = emulator
            .call("DescribeTrails", &json!({ "trailNameList": list }))
            .await;
        let names = reported(reply.expect_ok(&case));
        assert_eq!(
            names,
            vec![TRAIL.to_string()],
            "case {case}: expected the stored trail, got {names:?}"
        );
    }
}

/// The CONTRAST: an entry holding the ARN's fields — six, or more because the resource
/// part itself carries colons — IS read as a CloudTrail ARN, so one whose resource part
/// spells no trail name refuses the whole call, naming the ARN the request wrote.
#[tokio::test]
async fn an_arn_whose_resource_spells_no_trail_name_refuses_the_call() {
    let emulator = emulator_with_the_trail().await;
    let account = engine::emulator_account_id();

    for (case, entry) in [
        // Six fields, the trail name left off entirely.
        ("no trail name at all", trail_arn(HOME_REGION, "")),
        // Six fields, a resource part that is no trail name.
        (
            "a resource part with adjacent punctuation",
            trail_arn(HOME_REGION, "my--namespace"),
        ),
        // Seven, because the resource part carries a colon — still read as an ARN.
        (
            "a seven-field value, the resource part carrying a colon",
            format!("arn:aws:cloudtrail:{HOME_REGION}:{account}:trail/{TRAIL}:extra"),
        ),
    ] {
        for list in [
            vec![entry.clone()],
            vec![TRAIL.to_string(), entry.clone()],
        ] {
            let case = format!("{case}, DescribeTrails with {list:?}");
            let reply = emulator
                .call("DescribeTrails", &json!({ "trailNameList": list }))
                .await;
            reply.expect_error(&case, 400, "CloudTrailARNInvalidException");
            let expected = format!("The ARN {entry} is invalid.");
            assert_eq!(
                reply.message(),
                expected,
                "case {case}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }

    // The refusals changed nothing: the stored trail still reports.
    let described = emulator.call("DescribeTrails", &json!({})).await;
    let names = reported(described.expect_ok("DescribeTrails after the refusals"));
    assert_eq!(
        names,
        vec![TRAIL.to_string()],
        "case DescribeTrails after the refusals: expected the stored trail, got {names:?}"
    );
}
