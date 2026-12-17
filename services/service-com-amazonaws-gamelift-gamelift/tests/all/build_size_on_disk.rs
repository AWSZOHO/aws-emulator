// SPDX-License-Identifier: CC0-1.0

//! What a build reports as `SizeOnDisk`, over the wire: 0 while it is `INITIALIZED` — "a new
//! build has been defined, but no files have been uploaded", so there is nothing to measure —
//! and the byte size of the build files the service read at its storage location once it is
//! `READY`, whichever read serves the build and whatever metadata update it has taken since.
//!
//! The harness (`GameLift`) is the one `hosting_loop` drives the production dispatch path
//! with; the build files live in the one object store this emulator holds, reached through
//! Amazon S3's own API.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::hosting_loop::{settle_due_transitions, GameLift, REGION};

/// The caller-owned bucket the build files of these cases are uploaded to.
const CALLER_BUCKET: &str = "my-own-sized-builds";

/// The status a successful create places a build in: "if successful, this operation creates a
/// new build resource with a unique build ID and places it in `INITIALIZED` status."
const STATUS_INITIALIZED: &str = "INITIALIZED";

/// The status a build whose files the service has read reaches: `Build$Status` — "`READY` --
/// the game build has been successfully uploaded."
const STATUS_READY: &str = "READY";

/// An `OperatingSystem` from the model's own enum (`smithy_query shape=OperatingSystem`).
const OPERATING_SYSTEM: &str = "AMAZON_LINUX_2023";

/// How long a poll for a change the service owes its own clock waits before giving up.
/// Generous on purpose: nothing here asserts how long a transition took.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// Create [`CALLER_BUCKET`] through S3's own API, in the Region every request here is signed
/// for.
async fn create_bucket(gamelift: &GameLift) {
    let body = format!(
        "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
         </CreateBucketConfiguration>"
    );
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}"), body.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "the bucket {CALLER_BUCKET} must be created, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
}

/// Upload `payload` to `key` in [`CALLER_BUCKET`].
async fn upload(gamelift: &GameLift, key: &str, payload: &[u8]) {
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}/{key}"), payload)
        .await;
    assert_eq!(
        status,
        200,
        "the build files must upload to {CALLER_BUCKET}/{key}, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
}

/// A caller-owned storage location naming the three members `CreateBuild` documents as
/// required.
fn caller_location(key: &str) -> Value {
    json!({
        "Bucket": CALLER_BUCKET,
        "Key": key,
        "RoleArn": "arn:aws:iam::123456789012:role/GameLiftBuildAccess",
    })
}

/// The build `ListBuilds` reports under `build_id`, which every page of the listing is
/// walked for.
async fn listed(gamelift: &GameLift, build_id: &str) -> Value {
    let mut next: Option<String> = None;
    loop {
        let mut request = json!({"Limit": 2});
        if let Some(token) = &next {
            request["NextToken"] = json!(token);
        }
        let page = gamelift.ok("ListBuilds", request).await;
        let builds = page["Builds"]
            .as_array()
            .unwrap_or_else(|| panic!("ListBuilds must report a Builds list, got {page}"))
            .clone();
        if let Some(found) = builds
            .iter()
            .find(|build| build["BuildId"] == json!(build_id))
        {
            return found.clone();
        }
        match page["NextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => panic!("ListBuilds must report the build {build_id}, last page {page}"),
        }
    }
}

