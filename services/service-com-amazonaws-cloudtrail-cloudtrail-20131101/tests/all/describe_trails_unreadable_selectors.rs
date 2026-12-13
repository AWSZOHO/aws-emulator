// SPDX-License-Identifier: CC0-1.0

//! Which `trailNameList` entry `DescribeTrails` can READ, and which it can only SELECT
//! with, end to end over the wire.
//!
//! The rule: `DescribeTrails` reads an entry as a trail ARN only when the entry IS a
//! CloudTrail resource ARN — `arn:<partition>:cloudtrail:<region>:<account>:<resource>`
//! with a Region and an account — so a value that merely opens like an ARN and holds too
//! few fields to be one spells no CloudTrail resource at all and can only be a selector;
//! a selector that matches no trail of the account narrows the answer, and the call is
//! served with the trails its other entries name. What the operation refuses is an entry
//! it DOES read as a CloudTrail ARN and cannot read a trail identifier out of.
//!
//! The rows differ along what the rule generalises over: which ARN field is missing, how
//! many fields the value holds, whether another service is named in it, whether the entry
//! stands alone or beside an entry naming a stored trail, and — for the refusal side —
//! which unreadable resource part the CloudTrail ARN carries.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::{Emulator, HOME_REGION};

/// The bucket the trails here deliver into, provisioned by the harness.
const BUCKET: &str = "selector-forms-bucket";

/// Create `name` in the home Region over the wire, as a client does.
async fn create_trail(emulator: &Emulator, name: &str) {
    emulator
        .call_in(
            "CreateTrail",
            HOME_REGION,
            &json!({ "Name": name, "S3BucketName": BUCKET }),
        )
        .await
        .expect_ok(&format!("CreateTrail {name}"));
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

/// RULE: an entry that is no readable CloudTrail resource ARN is a SELECTOR — it matches
/// nothing and narrows the answer — so the call is served and the trails named by the
/// rest of the list are reported.
#[tokio::test]
async fn an_entry_that_is_no_readable_cloudtrail_arn_narrows_the_selection() {
    let emulator = Emulator::new();
    emulator.provision_bucket(BUCKET, HOME_REGION);
    create_trail(&emulator, "selector-one").await;

    // (case, the entry — each a value that opens like an ARN and is no readable
    //  CloudTrail resource ARN)
    let entries: Vec<(&str, String)> = vec![
        (
            "too few fields to be an ARN at all",
            "arn:aws:cloudtrail:bad".to_string(),
        ),
        ("nothing but the lead-in", "arn:".to_string()),
        ("two fields", "arn:aws".to_string()),
        (
            "another service's ARN",
            "arn:aws:s3:::a-bucket".to_string(),
        ),
        (
            "a CloudTrail ARN leaving the Region empty",
            "arn:aws:cloudtrail::000000000000:trail/selector-one".to_string(),
        ),
        (
            "a CloudTrail ARN leaving the account empty",
            format!("arn:aws:cloudtrail:{HOME_REGION}::trail/selector-one"),
        ),
        (
            "a value naming no service at all",
            "arn::::::trail/selector-one".to_string(),
        ),
    ];

    for (case, entry) in entries {
        // Alone the entry selects nothing; beside a stored name it narrows to that name.
        for (shape, list, expected) in [
            ("alone", vec![entry.clone()], Vec::<String>::new()),
            (
                "beside a stored name",
                vec!["selector-one".to_string(), entry.clone()],
                vec!["selector-one".to_string()],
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

/// The CONTRAST: an entry the operation DOES read as a CloudTrail ARN and cannot read a
/// trail identifier out of refuses the whole call with the modelled ARN error, naming the
/// ARN the request wrote. The rows differ in the unreadable resource part.
#[tokio::test]
async fn a_cloudtrail_arn_carrying_no_trail_name_refuses_the_call() {
    let emulator = Emulator::new();
    emulator.provision_bucket(BUCKET, HOME_REGION);
    create_trail(&emulator, "selector-one").await;
    let account = engine::emulator_account_id();

    for entry in [
        // A trail ARN whose name part is empty.
        trail_arn(HOME_REGION, ""),
        // A resource part spelled some other way than `trail/<name>`.
        format!("arn:aws:cloudtrail:{HOME_REGION}:{account}:trail:selector-one"),
        format!("arn:aws:cloudtrail:{HOME_REGION}:{account}:nottypedatall"),
    ] {
        for list in [
            vec![entry.clone()],
            vec!["selector-one".to_string(), entry.clone()],
        ] {
            let case = format!("DescribeTrails with {list:?}");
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

    // The registry is untouched by the refusals: the stored trail still reports.
    let described = emulator.call("DescribeTrails", &json!({})).await;
    let names = reported(described.expect_ok("DescribeTrails after the refusals"));
    assert_eq!(
        names,
        vec!["selector-one".to_string()],
        "case DescribeTrails after the refusals: expected the stored trail, got {names:?}"
    );
}
