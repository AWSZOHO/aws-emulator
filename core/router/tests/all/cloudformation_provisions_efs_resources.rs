// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares `AWS::EFS::FileSystem`, `AWS::EFS::AccessPoint` and
//! `AWS::EFS::MountTarget` really creates each of them in Amazon EFS, and the handles the
//! stack publishes for them are the identifiers that service minted.
//!
//! The rule under test: **a resource of a type this emulator provisions is created in the
//! service that OWNS it, through that service's own public API; the identifier the stack
//! publishes — what `Ref`, the type's identifier attribute and
//! `DescribeStackResource.PhysicalResourceId` return — is the one that service ASSIGNED where
//! it assigns one; every attribute the type's "Return values" section publishes therefore
//! resolves, so every declared `Outputs` entry of a completed stack carries its
//! `OutputValue`; and a create that service REFUSES fails the resource with that refusal
//! rather than being reported as a resource nothing created.** For the three Amazon EFS types
//! those identifiers are the `fs-`, `fsap-` and `fsmt-` ids their creates mint: every member
//! of that service's API naming one is constrained to that form
//! (`FileSystemId` is
//! `^(arn:aws[-a-z]*:elasticfilesystem:[0-9a-z-:]+:file-system/fs-[0-9a-f]{8,40}|fs-[0-9a-f]{8,40})$`),
//! and none of the three types declares a name a rule could compute an identifier from.
//!
//! Three crates have to agree for that to hold — CloudFormation makes the calls, Amazon EFS
//! serves them, and Amazon EC2 owns the VPC, the subnet and the security group a mount target
//! is placed in — so the suite lives beside the router: a crate-local test can only ever see
//! one side of it.
//!
//! The rows differ along what the rule generalises over: how many of the three types one
//! stack declares, whether the template is written in JSON or YAML, whether the file system is
//! encrypted and which throughput mode it asks for, whether the mount target's address is
//! declared or left to Amazon EFS, and the Region the stack is deployed in. The refusal half
//! is two rows of the same rule: a throughput mode stated without the provisioned amount it
//! requires, and a second mount target in an Availability Zone the file system already has one
//! in — which CloudFormation reports on the resource as the provider's quoted refusal under the
//! `AlreadyExists` handler class.
//!
//! The same rule reaches the properties of a file system that are CALLS OF THEIR OWN, which is
//! what the last two suites here cover:
//!
//! * a declared `LifecyclePolicies` is applied in Amazon EFS, so that service's own
//!   `DescribeLifecycleConfiguration` — taken on the handle the stack published — reports the
//!   declared policies in the order the template declares them, and once the stack is deleted
//!   that read is refused `FileSystemNotFound` because the file system is gone from the service
//!   that owned it. The rows vary how many policies the configuration holds (none through the
//!   modelled maximum), which transition each one names, the order they arrive in, the
//!   throughput mode the file system asks for, the template language and the Region.
//! * a declared `FileSystemPolicy` is applied through that service's own write, so the POLICY
//!   LOCKOUT SAFETY CHECK applies to it: a document whose explicit `Deny` would leave the
//!   caller unable to make a future `PutFileSystemPolicy` request on the file system fails the
//!   resource with that refusal under the class a refused REQUEST falls in, and the stack rolls
//!   back leaving no file system the template named behind — while a `Deny` that does not reach
//!   that action, and the same locking document declared with
//!   `BypassPolicyLockoutSafetyCheck`, both deploy and are read back by
//!   `DescribeFileSystemPolicy` — each statement carrying the file system's OWN ARN as its
//!   `Resource`, that being what a statement naming no resource of its own is scoped to by the
//!   service the document is attached in. Those rows vary which action the `Deny` reaches and
//!   whether the declaration asks for the check to be bypassed.
//!
//! No expected value is read out of the answer being checked: each is either what the row's own
//! template declares, or what the OWNING service reports for the resource. The minted ids are
//! never written down — what is asserted about one is its FORM, that Amazon EFS resolves it,
//! and that it is not the `<stack>-<logical id>-<suffix>` name CloudFormation computes for a
//! resource whose own service names it.
//!
//! The awsQuery form encoder and the XML element readers are this test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{element, elements, members_of, opt_element, outputs_of};

/// How long one poll waits before the next, and how many are made.
///
/// A stack's own status transitions and the `creating` -> `available` transition Amazon EFS
/// owes each resource are due on their clocks, so the suite waits for the CONDITION rather
/// than for a span, with a deadline generous enough for a loaded host.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 1_200;

/// Amazon EFS's signing name, which is what routes a request to it (that model's `sigv4Name`
/// and `awsService.endpointPrefix`).
const EFS_SIGNING_NAME: &str = "elasticfilesystem";

/// The URI prefix every operation of that service is bound under: its API version.
const EFS_PREFIX: &str = "/2015-02-01";

/// The sentence Amazon EFS refuses a mount target in an Availability Zone the file system
/// already has one in with — "there can be only one mount target per Availability Zone" —
/// which is what CloudFormation quotes on the failed resource.
const ZONE_CONFLICT: &str = "mount target already exists in this AZ";

/// The `HandlerErrorCode` class that refusal is reported under: a mount target ALREADY EXISTS
/// in the zone the declaration asks for one in.
const ALREADY_EXISTS: &str = "AlreadyExists";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly
/// as `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other
/// suite here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_efs_magnolioapiservice_v20150201::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which
/// is what routes the request and what each handler reads its Region from.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&super::query_wire::form_encode(key));
        body.push('=');
        body.push_str(&super::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Call one Amazon EFS operation over the `restJson1` binding its model declares, signed for
/// `region`.
async fn efs(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://{EFS_SIGNING_NAME}.{region}.amazonaws.com{path}"
        ))
        .header("host", format!("{EFS_SIGNING_NAME}.{region}.amazonaws.com"))
        .header("authorization", authorization(EFS_SIGNING_NAME, region));
    let payload = match &body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Bytes::from(serde_json::to_vec(value).expect("a serializable body"))
        }
        None => Bytes::new(),
    };
    let request = builder.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, answered)
}

