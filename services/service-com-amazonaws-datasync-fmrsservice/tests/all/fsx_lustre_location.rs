// SPDX-License-Identifier: CC0-1.0

//! Amazon FSx for Lustre transfer locations, driven end to end over HTTP.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router. Nothing reaches into the state struct, so a response that is not
//! computed from persisted state cannot pass.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite signs for. It is deliberately NOT the
/// emulator's default, so an ARN that carries it proves the region came from the
/// request's SigV4 credential scope.
const SIGNED_REGION: &str = "us-west-2";

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_slice(&payload).unwrap_or_else(|_| {
            serde_json::json!({ "__unparsed": String::from_utf8_lossy(&payload) })
        })
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(
    router: &MultiServiceRouter,
    operation: &str,
    body: serde_json::Value,
    case: &str,
) -> serde_json::Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A call that must be refused with HTTP 400 `InvalidRequestException` whose message
/// contains `expected_message`.
async fn invalid_request(
    router: &MultiServiceRouter,
    operation: &str,
    body: serde_json::Value,
    expected_message: &str,
    case: &str,
) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer 400, got {status} with {parsed}"
    );
    let wire_type = parsed["__type"].as_str().unwrap_or_default();
    assert!(
        wire_type.contains("InvalidRequestException"),
        "case {case:?}: expected an InvalidRequestException from {operation}, got {parsed}"
    );
    let message = parsed["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(expected_message),
        "case {case:?}: expected the refusal to say {expected_message:?}, got {message:?}"
    );
}

/// A required string member of a response body.
fn string(body: &serde_json::Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// The modelled `LocationArn` shape: `…:location/loc-[0-9a-z]{17}`.
fn assert_location_arn(arn: &str, case: &str) {
    let prefix = format!("arn:aws:datasync:{SIGNED_REGION}:{ACCOUNT}:location/loc-");
    let id = arn.strip_prefix(&prefix).unwrap_or_default();
    assert!(
        id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()),
        "case {case:?}: expected a {prefix}<17 lowercase alphanumerics> ARN, got {arn:?}"
    );
}

/// The modelled `FsxFilesystemArn` for a file system in `partition` and `region`
/// (`^arn:(aws|aws-cn|…):fsx:[a-z\-0-9]+:[0-9]{12}:file-system/fs-[0-9a-f]+$`).
fn filesystem_arn(partition: &str, region: &str, filesystem_id: &str) -> String {
    format!("arn:{partition}:fsx:{region}:{ACCOUNT}:file-system/{filesystem_id}")
}

/// The modelled `Ec2SecurityGroupArn`s for `ids`, in `partition` and `region`.
fn security_group_arns(
    partition: &str,
    region: &str,
    ids: &[&'static str],
) -> Vec<serde_json::Value> {
    ids.iter()
        .map(|id| {
            serde_json::json!(format!(
                "arn:{partition}:ec2:{region}:{ACCOUNT}:security-group/{id}"
            ))
        })
        .collect()
}

/// One `CreateLocationFsxLustre` request and what the location it stored must report.
struct Row {
    case: &'static str,
    /// The partition and Region of the file system and its security groups — not the
    /// Region the request is signed for.
    partition: &'static str,
    region: &'static str,
    filesystem_id: &'static str,
    security_group_ids: &'static [&'static str],
    /// The mount path the request names, or `None` for a request that names none.
    subdirectory: Option<&'static str>,
    expected_uri: &'static str,
}