/// A build reports the byte size of the files the service read at its storage location once
/// it is `READY`, and 0 while it is `INITIALIZED`; the size is the same whichever read serves
/// the build, and a metadata update does not change it.
///
/// The rows differ along what the rule generalises over: how many bytes the uploaded object
/// holds (including the zero-byte object, the smallest an upload can be), and whether an
/// object is at the location the build names at all.
#[tokio::test]
async fn a_ready_build_reports_the_size_of_the_files_it_was_created_from() {
    struct Case {
        label: &'static str,
        key: &'static str,
        /// The bytes uploaded to `key` before the build is created, or `None` for a
        /// location that holds no object.
        payload: Option<Vec<u8>>,
    }

    let cases = [
        Case {
            label: "a small zip",
            key: "builds/small.zip",
            payload: Some(b"PK\x03\x04small-build".to_vec()),
        },
        Case {
            label: "a zip of a few kilobytes",
            key: "builds/bigger.zip",
            payload: Some(vec![7_u8; 4096]),
        },
        Case {
            label: "a single-byte object",
            key: "builds/one-byte.zip",
            payload: Some(vec![42_u8]),
        },
        Case {
            label: "a zero-byte object",
            key: "builds/empty.zip",
            payload: Some(Vec::new()),
        },
        Case {
            label: "a location that holds no object at all",
            key: "builds/absent.zip",
            payload: None,
        },
    ];

    let gamelift = GameLift::new();
    create_bucket(&gamelift).await;

    let mut created: Vec<(&str, String, i64, &str)> = Vec::new();
    for case in &cases {
        let label = case.label;
        if let Some(payload) = &case.payload {
            upload(&gamelift, case.key, payload).await;
        }

        let build = gamelift
            .ok(
                "CreateBuild",
                json!({
                    "Name": label,
                    "OperatingSystem": OPERATING_SYSTEM,
                    "StorageLocation": caller_location(case.key),
                }),
            )
            .await["Build"]
            .clone();
        // The create itself "places it in INITIALIZED status", and an INITIALIZED build
        // reports 0 whatever its location holds: the service has not read the files yet.
        assert_eq!(
            (build["Status"].clone(), build["SizeOnDisk"].clone()),
            (json!(STATUS_INITIALIZED), json!(0)),
            "case {label:?}: a created build is INITIALIZED with SizeOnDisk 0, got {build}"
        );
        let build_id = build["BuildId"]
            .as_str()
            .expect("CreateBuild must report a BuildId")
            .to_string();
        match &case.payload {
            Some(payload) => created.push((
                label,
                build_id,
                i64::try_from(payload.len()).expect("the payload fits in a WholeNumberLong"),
                STATUS_READY,
            )),
            // A build whose files nobody uploaded stays INITIALIZED, so it keeps reporting 0.
            None => created.push((label, build_id, 0, STATUS_INITIALIZED)),
        }
    }

    for (label, build_id, size, settled_status) in &created {
        // The wait is for the CONDITION the service owes, never for a span.
        let deadline = Instant::now() + POLL_DEADLINE;
        let described = loop {
            settle_due_transitions(&gamelift);
            let described = gamelift
                .ok("DescribeBuild", json!({"BuildId": build_id}))
                .await["Build"]
                .clone();
            if described["Status"] == json!(settled_status) {
                break described;
            }
            assert!(
                Instant::now() < deadline,
                "case {label:?}: the build must reach {settled_status}, got {described}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(
            described["SizeOnDisk"],
            json!(size),
            "case {label:?}: a {settled_status} build must report SizeOnDisk {size}, got \
             {described}"
        );

        // Every read of the build serves the same record: the listing reports the same size,
        // and renaming the build — which carries no storage location — keeps it.
        let from_listing = listed(&gamelift, build_id).await;
        assert_eq!(
            from_listing, described,
            "case {label:?}: ListBuilds must report the same record as DescribeBuild, got \
             {from_listing}"
        );
        let renamed = gamelift
            .ok(
                "UpdateBuild",
                json!({"BuildId": build_id, "Name": format!("{label} renamed"), "Version": "2"}),
            )
            .await["Build"]
            .clone();
        assert_eq!(
            (
                renamed["SizeOnDisk"].clone(),
                renamed["Status"].clone(),
                renamed["Name"].clone()
            ),
            (
                json!(size),
                json!(settled_status),
                json!(format!("{label} renamed"))
            ),
            "case {label:?}: an update must rename the build and keep its upload, got {renamed}"
        );
        let after_update = gamelift
            .ok("DescribeBuild", json!({"BuildId": build_id}))
            .await["Build"]
            .clone();
        assert_eq!(
            after_update, renamed,
            "case {label:?}: a later describe must report what the update reported, got \
             {after_update}"
        );
    }
}

/// `ListBuilds` reports the account's builds, narrowed to one status when the request names
/// one: "to retrieve all builds, leave this parameter empty."
#[tokio::test]
async fn listing_builds_reports_the_account_builds_filtered_by_status() {
    let gamelift = GameLift::new();
    create_bucket(&gamelift).await;
    upload(&gamelift, "builds/listed.zip", b"PK\x03\x04listed").await;

    // One build whose files are there, which becomes READY, and one whose location holds
    // nothing, which stays INITIALIZED.
    let mut ids: Vec<(String, &str)> = Vec::new();
    for (name, key, status) in [
        ("uploaded", "builds/listed.zip", STATUS_READY),
        ("not-uploaded", "builds/never-uploaded.zip", STATUS_INITIALIZED),
    ] {
        let build = gamelift
            .ok(
                "CreateBuild",
                json!({
                    "Name": name,
                    "OperatingSystem": OPERATING_SYSTEM,
                    "StorageLocation": caller_location(key),
                }),
            )
            .await["Build"]
            .clone();
        ids.push((
            build["BuildId"]
                .as_str()
                .expect("CreateBuild must report a BuildId")
                .to_string(),
            status,
        ));
    }
    settle_due_transitions(&gamelift);

    // Every build of the account, and the two status filters, plus a status no stored build
    // is in — which selects none of them rather than failing.
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "no status filter",
            json!({}),
            ids.iter().map(|(id, _)| id.clone()).collect(),
        ),
        (
            "the READY builds",
            json!({"Status": STATUS_READY}),
            ids.iter()
                .filter(|(_, status)| *status == STATUS_READY)
                .map(|(id, _)| id.clone())
                .collect(),
        ),
        (
            "the INITIALIZED builds",
            json!({"Status": STATUS_INITIALIZED}),
            ids.iter()
                .filter(|(_, status)| *status == STATUS_INITIALIZED)
                .map(|(id, _)| id.clone())
                .collect(),
        ),
        ("a status no build is in", json!({"Status": "FAILED"}), Vec::new()),
    ];

    for (case, request, expected) in &cases {
        let reported = gamelift.ok("ListBuilds", request.clone()).await;
        let mut listed: Vec<String> = reported["Builds"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Builds must be a list, got {reported}"))
            .iter()
            .map(|build| build["BuildId"].as_str().unwrap_or_default().to_string())
            .collect();
        let mut wanted = expected.clone();
        listed.sort();
        wanted.sort();
        assert_eq!(
            listed, wanted,
            "case {case:?}: expected the builds {wanted:?}, got {listed:?} in {reported}"
        );
        assert!(
            reported.get("NextToken").is_none(),
            "case {case:?}: a whole result set carries no NextToken, got {reported}"
        );
    }

    // A token this collection did not issue is no offset into it.
    let (status, body) = gamelift
        .call("ListBuilds", &json!({"NextToken": "not-a-token"}))
        .await;
    let code = super::hosting_loop::error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidRequestException"),
        "a foreign pagination token must be refused, got {status} {code} with body {body}"
    );
}