/// Wait for `stack` to report `wanted`, looking again until it does or the deadline passes. A
/// stack that reaches another TERMINAL status fails the suite at once, quoting the answer: the
/// reason a resource failed is in it.
async fn wait_for_stack_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    wanted: &str,
) -> String {
    let mut body = String::new();
    for _ in 0..POLLS {
        let (status, reported) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks {stack:?}: expected HTTP 200, got {status} with body {reported}"
        );
        body = reported;
        let reached = opt_element(&body, "StackStatus").unwrap_or_default();
        if reached == wanted {
            return body;
        }
        assert!(
            reached.ends_with("_IN_PROGRESS"),
            "stack {stack:?}: expected {wanted:?}, got {reached:?} with answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("stack {stack:?} never reached {wanted:?}; last answer was {body}");
}

/// Wait for `stack` to reach any TERMINAL status, which is what a deployment that fails ends
/// in, and answer that status with the answer it was read from.
async fn wait_for_terminal_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> (String, String) {
    let mut body = String::new();
    for _ in 0..POLLS {
        let (status, reported) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks {stack:?}: expected HTTP 200, got {status} with body {reported}"
        );
        body = reported;
        let reached = opt_element(&body, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") && !reached.is_empty() {
            return (reached, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("stack {stack:?} never reached a terminal status; last answer was {body}");
}

/// Wait until `stack` is gone, which is what a `DeleteStack` owes.
async fn wait_until_stack_is_gone(router: &MultiServiceRouter, region: &str, stack: &str) {
    let mut body = String::new();
    for _ in 0..POLLS {
        let (status, reported) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        if status == 400 {
            return;
        }
        body = reported;
        let reached = opt_element(&body, "StackStatus").unwrap_or_default();
        assert_ne!(
            reached, "DELETE_FAILED",
            "stack {stack:?}: expected its deletion to go through, got {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("stack {stack:?} was never deleted; last answer was {body}");
}

/// One output of a `DescribeStacks` answer, or a panic naming the case and what was there —
/// which is what a missing `OutputValue` reads as, since the map is built from the pairs that
/// carry both members.
fn output(outputs: &BTreeMap<String, String>, key: &str, case: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an output {key:?}, got {outputs:?}"))
}

/// The physical resource id `DescribeStackResource` reports for `logical_id`.
async fn physical_resource_id(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "DescribeStackResource",
        &[("StackName", stack), ("LogicalResourceId", logical_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResource {logical_id:?}: expected HTTP 200, got {status} with body {body}"
    );
    element(&body, "PhysicalResourceId")
}

/// The physical resource id the stack reports for each of its resources, as
/// `DescribeStackResources` answers them.
async fn physical_resource_ids(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> BTreeMap<String, String> {
    let (status, body) = cloudformation(
        router,
        region,
        "DescribeStackResources",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResources {stack:?}: expected HTTP 200, got {status} with body {body}"
    );
    super::query_wire::physical_ids_of(&body)
}

/// Whether `id` has the shape of an identifier Amazon EFS mints: the type's own prefix, then
/// 8 to 40 lowercase hexadecimal digits — the form every member of that service's API naming
/// one of its resources is constrained to.
fn is_minted_id(prefix: &str, id: &str) -> bool {
    let Some(digits) = id.strip_prefix(prefix) else {
        return false;
    };
    (8..=40).contains(&digits.chars().count())
        && digits
            .chars()
            .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit))
}

/// The one file system Amazon EFS reports for `file_system_id`, through its own read.
async fn described_file_system(
    router: &MultiServiceRouter,
    region: &str,
    file_system_id: &str,
    case: &str,
) -> Value {
    let (status, answered) = efs(
        router,
        region,
        "GET",
        &format!("{EFS_PREFIX}/file-systems?FileSystemId={file_system_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeFileSystems on the id the stack \
         published ({file_system_id}), got {status} with body {answered}"
    );
    answered["FileSystems"][0].clone()
}

/// The access points Amazon EFS reports for `access_point_id`.
async fn described_access_point(
    router: &MultiServiceRouter,
    region: &str,
    access_point_id: &str,
    case: &str,
) -> Value {
    let (status, answered) = efs(
        router,
        region,
        "GET",
        &format!("{EFS_PREFIX}/access-points?AccessPointId={access_point_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAccessPoints on the id the stack \
         published ({access_point_id}), got {status} with body {answered}"
    );
    answered["AccessPoints"][0].clone()
}

/// The mount targets Amazon EFS reports for the file system `file_system_id`.
async fn described_mount_targets(
    router: &MultiServiceRouter,
    region: &str,
    file_system_id: &str,
    case: &str,
) -> Vec<Value> {
    let (status, answered) = efs(
        router,
        region,
        "GET",
        &format!("{EFS_PREFIX}/mount-targets?FileSystemId={file_system_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeMountTargets, got {status} with body \
         {answered}"
    );
    answered["MountTargets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Every file system the account holds in `region`, which is what says a refused create left
/// nothing behind.
async fn all_file_systems(router: &MultiServiceRouter, region: &str) -> Vec<Value> {
    let (status, answered) =
        efs(router, region, "GET", &format!("{EFS_PREFIX}/file-systems"), None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeFileSystems, got {status} with body {answered}"
    );
    answered["FileSystems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `ResourceStatusReason` of the event `logical_id` reached `reported` in, looked for
/// again until the stack has recorded it or the polls run out.
async fn failure_reason(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
    reported: &str,
) -> String {
    for _ in 0..POLLS {
        let (status, body) =
            cloudformation(router, region, "DescribeStackEvents", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "DescribeStackEvents {stack:?}: expected HTTP 200, got {status} with body {body}"
        );
        let found = members_of(&body).into_iter().find_map(|member| {
            let named = elements(member, "LogicalResourceId")
                .into_iter()
                .next()
                .is_some_and(|named| named == logical_id);
            let at = elements(member, "ResourceStatus")
                .into_iter()
                .next()
                .is_some_and(|status| status == reported);
            (named && at)
                .then(|| elements(member, "ResourceStatusReason").into_iter().next())
                .flatten()
                .filter(|reason| !reason.is_empty())
        });
        if let Some(reason) = found {
            return reason;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("stack {stack:?}: {logical_id} recorded no {reported} reason");
}

/// Every `ResourceStatusReason` the stack recorded for an event of `logical_id` at
/// `reported`, which is what says a refused resource is reported ONCE.
async fn failure_reasons(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
    reported: &str,
) -> Vec<String> {
    let (status, body) =
        cloudformation(router, region, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "DescribeStackEvents {stack:?}: expected HTTP 200, got {status} with body {body}"
    );
    members_of(&body)
        .into_iter()
        .filter(|member| {
            elements(member, "LogicalResourceId")
                .into_iter()
                .next()
                .is_some_and(|named| named == logical_id)
                && elements(member, "ResourceStatus")
                    .into_iter()
                    .next()
                    .is_some_and(|status| status == reported)
        })
        .filter_map(|member| elements(member, "ResourceStatusReason").into_iter().next())
        .collect()
}

/// The provider exception a `ResourceStatusReason` quotes, and the `HandlerErrorCode` class it
/// reports beside it — the one envelope CloudFormation reports a resource provider's answer in.
fn quoted_and_class(case: &str, reason: &str) -> (String, String) {
    const OPENS: &str = "Resource handler returned message: \"";
    const TOKEN: &str = "\" (RequestToken: ";
    const CLASS: &str = "HandlerErrorCode: ";
    let rest = reason.strip_prefix(OPENS).unwrap_or_else(|| {
        panic!("case {case:?}: expected the reason to open with {OPENS:?}, got {reason:?}")
    });
    let (quoted, tail) = rest.split_once(TOKEN).unwrap_or_else(|| {
        panic!("case {case:?}: expected a quoted exception and a RequestToken, got {reason:?}")
    });
    let class = tail
        .split_once(CLASS)
        .and_then(|(_, class)| class.strip_suffix(')'))
        .unwrap_or_else(|| panic!("case {case:?}: expected a HandlerErrorCode, got {reason:?}"));
    (quoted.to_string(), class.to_string())
}

/// What the rule says Amazon EFS must hold for one row's estate.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is the Region the estate is created in.
    region: &'static str,
    /// The stack name the row deploys under.
    stack: &'static str,
    /// The template body, in the language the row writes it in.
    template: &'static str,
    /// What the file system's declaration states, as Amazon EFS reports it back.
    encrypted: bool,
    performance_mode: &'static str,
    throughput_mode: &'static str,
    /// The `Name` tag the declaration's own tag property states, which is what that service
    /// reports as the file system's `Name`.
    name_tag: &'static str,
    /// Whether the row declares an access point and a mount target beside the file system.
    declares_access_point: bool,
    declares_mount_target: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a file system alone, encrypted and bursting, in JSON",
        region: "us-east-1",
        stack: "efs-file-system-stack",
        template: r#"{
          "AWSTemplateFormatVersion": "2010-09-09",
          "Resources": {
            "Fs": {
              "Type": "AWS::EFS::FileSystem",
              "Properties": {
                "Encrypted": true,
                "PerformanceMode": "generalPurpose",
                "ThroughputMode": "bursting",
                "FileSystemTags": [{"Key": "Name", "Value": "shared-state"}]
              }
            }
          },
          "Outputs": {
            "FsRef": {"Value": {"Ref": "Fs"}},
            "FsId": {"Value": {"Fn::GetAtt": ["Fs", "FileSystemId"]}},
            "FsArn": {"Value": {"Fn::GetAtt": ["Fs", "Arn"]}}
          }
        }"#,
        encrypted: true,
        performance_mode: "generalPurpose",
        throughput_mode: "bursting",
        name_tag: "shared-state",
        declares_access_point: false,
        declares_mount_target: false,
    },
    Row {
        case: "the whole estate — a VPC, a subnet, a security group, an unencrypted \
               provisioned file system, an access point and a mount target — in YAML",
        region: "eu-west-1",
        stack: "efs-estate-stack",
        template: concat!(
            "Resources:\n",
            "  Vpc:\n",
            "    Type: AWS::EC2::VPC\n",
            "    Properties:\n",
            "      CidrBlock: 10.40.0.0/16\n",
            "  Subnet:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "      CidrBlock: 10.40.1.0/24\n",
            "      AvailabilityZone: eu-west-1a\n",
            "  Sg:\n",
            "    Type: AWS::EC2::SecurityGroup\n",
            "    Properties:\n",
            "      GroupDescription: the group the mount target answers in\n",
            "      VpcId: !Ref Vpc\n",
            "  Fs:\n",
            "    Type: AWS::EFS::FileSystem\n",
            "    Properties:\n",
            "      Encrypted: false\n",
            "      PerformanceMode: generalPurpose\n",
            "      ThroughputMode: provisioned\n",
            "      ProvisionedThroughputInMibps: 64\n",
            "      FileSystemTags:\n",
            "        - Key: Name\n",
            "          Value: app-state\n",
            "  Ap:\n",
            "    Type: AWS::EFS::AccessPoint\n",
            "    Properties:\n",
            "      FileSystemId: !Ref Fs\n",
            "      PosixUser:\n",
            "        Uid: \"1001\"\n",
            "        Gid: \"1001\"\n",
            "      RootDirectory:\n",
            "        Path: /app\n",
            "        CreationInfo:\n",
            "          OwnerUid: \"1001\"\n",
            "          OwnerGid: \"1001\"\n",
            "          Permissions: \"0755\"\n",
            "      AccessPointTags:\n",
            "        - Key: Name\n",
            "          Value: app-access\n",
            "  Mt:\n",
            "    Type: AWS::EFS::MountTarget\n",
            "    Properties:\n",
            "      FileSystemId: !Ref Fs\n",
            "      SubnetId: !Ref Subnet\n",
            "      SecurityGroups:\n",
            "        - !Ref Sg\n",
            "Outputs:\n",
            "  FsRef:\n",
            "    Value: !Ref Fs\n",
            "  FsId:\n",
            "    Value: !GetAtt Fs.FileSystemId\n",
            "  FsArn:\n",
            "    Value: !GetAtt Fs.Arn\n",
            "  ApRef:\n",
            "    Value: !Ref Ap\n",
            "  ApId:\n",
            "    Value: !GetAtt Ap.AccessPointId\n",
            "  ApArn:\n",
            "    Value: !GetAtt Ap.Arn\n",
            "  MtRef:\n",
            "    Value: !Ref Mt\n",
            "  MtId:\n",
            "    Value: !GetAtt Mt.Id\n",
            "  MtIp:\n",
            "    Value: !GetAtt Mt.IpAddress\n",
        ),
        encrypted: false,
        performance_mode: "generalPurpose",
        throughput_mode: "provisioned",
        name_tag: "app-state",
        declares_access_point: true,
        declares_mount_target: true,
    },
];

/// Every row: each EFS resource the template declares is created in Amazon EFS, the handle the
/// stack publishes for it is the identifier that service minted, every declared output carries
/// its value, and deleting the stack releases the resources there.
#[tokio::test]
async fn a_stack_provisions_the_efs_estate_its_template_declares() {
    let router = build_router();

    for row in ROWS {
        let case = row.case;
        let region = row.region;
        let stack = row.stack;

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", row.template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let described = wait_for_stack_status(&router, region, stack, "CREATE_COMPLETE").await;
        let outputs = outputs_of(&described);

        // Every declared output is reported WITH its value: an entry carrying a key and no
        // value is what a client reading `o['OutputValue']` breaks on.
        let declared_outputs: &[&str] = if row.declares_mount_target {
            &[
                "FsRef", "FsId", "FsArn", "ApRef", "ApId", "ApArn", "MtRef", "MtId", "MtIp",
            ]
        } else {
            &["FsRef", "FsId", "FsArn"]
        };
        for key in declared_outputs {
            let value = output(&outputs, key, case);
            assert!(
                !value.is_empty(),
                "case {case:?}: expected the output {key:?} to carry a value, got {value:?}"
            );
        }

        // THE FILE SYSTEM: the published handle is the `fs-` id Amazon EFS minted — not the
        // `<stack>-<logical id>-<suffix>` name CloudFormation computes for a resource whose own
        // service does not name it — and it is the same handle `Ref`, the type's identifier
        // attribute and the per-resource read all report.
        let file_system_id = output(&outputs, "FsRef", case);
        assert!(
            is_minted_id("fs-", &file_system_id),
            "case {case:?}: expected the file system's Ref to be the fs- id Amazon EFS minted, \
             got {file_system_id:?}"
        );
        assert!(
            !file_system_id.contains(stack),
            "case {case:?}: expected the published handle to be the minted id rather than a \
             name built from the stack, got {file_system_id:?}"
        );
        assert_eq!(
            output(&outputs, "FsId", case),
            file_system_id,
            "case {case:?}: expected Ref and FileSystemId to be the one handle"
        );
        assert_eq!(
            physical_resource_id(&router, region, stack, "Fs").await,
            file_system_id,
            "case {case:?}: expected the physical resource id to be the minted id"
        );

        // Amazon EFS itself resolves that handle, and reports the declaration back.
        let reported = described_file_system(&router, region, &file_system_id, case).await;
        for (member, expected) in [
            ("FileSystemId", json!(file_system_id.clone())),
            ("Encrypted", json!(row.encrypted)),
            ("PerformanceMode", json!(row.performance_mode)),
            ("ThroughputMode", json!(row.throughput_mode)),
            ("Name", json!(row.name_tag)),
            ("LifeCycleState", json!("available")),
        ] {
            assert_eq!(
                reported[member], expected,
                "case {case:?}: expected the file system's {member} to be {expected}, got {:?}",
                reported[member]
            );
        }
        assert_eq!(
            output(&outputs, "FsArn", case),
            reported["FileSystemArn"].as_str().unwrap_or_default(),
            "case {case:?}: expected the Arn output to be the ARN Amazon EFS reports, got {:?}",
            reported["FileSystemArn"]
        );

        // THE ACCESS POINT, where the row declares one: the same rule one resource along.
        if row.declares_access_point {
            let access_point_id = output(&outputs, "ApRef", case);
            assert!(
                is_minted_id("fsap-", &access_point_id),
                "case {case:?}: expected the access point's Ref to be the fsap- id Amazon EFS \
                 minted, got {access_point_id:?}"
            );
            assert_eq!(
                output(&outputs, "ApId", case),
                access_point_id,
                "case {case:?}: expected Ref and AccessPointId to be the one handle"
            );
            let reported =
                described_access_point(&router, region, &access_point_id, case).await;
            assert_eq!(
                reported["FileSystemId"],
                json!(file_system_id.clone()),
                "case {case:?}: expected the access point to be on the declared file system, \
                 got {:?}",
                reported["FileSystemId"]
            );
            assert_eq!(
                reported["RootDirectory"]["Path"],
                json!("/app"),
                "case {case:?}: expected the declared root directory, got {:?}",
                reported["RootDirectory"]
            );
            // The POSIX identifiers the type publishes as STRINGS reach Amazon EFS as the
            // numbers its own model types them as, at every depth the declaration nests them.
            // The declaration names no secondary group, and this type's provider builds the
            // create's group collection out of that list property, so the access point is
            // created holding the EMPTY list — the rule the suite below spans.
            assert_eq!(
                reported["PosixUser"],
                json!({"Uid": 1001, "Gid": 1001, "SecondaryGids": []}),
                "case {case:?}: expected the declared POSIX user as the numbers that service \
                 types them as, got {:?}",
                reported["PosixUser"]
            );
            assert_eq!(
                reported["RootDirectory"]["CreationInfo"],
                json!({"OwnerUid": 1001, "OwnerGid": 1001, "Permissions": "0755"}),
                "case {case:?}: expected the declared creation info, got {:?}",
                reported["RootDirectory"]["CreationInfo"]
            );
            assert_eq!(
                output(&outputs, "ApArn", case),
                reported["AccessPointArn"].as_str().unwrap_or_default(),
                "case {case:?}: expected the Arn output to be the ARN Amazon EFS reports, got \
                 {:?}",
                reported["AccessPointArn"]
            );
        }

        // THE MOUNT TARGET: its id is the `fsmt-` one that service minted, and the address the
        // stack publishes is the one Amazon EFS chose inside the declared subnet.
        if row.declares_mount_target {
            let mount_target_id = output(&outputs, "MtRef", case);
            assert!(
                is_minted_id("fsmt-", &mount_target_id),
                "case {case:?}: expected the mount target's Ref to be the fsmt- id Amazon EFS \
                 minted, got {mount_target_id:?}"
            );
            assert_eq!(
                output(&outputs, "MtId", case),
                mount_target_id,
                "case {case:?}: expected Ref and Id to be the one handle"
            );
            let reported = described_mount_targets(&router, region, &file_system_id, case).await;
            assert_eq!(
                reported.len(),
                1,
                "case {case:?}: expected the one declared mount target, got {reported:?}"
            );
            assert_eq!(
                reported[0]["MountTargetId"],
                json!(mount_target_id.clone()),
                "case {case:?}: expected the minted id, got {:?}",
                reported[0]["MountTargetId"]
            );
            assert_eq!(
                output(&outputs, "MtIp", case),
                reported[0]["IpAddress"].as_str().unwrap_or_default(),
                "case {case:?}: expected the IpAddress output to be the address Amazon EFS \
                 assigned, got {:?}",
                reported[0]["IpAddress"]
            );
        }

        // Deleting the stack releases the estate in Amazon EFS: the handle it published no
        // longer resolves there.
        let (status, body) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        wait_until_stack_is_gone(&router, region, stack).await;
        let (status, answered) = efs(
            &router,
            region,
            "GET",
            &format!("{EFS_PREFIX}/file-systems?FileSystemId={file_system_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, answered["ErrorCode"].as_str()),
            (404, Some("FileSystemNotFound")),
            "case {case:?}: expected Amazon EFS to hold no file system once the stack is \
             deleted, got {status} with body {answered}"
        );
    }
}

/// A declaration Amazon EFS REFUSES fails the resource with that service's own sentence, and
/// nothing is left behind: `ThroughputMode: provisioned` without the amount that mode requires
/// is a request that service will not carry out.
#[tokio::test]
async fn a_declaration_amazon_efs_refuses_leaves_no_file_system_behind() {
    let router = build_router();
    let region = "us-west-2";
    let stack = "efs-provisioned-throughput-missing";
    let case = "a provisioned throughput mode with no amount";
    let template = r#"{
      "Resources": {
        "Fs": {
          "Type": "AWS::EFS::FileSystem",
          "Properties": {"Encrypted": true, "ThroughputMode": "provisioned"}
        }
      },
      "Outputs": {"FsRef": {"Value": {"Ref": "Fs"}}}
    }"#;

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let (reached, body) = wait_for_terminal_status(&router, region, stack).await;
    assert_eq!(
        reached, "ROLLBACK_COMPLETE",
        "case {case:?}: expected the refused create to roll the stack back, got {reached:?} \
         with answer {body}"
    );
    let reason = failure_reason(&router, region, stack, "Fs", "CREATE_FAILED").await;
    let (quoted, class) = quoted_and_class(case, &reason);
    // What the provider reports is the exception its own SDK raised: that service's sentence,
    // then the SDK's diagnostic of the refused call. The ids and the attempt count inside the
    // diagnostic are the call's own, so only the fixed parts are asserted.
    let sentence = "Provisioned throughput must be set for file systems that use provisioned \
                    throughput mode.";
    assert!(
        quoted.starts_with(sentence),
        "case {case:?}: expected the quoted refusal to open with Amazon EFS's own sentence for \
         that mode, got {quoted:?}"
    );
    assert!(
        quoted.contains("(Service: Efs, Status Code: 400, Request ID: ")
            && quoted.contains("(SDK Attempt Count: "),
        "case {case:?}: expected that service's SDK diagnostic after the sentence, got \
         {quoted:?}"
    );
    assert_eq!(
        class, "InvalidRequest",
        "case {case:?}: expected the class a refused REQUEST falls in, got {class:?}"
    );
    let held = all_file_systems(&router, region).await;
    assert!(
        held.is_empty(),
        "case {case:?}: expected a refused create to leave no file system behind, got {held:?}"
    );
}

/// A second mount target in an Availability Zone the file system already has one in fails the
/// stack: Amazon EFS refuses the create, and CloudFormation reports that refusal on the
/// resource under the class a resource that ALREADY EXISTS falls in — with only the first
/// mount target left in that service.
#[tokio::test]
async fn a_second_mount_target_in_one_zone_fails_the_stack() {
    let router = build_router();
    let region = "us-east-2";
    let stack = "efs-two-mount-targets-one-zone";
    let case = "two subnets of one Availability Zone";
    let template = concat!(
        "Resources:\n",
        "  Vpc:\n",
        "    Type: AWS::EC2::VPC\n",
        "    Properties:\n",
        "      CidrBlock: 10.60.0.0/16\n",
        "  SubnetOne:\n",
        "    Type: AWS::EC2::Subnet\n",
        "    Properties:\n",
        "      VpcId: !Ref Vpc\n",
        "      CidrBlock: 10.60.1.0/24\n",
        "      AvailabilityZone: us-east-2a\n",
        "  SubnetTwo:\n",
        "    Type: AWS::EC2::Subnet\n",
        "    Properties:\n",
        "      VpcId: !Ref Vpc\n",
        "      CidrBlock: 10.60.2.0/24\n",
        "      AvailabilityZone: us-east-2a\n",
        "  Fs:\n",
        "    Type: AWS::EFS::FileSystem\n",
        "    Properties:\n",
        "      Encrypted: true\n",
        "  MtOne:\n",
        "    Type: AWS::EFS::MountTarget\n",
        "    Properties:\n",
        "      FileSystemId: !Ref Fs\n",
        "      SubnetId: !Ref SubnetOne\n",
        "  MtTwo:\n",
        "    DependsOn: MtOne\n",
        "    Type: AWS::EFS::MountTarget\n",
        "    Properties:\n",
        "      FileSystemId: !Ref Fs\n",
        "      SubnetId: !Ref SubnetTwo\n",
        "Outputs:\n",
        "  FsRef:\n",
        "    Value: !Ref Fs\n",
    );

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", template),
            ("DisableRollback", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let (reached, body) = wait_for_terminal_status(&router, region, stack).await;
    assert_eq!(
        reached, "CREATE_FAILED",
        "case {case:?}: expected the stack to end CREATE_FAILED, got {reached:?} with answer \
         {body}"
    );

    // The refusal is reported on the resource that asked for it, in the one envelope
    // CloudFormation reports a provider's answer in: Amazon EFS's own sentence, and the class
    // that says the mount target already exists where the declaration asks for one.
    let reason = failure_reason(&router, region, stack, "MtTwo", "CREATE_FAILED").await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert_eq!(
        (quoted.as_str(), class.as_str()),
        (ZONE_CONFLICT, ALREADY_EXISTS),
        "case {case:?}: expected the zone refusal under the already-exists class, got {reason:?}"
    );
    // Reported ONCE: a resource whose create one service refused failed once, however many
    // passes the deployment took to reach it.
    let rows = failure_reasons(&router, region, stack, "MtTwo", "CREATE_FAILED").await;
    assert_eq!(
        rows.len(),
        1,
        "case {case:?}: expected one CREATE_FAILED row for MtTwo, got {rows:?}"
    );

    // And Amazon EFS holds the FIRST mount target and no second one: the refused create
    // stored nothing. The file system is read from that service's own inventory, which is
    // where the estate this stack deployed really lives.
    let held = all_file_systems(&router, region).await;
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: expected the one file system the stack created, got {held:?}"
    );
    let file_system_id = held[0]["FileSystemId"].as_str().unwrap_or_default().to_string();
    // A create that failed is not a create that did nothing: the stack whose failed state the
    // caller asked to keep goes on reporting every resource it created, each under the
    // identifier its owning service minted — including the ones created before the pass that
    // failed.
    let reported = physical_resource_ids(&router, region, stack).await;
    for (logical_id, prefix) in [("Fs", "fs-"), ("MtOne", "fsmt-")] {
        let id = reported.get(logical_id).cloned().unwrap_or_default();
        assert!(
            is_minted_id(prefix, &id),
            "case {case:?}: expected the failed stack to report {logical_id} under the id \
             Amazon EFS minted, got {reported:?}"
        );
    }
    assert_eq!(
        reported.get("Fs").cloned().unwrap_or_default(),
        file_system_id,
        "case {case:?}: expected the reported file system to be the one Amazon EFS holds, got \
         {reported:?}"
    );
    let mount_targets = described_mount_targets(&router, region, &file_system_id, case).await;
    assert_eq!(
        mount_targets.len(),
        1,
        "case {case:?}: expected the one mount target that was accepted, got {mount_targets:?}"
    );
    assert_eq!(
        mount_targets[0]["MountTargetId"],
        json!(reported.get("MtOne").cloned().unwrap_or_default()),
        "case {case:?}: expected the mount target the stack created first, got {:?}",
        mount_targets[0]["MountTargetId"]
    );
    assert_eq!(
        mount_targets[0]["AvailabilityZoneName"],
        json!("us-east-2a"),
        "case {case:?}: expected the accepted mount target to be in the zone both subnets \
         declare, got {:?}",
        mount_targets[0]["AvailabilityZoneName"]
    );
}

// ---------------------------------------------------------------------------
// The properties of a file system that are calls of their own: its lifecycle
// configuration, and its own resource policy.
// ---------------------------------------------------------------------------

/// The `HandlerErrorCode` class a refusal of the REQUEST a declaration asked for falls in — a
/// value of the CloudFormation model's own `HandlerErrorCode` enum.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The sentence Amazon EFS refuses a file-system policy that would leave the caller unable to
/// make a future `PutFileSystemPolicy` request on the file system with — the POLICY LOCKOUT
/// SAFETY CHECK's own fixed wording, which names the member that bypasses the check and
/// interpolates nothing from the request.
const POLICY_LOCKOUT: &str = "This policy would prevent future FileSystemPolicy updates. \
                              Retry the request with the BypassPolicyLockoutSafetyCheck \
                              parameter to apply this policy.";

/// The policy language version a resource policy states, which is the one every row declares.
const POLICY_VERSION: &str = "2012-10-17";

/// The action that REPLACES a file system's own policy — that service's ARN namespace and the
/// operation's name, which is how every AWS API action is named. A `Deny` reaching it is what
/// the lockout safety check refuses.
const POLICY_MANAGEMENT_ACTION: &str = "elasticfilesystem:PutFileSystemPolicy";

/// One lifecycle row: what the template declares, and therefore what Amazon EFS must report.
struct LifecycleRow {
    case: &'static str,
    /// The Region the row deploys in, and the template language it is written in.
    region: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The configuration the template declares, in the order it declares it — which is what
    /// `DescribeLifecycleConfiguration` has to report.
    declared: Value,
}

/// The rows of the lifecycle rule, differing along what it generalises over: how many
/// policies the configuration holds (none, one, two and the modelled maximum of three), which
/// transition each one names, the order they arrive in, the throughput mode the file system
/// asks for (the Archive storage class needs the elastic one), the template language and the
/// Region.
fn lifecycle_rows() -> Vec<LifecycleRow> {
    vec![
        LifecycleRow {
            case: "an IA transition then a return to primary storage, in JSON",
            region: "us-east-1",
            stack: "efs-lifecycle-ia-then-primary",
            template: r#"{
              "AWSTemplateFormatVersion": "2010-09-09",
              "Resources": {
                "Fs": {
                  "Type": "AWS::EFS::FileSystem",
                  "Properties": {
                    "Encrypted": true,
                    "LifecyclePolicies": [
                      {"TransitionToIA": "AFTER_30_DAYS"},
                      {"TransitionToPrimaryStorageClass": "AFTER_1_ACCESS"}
                    ]
                  }
                }
              },
              "Outputs": {"FsRef": {"Value": {"Ref": "Fs"}}}
            }"#,
            declared: json!([
                {"TransitionToIA": "AFTER_30_DAYS"},
                {"TransitionToPrimaryStorageClass": "AFTER_1_ACCESS"},
            ]),
        },
        LifecycleRow {
            case: "one IA transition, in YAML",
            region: "us-west-2",
            stack: "efs-lifecycle-one-transition",
            template: concat!(
                "Resources:\n",
                "  Fs:\n",
                "    Type: AWS::EFS::FileSystem\n",
                "    Properties:\n",
                "      LifecyclePolicies:\n",
                "        - TransitionToIA: AFTER_7_DAYS\n",
                "Outputs:\n",
                "  FsRef:\n",
                "    Value: !Ref Fs\n",
            ),
            declared: json!([{"TransitionToIA": "AFTER_7_DAYS"}]),
        },
        LifecycleRow {
            case: "all three transitions on an elastic file system, in YAML",
            region: "eu-central-1",
            stack: "efs-lifecycle-all-three",
            template: concat!(
                "Resources:\n",
                "  Fs:\n",
                "    Type: AWS::EFS::FileSystem\n",
                "    Properties:\n",
                "      ThroughputMode: elastic\n",
                "      LifecyclePolicies:\n",
                "        - TransitionToIA: AFTER_1_DAY\n",
                "        - TransitionToArchive: AFTER_90_DAYS\n",
                "        - TransitionToPrimaryStorageClass: AFTER_1_ACCESS\n",
                "Outputs:\n",
                "  FsRef:\n",
                "    Value: !Ref Fs\n",
            ),
            declared: json!([
                {"TransitionToIA": "AFTER_1_DAY"},
                {"TransitionToArchive": "AFTER_90_DAYS"},
                {"TransitionToPrimaryStorageClass": "AFTER_1_ACCESS"},
            ]),
        },
        LifecycleRow {
            case: "lifecycle management disabled by an empty array, in JSON",
            region: "ap-southeast-2",
            stack: "efs-lifecycle-disabled",
            template: r#"{
              "Resources": {
                "Fs": {
                  "Type": "AWS::EFS::FileSystem",
                  "Properties": {"Encrypted": true, "LifecyclePolicies": []}
                }
              },
              "Outputs": {"FsRef": {"Value": {"Ref": "Fs"}}}
            }"#,
            declared: json!([]),
        },
    ]
}

/// Amazon EFS's own report of the lifecycle configuration of `file_system_id`:
/// `GET /2015-02-01/file-systems/{FileSystemId}/lifecycle-configuration`.
async fn lifecycle_configuration(
    router: &MultiServiceRouter,
    region: &str,
    file_system_id: &str,
) -> (u16, Value) {
    efs(
        router,
        region,
        "GET",
        &format!("{EFS_PREFIX}/file-systems/{file_system_id}/lifecycle-configuration"),
        None,
    )
    .await
}

/// A declared `LifecyclePolicies` is applied in Amazon EFS, on the file system the stack
/// really created: that service's own read — taken on the handle the stack published — reports
/// the declared policies in the order the template declares them, and once the stack is
/// deleted the same read is refused `FileSystemNotFound`, because the file system is gone from
/// the service that owned it.
#[tokio::test]
async fn a_declared_lifecycle_configuration_is_applied_in_amazon_efs() {
    let router = build_router();

    for row in lifecycle_rows() {
        let case = row.case;
        let region = row.region;
        let stack = row.stack;

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", row.template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let described = wait_for_stack_status(&router, region, stack, "CREATE_COMPLETE").await;
        let outputs = outputs_of(&described);

        // The handle the stack publishes is the `fs-` id Amazon EFS minted, which is the only
        // value that service's own `FileSystemId` members accept — not the
        // `<stack>-<logical id>-<suffix>` name CloudFormation computes for a resource whose own
        // service does not name it.
        let file_system_id = output(&outputs, "FsRef", case);
        assert!(
            is_minted_id("fs-", &file_system_id),
            "case {case:?}: expected the file system's Ref to be the fs- id Amazon EFS minted, \
             got {file_system_id:?}"
        );
        assert!(
            !file_system_id.contains(stack),
            "case {case:?}: expected the published handle to be the minted id rather than a \
             name built from the stack, got {file_system_id:?}"
        );
        assert_eq!(
            physical_resource_id(&router, region, stack, "Fs").await,
            file_system_id,
            "case {case:?}: expected the physical resource id to be the minted id"
        );

        // The configuration the template declared is the configuration Amazon EFS holds, in
        // the declared order.
        let (status, answered) = lifecycle_configuration(&router, region, &file_system_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeLifecycleConfiguration on the id the \
             stack published ({file_system_id}), got {status} with body {answered}"
        );
        assert_eq!(
            answered["LifecyclePolicies"], row.declared,
            "case {case:?}: expected the declared policies in the declared order, got {:?}",
            answered["LifecyclePolicies"]
        );

        // Deleting the stack releases the file system in Amazon EFS, so the read of its
        // lifecycle configuration is refused for a file system that is not there — the modelled
        // 404, carrying that service's own sentence for the id the request named.
        let (status, body) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        wait_until_stack_is_gone(&router, region, stack).await;
        let (status, answered) = lifecycle_configuration(&router, region, &file_system_id).await;
        let sentence = format!("File system '{file_system_id}' does not exist.");
        assert_eq!(
            (
                status,
                answered["ErrorCode"].as_str(),
                answered["Message"].as_str()
            ),
            (404, Some("FileSystemNotFound"), Some(sentence.as_str())),
            "case {case:?}: expected the deleted file system's lifecycle read to be refused \
             FileSystemNotFound, got {status} with body {answered}"
        );
    }
}

/// One secondary-group row: the POSIX identity an `AWS::EFS::AccessPoint` declares, and the
/// identity Amazon EFS has to report for the access point the stack created from it.
///
/// The rule the rows span: **`AWS::EFS::AccessPoint` publishes the secondary groups of its
/// POSIX identity as a LIST property, and this type's provider builds the create's group
/// collection out of that property — so a declaration that states an identity and leaves the
/// group list out states the EMPTY collection, and the access point is created HOLDING an
/// empty secondary-group list, which is what every read of it reports. A declaration that
/// names groups is created with exactly the groups it named, and one that states no POSIX
/// identity at all declares no user for a group list to belong to.**
struct SecondaryGidRow {
    case: &'static str,
    /// The `PosixUser` property as the template declares it — the type publishes the
    /// identifiers as strings — or `None` for a declaration that states no identity.
    declared: Option<Value>,
    /// The `PosixUser` the created access point must report, as Amazon EFS types it, or
    /// `Null` for a description that carries no such member at all.
    reported: Value,
}

/// The rows of the secondary-group rule, differing along what it generalises over: whether the
/// declaration states an identity at all, whether it states the group list, and how many groups
/// that list holds — none, the empty list stated outright, one, and the modelled maximum of
/// sixteen (`SecondaryGids` is `@length` 0..16,
/// `smithy_query(query="shape",shape="PosixUser")`) — at the middle and at both published ends
/// of the identifiers ("values from 0 to 2^32 (4294967295)").
fn secondary_gid_rows() -> Vec<SecondaryGidRow> {
    vec![
        SecondaryGidRow {
            case: "an identity naming no secondary group",
            declared: Some(json!({"Uid": "1500", "Gid": "1500"})),
            reported: json!({"Uid": 1500, "Gid": 1500, "SecondaryGids": []}),
        },
        SecondaryGidRow {
            case: "an identity naming no secondary group, at the published ends of the \
                   identifiers",
            declared: Some(json!({"Uid": "0", "Gid": "4294967295"})),
            reported: json!({"Uid": 0, "Gid": 4_294_967_295u64, "SecondaryGids": []}),
        },
        SecondaryGidRow {
            case: "an identity stating the empty secondary-group list outright",
            declared: Some(json!({"Uid": "1", "Gid": "1", "SecondaryGids": []})),
            reported: json!({"Uid": 1, "Gid": 1, "SecondaryGids": []}),
        },
        SecondaryGidRow {
            case: "an identity naming one secondary group",
            declared: Some(json!({"Uid": "2", "Gid": "3", "SecondaryGids": ["2001"]})),
            reported: json!({"Uid": 2, "Gid": 3, "SecondaryGids": [2001]}),
        },
        SecondaryGidRow {
            case: "an identity naming the modelled maximum of sixteen secondary groups",
            declared: Some(json!({
                "Uid": "4294967295",
                "Gid": "0",
                "SecondaryGids": (101..=116).map(|gid: i64| gid.to_string()).collect::<Vec<_>>(),
            })),
            reported: json!({
                "Uid": 4_294_967_295u64,
                "Gid": 0,
                "SecondaryGids": (101..=116).collect::<Vec<i64>>(),
            }),
        },
        SecondaryGidRow {
            case: "no POSIX identity at all",
            declared: None,
            reported: Value::Null,
        },
    ]
}

/// The stack the secondary-group rule deploys: one file system, and one access point per row
/// declaring that row's POSIX identity, each publishing its `Ref` as an output.
fn secondary_gid_template(rows: &[SecondaryGidRow]) -> String {
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    resources.insert(
        "Fs".to_string(),
        json!({
            "Type": "AWS::EFS::FileSystem",
            "Properties": {"Encrypted": true}
        }),
    );
    for (index, row) in rows.iter().enumerate() {
        let logical_id = format!("Ap{index}");
        let mut properties = json!({
            "FileSystemId": {"Ref": "Fs"},
            "RootDirectory": {"Path": format!("/{logical_id}")}
        });
        if let Some(declared) = row.declared.clone() {
            properties["PosixUser"] = declared;
        }
        resources.insert(
            logical_id.clone(),
            json!({"Type": "AWS::EFS::AccessPoint", "Properties": properties}),
        );
        outputs.insert(logical_id.clone(), json!({"Value": {"Ref": logical_id}}));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// RULE: an access point a stack deploys holds the secondary-group list its declaration's
/// POSIX identity states, and the EMPTY list where that identity states none — see
/// [`SecondaryGidRow`].
#[tokio::test]
async fn a_deployed_access_point_holds_the_secondary_groups_its_declaration_states() {
    let router = build_router();
    let region = "us-west-2";
    let stack = "efs-access-point-posix-stack";
    let rows = secondary_gid_rows();
    let template = secondary_gid_template(&rows);

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let described = wait_for_stack_status(&router, region, stack, "CREATE_COMPLETE").await;
    let outputs = outputs_of(&described);

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let access_point_id = output(&outputs, &format!("Ap{index}"), case);
        assert!(
            is_minted_id("fsap-", &access_point_id),
            "case {case:?}: expected the fsap- id Amazon EFS minted, got {access_point_id:?}"
        );
        let reported = described_access_point(&router, region, &access_point_id, case).await;
        // The record has to BE the one asked for before what it reports means anything: an
        // absent description and an absent `PosixUser` both read as `Null`.
        assert_eq!(
            reported["AccessPointId"],
            json!(access_point_id.clone()),
            "case {case:?}: expected Amazon EFS to describe {access_point_id}, got {reported:?}"
        );
        let identity = reported
            .get("PosixUser")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            identity, row.reported,
            "case {case:?}: expected the described POSIX identity to be {}, got {identity}",
            row.reported
        );
    }
}

/// One file-system-policy row: the statement the template declares, whether it asks for the
/// lockout check to be bypassed, and whether that statement reaches the action that replaces
/// the policy — which is what decides whether Amazon EFS carries the declaration out.
struct PolicyRow {
    case: &'static str,
    stack: &'static str,
    /// The `Name` tag the declaration states, which is what says whether a file system the
    /// template named is left behind.
    name_tag: &'static str,
    /// The one statement the declared document holds.
    statement: Value,
    /// Whether the declaration states `BypassPolicyLockoutSafetyCheck: true`.
    bypass: bool,
    /// Whether the statement's `Deny` reaches [`POLICY_MANAGEMENT_ACTION`] for the caller, so
    /// the check refuses it unless the bypass is asked for.
    locks_out: bool,
}

/// The rows of the lockout rule, differing along what it generalises over: which action the
/// `Deny` reaches (the policy-management action itself, that action through a wildcard, and one
/// that is not it at all) and whether the declaration asks for the check to be bypassed.
fn policy_rows() -> Vec<PolicyRow> {
    vec![
        PolicyRow {
            case: "a Deny of the policy-management action for every principal",
            stack: "efs-policy-lockout",
            name_tag: "efs-policy-lockout-fs",
            statement: json!({
                "Effect": "Deny",
                "Principal": {"AWS": "*"},
                "Action": POLICY_MANAGEMENT_ACTION,
            }),
            bypass: false,
            locks_out: true,
        },
        PolicyRow {
            case: "a Deny of every action of the service, which covers the policy write",
            stack: "efs-policy-lockout-wildcard",
            name_tag: "efs-policy-lockout-wildcard-fs",
            statement: json!({
                "Effect": "Deny",
                "Principal": {"AWS": "*"},
                "Action": "elasticfilesystem:*",
            }),
            bypass: false,
            locks_out: true,
        },
        PolicyRow {
            case: "the same statement shape scoped to the mount action",
            stack: "efs-policy-control",
            name_tag: "efs-policy-control-fs",
            statement: json!({
                "Effect": "Deny",
                "Principal": {"AWS": "*"},
                "Action": "elasticfilesystem:ClientMount",
            }),
            bypass: false,
            locks_out: false,
        },
        PolicyRow {
            case: "the locking statement, declared with the bypass",
            stack: "efs-policy-lockout-bypassed",
            name_tag: "efs-policy-lockout-bypassed-fs",
            statement: json!({
                "Effect": "Deny",
                "Principal": {"AWS": "*"},
                "Action": POLICY_MANAGEMENT_ACTION,
            }),
            bypass: true,
            locks_out: true,
        },
    ]
}

/// The template one policy row deploys: a file system carrying the row's `Name` tag and its
/// declared `FileSystemPolicy`, with the bypass stated only where the row asks for it.
fn policy_template(row: &PolicyRow) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert("Encrypted".to_string(), json!(true));
    properties.insert(
        "FileSystemTags".to_string(),
        json!([{"Key": "Name", "Value": row.name_tag}]),
    );
    properties.insert(
        "FileSystemPolicy".to_string(),
        json!({"Version": POLICY_VERSION, "Statement": [row.statement.clone()]}),
    );
    if row.bypass {
        properties.insert("BypassPolicyLockoutSafetyCheck".to_string(), json!(true));
    }
    json!({
        "Resources": {"Fs": {"Type": "AWS::EFS::FileSystem", "Properties": properties}},
        "Outputs": {"FsRef": {"Value": {"Ref": "Fs"}}}
    })
    .to_string()
}

/// The file systems the account holds that carry `name` — the `Name` a template gives a file
/// system through its own tag property, since none of these types declares a name of its own.
async fn file_systems_named(router: &MultiServiceRouter, region: &str, name: &str) -> Vec<Value> {
    all_file_systems(router, region)
        .await
        .into_iter()
        .filter(|held| held["Name"].as_str() == Some(name))
        .collect()
}

/// Amazon EFS's own report of the policy `file_system_id` carries:
/// `GET /2015-02-01/file-systems/{FileSystemId}/policy`.
async fn described_file_system_policy(
    router: &MultiServiceRouter,
    region: &str,
    file_system_id: &str,
    case: &str,
) -> Value {
    let (status, answered) = efs(
        router,
        region,
        "GET",
        &format!("{EFS_PREFIX}/file-systems/{file_system_id}/policy"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeFileSystemPolicy on the id the stack \
         published ({file_system_id}), got {status} with body {answered}"
    );
    let document = answered["Policy"].as_str().unwrap_or_default();
    serde_json::from_str(document).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON policy document, got {document:?} ({error})")
    })
}

/// A declared `FileSystemPolicy` goes through Amazon EFS's own write, so the policy lockout
/// safety check applies to it: a document whose `Deny` would leave the caller unable to make a
/// future `PutFileSystemPolicy` request on the file system fails the resource with that
/// refusal, under the class a refused REQUEST falls in, and the stack rolls back leaving no
/// file system the template named behind — while a `Deny` that does not reach that action, and
/// the same locking document declared with the bypass, both deploy and are read back, each
/// statement scoped to the file system's own ARN because the declaration named no resource of
/// its own.
#[tokio::test]
async fn a_file_system_policy_that_locks_out_future_updates_fails_the_stack() {
    let router = build_router();
    let region = "eu-west-1";

    for row in policy_rows() {
        let case = row.case;
        let stack = row.stack;
        let template = policy_template(&row);
        let refused = row.locks_out && !row.bypass;

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", template.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        if refused {
            let (reached, body) = wait_for_terminal_status(&router, region, stack).await;
            assert_eq!(
                reached, "ROLLBACK_COMPLETE",
                "case {case:?}: expected the refused policy to roll the stack back, got \
                 {reached:?} with answer {body}"
            );

            // The refusal is reported on the resource that asked for it, in the one envelope
            // CloudFormation reports a provider's answer in: that service's own lockout
            // sentence, then the SDK's diagnostic of the refused call — whose request id and
            // attempt count are the call's own, so only the fixed parts are asserted.
            let reason = failure_reason(&router, region, stack, "Fs", "CREATE_FAILED").await;
            let (quoted, class) = quoted_and_class(case, &reason);
            assert!(
                quoted.starts_with(POLICY_LOCKOUT),
                "case {case:?}: expected the quoted refusal to open with the lockout sentence \
                 {POLICY_LOCKOUT:?}, got {quoted:?}"
            );
            assert!(
                quoted.contains("(Service: Efs, Status Code: 400, Request ID: ")
                    && quoted.contains("(SDK Attempt Count: "),
                "case {case:?}: expected that service's SDK diagnostic after the sentence, got \
                 {quoted:?}"
            );
            assert_eq!(
                class, INVALID_REQUEST,
                "case {case:?}: expected the class a refused REQUEST falls in, got {class:?}"
            );
            // Reported ONCE, however many passes the deployment took to reach the resource.
            let rows = failure_reasons(&router, region, stack, "Fs", "CREATE_FAILED").await;
            assert_eq!(
                rows.len(),
                1,
                "case {case:?}: expected one CREATE_FAILED row for Fs, got {rows:?}"
            );
            // And the rollback leaves Amazon EFS holding no file system the template named.
            let held = file_systems_named(&router, region, row.name_tag).await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected the rollback to leave no file system named {:?}, got \
                 {held:?}",
                row.name_tag
            );
            continue;
        }

        // The rows the check lets through deploy, and the document they declared is the
        // document Amazon EFS carries: every element of the statement the template stated is
        // read back by that service's own read.
        let described = wait_for_stack_status(&router, region, stack, "CREATE_COMPLETE").await;
        let outputs = outputs_of(&described);
        let file_system_id = output(&outputs, "FsRef", case);
        assert!(
            is_minted_id("fs-", &file_system_id),
            "case {case:?}: expected the file system's Ref to be the fs- id Amazon EFS minted, \
             got {file_system_id:?}"
        );
        let reported = described_file_system(&router, region, &file_system_id, case).await;
        assert_eq!(
            reported["Name"],
            json!(row.name_tag),
            "case {case:?}: expected the file system the template named, got {:?}",
            reported["Name"]
        );
        let stored = described_file_system_policy(&router, region, &file_system_id, case).await;
        assert_eq!(
            stored["Version"],
            json!(POLICY_VERSION),
            "case {case:?}: expected the declared policy version, got {:?}",
            stored["Version"]
        );
        let statements = stored["Statement"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            statements.len(),
            1,
            "case {case:?}: expected the one declared statement, got {stored:?}"
        );
        for element in ["Effect", "Principal", "Action"] {
            assert_eq!(
                statements[0][element], row.statement[element],
                "case {case:?}: expected the declared {element}, got {:?}",
                statements[0][element]
            );
        }
        // The declared statement names no resource of its own, so what the service it was
        // attached in carries is that statement scoped to the file system the policy is ON:
        // its own ARN, read off that service's description of it rather than written here.
        assert_eq!(
            statements[0]["Resource"], reported["FileSystemArn"],
            "case {case:?}: expected the statement to be scoped to the file system's own ARN \
             {:?}, got {:?}",
            reported["FileSystemArn"], statements[0]["Resource"]
        );
    }
}