/// RULE: `CreateLocationFsxLustre` stores the whole location it mints and
/// `DescribeLocationFsxLustre` reports it from that state: its `LocationUri` is
/// `TYPE://GLOBAL_ID/SUBDIR` over the Region and file system id of the `FsxFilesystemArn`
/// and the mount path in force, and the security groups it reports are the ones the
/// request named.
///
/// The rows span what the rule generalises over: a request that names NO mount path (the
/// file system's root directory, which `Subdirectory` documents as the default) beside the
/// spellings that denote one path, every security-group count the modelled
/// `Ec2SecurityGroupArnList` admits (`len 1..5`), the file-system id widths and partitions
/// the modelled `FsxFilesystemArn` admits (`fs-[0-9a-f]+`, `aws|aws-cn|aws-us-gov|…`), and
/// a file system in a Region other than the one the request was signed for.
#[tokio::test]
async fn created_fsx_lustre_locations_are_reported_from_state() {
    let rows = [
        Row {
            case: "no mount path at all, one security group",
            partition: "aws",
            region: SIGNED_REGION,
            filesystem_id: "fs-0123456789abcdef0",
            security_group_ids: &["sg-0123456789abcdef0"],
            subdirectory: None,
            expected_uri: "fsxl://us-west-2.fs-0123456789abcdef0/",
        },
        Row {
            case: "the root directory named explicitly",
            partition: "aws",
            region: SIGNED_REGION,
            filesystem_id: "fs-0123456789abcdef1",
            security_group_ids: &["sg-0123456789abcdef1"],
            subdirectory: Some("/"),
            expected_uri: "fsxl://us-west-2.fs-0123456789abcdef1/",
        },
        Row {
            case: "a mount path spelled without slashes",
            partition: "aws",
            region: SIGNED_REGION,
            filesystem_id: "fs-0123456789abcdef2",
            security_group_ids: &["sg-0123456789abcdef2", "sg-0123456789abcdef3"],
            subdirectory: Some("keep"),
            expected_uri: "fsxl://us-west-2.fs-0123456789abcdef2/keep/",
        },
        Row {
            case: "the same mount path with leading and trailing slashes",
            partition: "aws",
            region: SIGNED_REGION,
            filesystem_id: "fs-0123456789abcdef2",
            security_group_ids: &["sg-0123456789abcdef2"],
            subdirectory: Some("/keep/"),
            expected_uri: "fsxl://us-west-2.fs-0123456789abcdef2/keep/",
        },
        Row {
            case: "a nested mount path and the largest security group list",
            partition: "aws",
            region: "eu-west-1",
            filesystem_id: "fs-00000000000000001",
            security_group_ids: &[
                "sg-0000000000000000a",
                "sg-0000000000000000b",
                "sg-0000000000000000c",
                "sg-0000000000000000d",
                "sg-0000000000000000e",
            ],
            subdirectory: Some("/keep/deep/scope"),
            expected_uri: "fsxl://eu-west-1.fs-00000000000000001/keep/deep/scope/",
        },
        Row {
            case: "the shortest file-system id, in the China partition",
            partition: "aws-cn",
            region: "cn-north-1",
            filesystem_id: "fs-0b52a0f5",
            security_group_ids: &["sg-0b52a0f5"],
            subdirectory: Some("/data"),
            expected_uri: "fsxl://cn-north-1.fs-0b52a0f5/data/",
        },
        Row {
            case: "a file system of the GovCloud partition",
            partition: "aws-us-gov",
            region: "us-gov-west-1",
            filesystem_id: "fs-deadbeefdeadbeef0",
            security_group_ids: &["sg-deadbeef", "sg-deadbeee"],
            subdirectory: Some("/archive/2026"),
            expected_uri: "fsxl://us-gov-west-1.fs-deadbeefdeadbeef0/archive/2026/",
        },
    ];

    let router = service();
    let mut minted: Vec<String> = Vec::new();

    for row in &rows {
        let security_groups =
            security_group_arns(row.partition, row.region, row.security_group_ids);
        let mut request = serde_json::json!({
            "FsxFilesystemArn": filesystem_arn(row.partition, row.region, row.filesystem_id),
            "SecurityGroupArns": security_groups,
            "Tags": [{ "Key": "team", "Value": "storage" }],
        });
        if let Some(subdirectory) = row.subdirectory {
            request["Subdirectory"] = serde_json::json!(subdirectory);
        }

        let created = ok(&router, "CreateLocationFsxLustre", request, row.case).await;
        let arn = string(&created, "LocationArn", row.case);
        assert_location_arn(&arn, row.case);
        assert!(
            !minted.contains(&arn),
            "case {:?}: every create mints a fresh ARN, but {arn:?} was minted before",
            row.case
        );
        minted.push(arn.clone());

        let described = ok(
            &router,
            "DescribeLocationFsxLustre",
            serde_json::json!({ "LocationArn": &arn }),
            row.case,
        )
        .await;
        assert_eq!(
            string(&described, "LocationArn", row.case),
            arn,
            "case {:?}: the describe must report the ARN it was asked about, got {described}",
            row.case
        );
        assert_eq!(
            string(&described, "LocationUri", row.case),
            row.expected_uri,
            "case {:?}: expected the file system and mount path the request named, \
             got {described}",
            row.case
        );
        assert_eq!(
            described["SecurityGroupArns"],
            serde_json::Value::Array(security_groups.clone()),
            "case {:?}: expected the security groups the request named, got {described}",
            row.case
        );
        assert!(
            described["CreationTime"].as_f64().unwrap_or_default() > 0.0,
            "case {:?}: expected the creation time the location was stored with, got {described}",
            row.case
        );

        // The labels the request asked for are state the location holds, reported by the
        // one operation that reports a resource's tags.
        let tags = ok(
            &router,
            "ListTagsForResource",
            serde_json::json!({ "ResourceArn": &arn }),
            row.case,
        )
        .await;
        assert_eq!(
            tags["Tags"],
            serde_json::json!([{ "Key": "team", "Value": "storage" }]),
            "case {:?}: expected the tags the create named, got {tags}",
            row.case
        );
    }

    // Two requests carrying the same file system address two independent locations, each
    // with its own ARN: the first two rows above share nothing, but a repeat of one row
    // must still mint a location of its own.
    let repeated = serde_json::json!({
        "FsxFilesystemArn": filesystem_arn("aws", SIGNED_REGION, "fs-0123456789abcdef0"),
        "SecurityGroupArns": security_group_arns("aws", SIGNED_REGION, &["sg-0123456789abcdef0"]),
    });
    let again = string(
        &ok(
            &router,
            "CreateLocationFsxLustre",
            repeated,
            "the same file system twice",
        )
        .await,
        "LocationArn",
        "the same file system twice",
    );
    assert!(
        !minted.contains(&again),
        "case {:?}: expected a location of its own, but {again:?} was minted before",
        "the same file system twice"
    );
}

/// RULE: a location ARN addresses one location of one kind, so an FSx for Lustre location
/// is reported by the describe of its own kind and by no other, and an ARN this service
/// never minted resolves to nothing — each refused with the one modelled client error.
#[tokio::test]
async fn an_fsx_lustre_location_is_resolved_by_arn_and_by_kind() {
    let router = service();
    let case = "kind separation";

    let never_minted =
        format!("arn:aws:datasync:{SIGNED_REGION}:{ACCOUNT}:location/loc-ffffffffffffffffa");
    invalid_request(
        &router,
        "DescribeLocationFsxLustre",
        serde_json::json!({ "LocationArn": never_minted }),
        &format!("Location {never_minted} is not found."),
        "unknown location",
    )
    .await;

    let fsx_lustre = string(
        &ok(
            &router,
            "CreateLocationFsxLustre",
            serde_json::json!({
                "FsxFilesystemArn": filesystem_arn("aws", SIGNED_REGION, "fs-0abcdef1"),
                "SecurityGroupArns": security_group_arns("aws", SIGNED_REGION, &["sg-0abcdef1"]),
            }),
            case,
        )
        .await,
        "LocationArn",
        case,
    );
    let s3 = string(
        &ok(
            &router,
            "CreateLocationS3",
            serde_json::json!({
                "S3BucketArn": "arn:aws:s3:::other-kind-bucket",
                "S3Config": { "BucketAccessRoleArn": "arn:aws:iam::000000000000:role/datasync" },
            }),
            case,
        )
        .await,
        "LocationArn",
        case,
    );

    invalid_request(
        &router,
        "DescribeLocationFsxLustre",
        serde_json::json!({ "LocationArn": s3 }),
        &format!("Location {s3} is not an Amazon FSx for Lustre location."),
        "an S3 location read as FSx for Lustre",
    )
    .await;
    invalid_request(
        &router,
        "DescribeLocationS3",
        serde_json::json!({ "LocationArn": fsx_lustre }),
        &format!("Location {fsx_lustre} is not an Amazon S3 location."),
        "an FSx for Lustre location read as S3",
    )
    .await;
}

/// RULE: a stored FSx for Lustre location is a transfer endpoint like any other kind, so
/// `CreateTask` resolves it, `ListLocations` lists it under the type that names its
/// storage, and `DeleteLocation` removes it once no task references it.
#[tokio::test]
async fn fsx_lustre_locations_are_endpoints_of_the_location_surface() {
    let router = service();
    let case = "lustre endpoints";

    let location = |filesystem_id: &'static str, subdirectory: &'static str| {
        serde_json::json!({
            "FsxFilesystemArn": filesystem_arn("aws", SIGNED_REGION, filesystem_id),
            "SecurityGroupArns": security_group_arns("aws", SIGNED_REGION, &["sg-0123456789abcdef0"]),
            "Subdirectory": subdirectory,
        })
    };

    let source = string(
        &ok(
            &router,
            "CreateLocationFsxLustre",
            location("fs-aaaa1111", "/keep"),
            case,
        )
        .await,
        "LocationArn",
        case,
    );
    let destination = string(
        &ok(
            &router,
            "CreateLocationFsxLustre",
            location("fs-bbbb2222", "/"),
            case,
        )
        .await,
        "LocationArn",
        case,
    );

    let listed = ok(
        &router,
        "ListLocations",
        serde_json::json!({
            "Filters": [{ "Name": "LocationType", "Values": ["FSX_LUSTRE"], "Operator": "Equals" }]
        }),
        case,
    )
    .await;
    let listed_arns: Vec<&str> = listed["Locations"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["LocationArn"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed_arns,
        vec![source.as_str(), destination.as_str()],
        "case {case:?}: expected both FSx for Lustre locations in creation order, got {listed}"
    );

    let task = string(
        &ok(
            &router,
            "CreateTask",
            serde_json::json!({
                "SourceLocationArn": &source,
                "DestinationLocationArn": &destination,
                "Name": "lustre-to-lustre",
            }),
            case,
        )
        .await,
        "TaskArn",
        case,
    );

    // A location an existing task names as an endpoint cannot be taken out from under it.
    invalid_request(
        &router,
        "DeleteLocation",
        serde_json::json!({ "LocationArn": &source }),
        "is in use.",
        "a location a task references",
    )
    .await;

    ok(
        &router,
        "DeleteTask",
        serde_json::json!({ "TaskArn": task }),
        case,
    )
    .await;
    ok(
        &router,
        "DeleteLocation",
        serde_json::json!({ "LocationArn": &source }),
        case,
    )
    .await;
    invalid_request(
        &router,
        "DescribeLocationFsxLustre",
        serde_json::json!({ "LocationArn": &source }),
        &format!("Location {source} is not found."),
        "a deleted location",
    )
    .await;
}
