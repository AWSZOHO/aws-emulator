// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the four AWS Transfer Family resources beside the
//! server — an `AWS::Transfer::Certificate`, an `AWS::Transfer::Profile`, an
//! `AWS::Transfer::Workflow` and an `AWS::Transfer::Connector` — really creates each of them
//! in AWS Transfer Family, and the identifier the stack publishes is the one that service
//! assigned.
//!
//! The rule under test: **a resource of a type this emulator provisions is created in the
//! service that OWNS it, through that service's own public API, and the identifier the stack
//! publishes for it is the one that type's published return values document — for each of
//! these four, the id Transfer Family assigned (`CertificateId`, `ProfileId`, `WorkflowId`,
//! `ConnectorId`), which `Ref` returns and `Fn::GetAtt <Resource>.<Resource>Id` reads — so a
//! client that reads the stack's outputs finds each resource in that service's own listing,
//! describes it by the published id, and finds it gone once the stack is deleted. A create
//! that service REFUSES fails the resource and rolls the stack back, with the refusal
//! reported in the resource provider's own envelope.** Two crates have to agree for either
//! half to hold (CloudFormation makes the call, Transfer Family serves it), so the suite
//! lives here rather than in either crate.
//!
//! The rows differ along what the rule generalises over: the resource TYPE (all four, each
//! with its own create, its own id form and its own listing), the intrinsic the outputs read
//! the resource with (`Ref` against `Fn::GetAtt`), and whether the declared value is a
//! description, an AS2 identifier or a partner URL. The refusal half varies the stack's
//! outcome instead: the same `AWS::Transfer::Connector` shape, with a trusted host key of an
//! algorithm `TrustedHostKeys` does not accept.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`).
use super::query_wire::{elements, form_encode, members_of, opt_element, outputs_of, unescape};

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The Region every row deploys in, which is the Region each resource is created in and the
/// one its ARN carries.
const REGION: &str = "us-east-1";

/// How often a wait on a stack's status re-reads it, and how long it waits before calling
/// the stack stalled. The deadline is a client's patience rather than any span this emulator
/// chooses: a stack that never settles fails the suite instead of hanging it.
const POLL_EVERY: Duration = Duration::from_millis(50);
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The `AccessRole` a connector is created with: `Role`'s modelled pattern is
/// `^arn:.*role/\S+$`.
const ACCESS_ROLE: &str = "arn:aws:iam::000000000000:role/transfer-as2";

/// The partner endpoint the declared connector names, which `Url` requires of a
/// service-managed connector, and the secret its session would authenticate with.
const CONNECTOR_URL: &str = "sftp://partner.example.com";
const USER_SECRET: &str = "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner";

/// The values the template declares, which are what each independent Transfer Family listing
/// is read back by: a certificate's `Description` (whose modelled pattern
/// `^[\u0021-\u007E]+$` admits no space), a profile's `As2Id`, a workflow's `Description`
/// (pattern `^[\w- ]*$`) and a connector's `Url`.
const CERTIFICATE_DESCRIPTION: &str = "round-trip-certificate";
const PROFILE_AS2_ID: &str = "round-trip-local-profile";
const WORKFLOW_DESCRIPTION: &str = "round trip workflow";

/// One self-signed X.509 certificate, valid from 2020 to 2100, as the PEM document
/// `ImportCertificate` takes: the material a certificate resource declares.
///
/// Written out because this test crate takes no dependency that could generate one
/// (`core/router/Cargo.toml` is a pinned path), and the material has to be a real certificate
/// — Transfer Family reads the serial and the validity window out of it, and refuses material
/// it cannot decode, so a stack declaring a placeholder would provision nothing.
const CERTIFICATE_PEM: &str = "-----BEGIN CERTIFICATE-----\n\
     MIIBYzCCAQigAwIBAgIUfk9DAza+FSZa0jBbkgMigd6gMBQwCgYIKoZIzj0EAwIw\n\
     FjEUMBIGA1UEAwwLYXV0aG9yaXR5LWEwIBcNMjAwMTAxMDAwMDAwWhgPMjEwMDAx\n\
     MDEwMDAwMDBaMBYxFDASBgNVBAMMC2F1dGhvcml0eS1hMFkwEwYHKoZIzj0CAQYI\n\
     KoZIzj0DAQcDQgAEEIWBNd5sIM7KQNPaCrdJhldAAVVSmcK+CxwL+q+Tbk2qR92X\n\
     WBSm5oGq69nNbZVe1giZ4oLf0aHQ2M8c34foaaMyMDAwHQYDVR0OBBYEFJiGcx+O\n\
     bxHSM6A3gcB8ZGJ0ekrRMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSQAw\n\
     RgIhAMQfZxkL6KY5kwD/9BnyU4xJoOZ4g+uQAqvrhCnFNZpHAiEApehJnbEUyOtk\n\
     KF8wzdsZzxnM5gbEFpYvtepKtKRLHFU=\n\
     -----END CERTIFICATE-----\n";

/// An `ssh-ed25519` public key, in the `key-type key-body` form `TrustedHostKeys` takes: the
/// algorithm field and a 32-byte key field, laid out as the OpenSSH wire format does.
///
/// That member's own documentation states "for the trusted host key, Transfer Family accepts
/// RSA and ECDSA keys" and names each accepted `<key type>`, so an Ed25519 key is one the
/// service refuses — which is what the rollback row below declares. The key is written out for
/// the same reason the certificate above is; the transfer crate's own
/// `connector_trusted_host_key_algorithms` suite carries the same value and is what holds it
/// to being a READABLE key of a refused algorithm.
fn unaccepted_host_key() -> String {
    format!("ssh-ed25519 {}{}", "AAAAC3NzaC1lZDI1NTE5AAAAI", "A".repeat(43))
}

/// The emulator with the two services this suite exercises, mounted on ONE engine. The
/// in-process callback CloudFormation makes signs its own request; the credential scope is
/// what routes it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_transfer_transferservice::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request and what each handler reads its Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AWS Transfer Family operation over its awsJson1_1 wire.
async fn transfer(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("transfer.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TransferService.{operation}"))
        .header("authorization", authorization("transfer"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Wait until the stack reports a status in `terminal`, and answer the `DescribeStacks` body
/// that reported it.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    terminal: &[&str],
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body \
             {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if terminal.contains(&reported.as_str()) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack was still {reported:?} when the wait ran out: {described}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The template the round-trip test deploys: one resource of each of the four types, with the
/// profile's `CertificateIds` naming the certificate beside it, and every identifier published
/// twice — once through `Ref` and once through the type's own `<Resource>Id` attribute, which
/// the type's return values document as the same value.
fn round_trip_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Cert": {
                "Type": "AWS::Transfer::Certificate",
                "Properties": {
                    "Usage": "SIGNING",
                    "Certificate": CERTIFICATE_PEM,
                    "Description": CERTIFICATE_DESCRIPTION,
                },
            },
            "Profile": {
                "Type": "AWS::Transfer::Profile",
                "Properties": {
                    "As2Id": PROFILE_AS2_ID,
                    "ProfileType": "LOCAL",
                    "CertificateIds": [{"Ref": "Cert"}],
                },
            },
            "Flow": {
                "Type": "AWS::Transfer::Workflow",
                "Properties": {
                    "Description": WORKFLOW_DESCRIPTION,
                    "Steps": [{
                        "Type": "DELETE",
                        "DeleteStepDetails": {
                            "Name": "purge",
                            "SourceFileLocation": "${original.file}",
                        },
                    }],
                },
            },
            "Connector": {
                "Type": "AWS::Transfer::Connector",
                "Properties": {
                    "AccessRole": ACCESS_ROLE,
                    "Url": CONNECTOR_URL,
                    "SftpConfig": {"UserSecretId": USER_SECRET},
                },
            },
        },
        "Outputs": {
            "CertificateRef": {"Value": {"Ref": "Cert"}},
            "CertificateId": {"Value": {"Fn::GetAtt": ["Cert", "CertificateId"]}},
            "CertificateArn": {"Value": {"Fn::GetAtt": ["Cert", "Arn"]}},
            "ProfileRef": {"Value": {"Ref": "Profile"}},
            "ProfileId": {"Value": {"Fn::GetAtt": ["Profile", "ProfileId"]}},
            "ProfileArn": {"Value": {"Fn::GetAtt": ["Profile", "Arn"]}},
            "WorkflowRef": {"Value": {"Ref": "Flow"}},
            "WorkflowId": {"Value": {"Fn::GetAtt": ["Flow", "WorkflowId"]}},
            "WorkflowArn": {"Value": {"Fn::GetAtt": ["Flow", "Arn"]}},
            "ConnectorRef": {"Value": {"Ref": "Connector"}},
            "ConnectorId": {"Value": {"Fn::GetAtt": ["Connector", "ConnectorId"]}},
            "ConnectorArn": {"Value": {"Fn::GetAtt": ["Connector", "Arn"]}},
        },
    })
    .to_string()
}

/// One row of the round-trip table: the type's published identifier, how Transfer Family lists
/// it and what the declaration said about it.
struct Row {
    case: &'static str,
    /// The output keys the identifier is published under: the `Ref` and the type's own
    /// `<Resource>Id` attribute, which must carry the same value.
    reference: &'static str,
    identifier: &'static str,
    arn: &'static str,
    /// The prefix the identifier Transfer Family assigns opens with, from that service's own
    /// model (`CertificateId` `^cert-([0-9a-f]{17})$`, `ProfileId` `^p-([0-9a-f]{17})$`,
    /// `WorkflowId` `^w-([a-z0-9]{17})$`, `ConnectorId` `^c-([0-9a-f]{17})$`).
    id_prefix: &'static str,
    /// The resource path Transfer Family's own ARN template mints the resource under.
    arn_path: &'static str,
    /// The LIST operation of that service, the member it answers the records in and the member
    /// of one record that carries the identifier.
    list_operation: &'static str,
    list_member: &'static str,
    record_id_member: &'static str,
    /// The member of one listed record carrying the value the declaration stated, and that
    /// value — which is what makes the listing a read of the DECLARED resource.
    declared_member: &'static str,
    declared_value: &'static str,
    /// The DESCRIBE operation, the member it answers the description under, and the
    /// `(member, value)` pair of the declaration it must report back.
    describe_operation: &'static str,
    describe_member: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the imported certificate",
        reference: "CertificateRef",
        identifier: "CertificateId",
        arn: "CertificateArn",
        id_prefix: "cert-",
        arn_path: "certificate",
        list_operation: "ListCertificates",
        list_member: "Certificates",
        record_id_member: "CertificateId",
        declared_member: "Description",
        declared_value: CERTIFICATE_DESCRIPTION,
        describe_operation: "DescribeCertificate",
        describe_member: "Certificate",
    },
    Row {
        case: "the AS2 profile",
        reference: "ProfileRef",
        identifier: "ProfileId",
        arn: "ProfileArn",
        id_prefix: "p-",
        arn_path: "profile",
        list_operation: "ListProfiles",
        list_member: "Profiles",
        record_id_member: "ProfileId",
        declared_member: "As2Id",
        declared_value: PROFILE_AS2_ID,
        describe_operation: "DescribeProfile",
        describe_member: "Profile",
    },
    Row {
        case: "the workflow",
        reference: "WorkflowRef",
        identifier: "WorkflowId",
        arn: "WorkflowArn",
        id_prefix: "w-",
        arn_path: "workflow",
        list_operation: "ListWorkflows",
        list_member: "Workflows",
        record_id_member: "WorkflowId",
        declared_member: "Description",
        declared_value: WORKFLOW_DESCRIPTION,
        describe_operation: "DescribeWorkflow",
        describe_member: "Workflow",
    },
    Row {
        case: "the SFTP connector",
        reference: "ConnectorRef",
        identifier: "ConnectorId",
        arn: "ConnectorArn",
        id_prefix: "c-",
        arn_path: "connector",
        list_operation: "ListConnectors",
        list_member: "Connectors",
        record_id_member: "ConnectorId",
        declared_member: "Url",
        declared_value: CONNECTOR_URL,
        describe_operation: "DescribeConnector",
        describe_member: "Connector",
    },
];

/// Whether `id` is `prefix` followed by exactly 17 characters of lowercase hexadecimal — the
/// form every identifier these four types publish is assigned in (`[a-z0-9]` for a workflow,
/// which hexadecimal satisfies).
fn is_assigned_id(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix).is_some_and(|rest| {
        rest.len() == 17
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    })
}

/// Every row: the identifier the stack publishes is a resource AWS Transfer Family holds, that
/// service's own listing returns exactly the one resource the template declared, its describe
/// reports the declaration, and deleting the stack removes it there.
#[tokio::test]
async fn a_stack_provisions_the_transfer_family_resources_its_template_declares() {
    let router = build_router();
    let stack_name = "transfer-resources-stack";

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", &round_trip_template()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let described = settled(
        &router,
        "the round trip",
        stack_name,
        &["CREATE_COMPLETE", "ROLLBACK_COMPLETE", "CREATE_FAILED"],
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "expected the stack to reach CREATE_COMPLETE, got {described}"
    );
    let outputs = outputs_of(&described);

    let mut published: BTreeMap<&str, String> = BTreeMap::new();
    for row in ROWS {
        let case = row.case;
        let reference = outputs
            .get(row.reference)
            .unwrap_or_else(|| panic!("case {case:?}: no {} output in {described}", row.reference))
            .clone();
        let identifier = outputs
            .get(row.identifier)
            .unwrap_or_else(|| panic!("case {case:?}: no {} output in {described}", row.identifier))
            .clone();
        assert_eq!(
            reference, identifier,
            "case {case:?}: the type's Ref and its {} attribute publish the same assigned \
             identifier, got {reference:?} and {identifier:?}",
            row.identifier
        );
        assert!(
            is_assigned_id(&identifier, row.id_prefix),
            "case {case:?}: expected an identifier of the form {}+17 hexadecimal characters, \
             got {identifier:?}",
            row.id_prefix
        );
        let expected_arn = format!(
            "arn:aws:transfer:{REGION}:{ACCOUNT}:{}/{identifier}",
            row.arn_path
        );
        assert_eq!(
            outputs.get(row.arn),
            Some(&expected_arn),
            "case {case:?}: expected the published ARN {expected_arn:?}, got {:?}",
            outputs.get(row.arn)
        );

        // Transfer Family's own listing holds exactly the one resource the template declared,
        // carrying the value the declaration stated.
        let (status, listed) = transfer(&router, row.list_operation, &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {}, got {status} with body {listed}",
            row.list_operation
        );
        let records = listed
            .get(row.list_member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let matching: Vec<&Value> = records
            .iter()
            .filter(|record| {
                record.get(row.declared_member).and_then(Value::as_str) == Some(row.declared_value)
            })
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "case {case:?}: expected {} to hold exactly one record whose {} is {:?}, got {listed}",
            row.list_operation,
            row.declared_member,
            row.declared_value
        );
        assert_eq!(
            matching[0].get(row.record_id_member).and_then(Value::as_str),
            Some(identifier.as_str()),
            "case {case:?}: expected the listed record to carry the published identifier \
             {identifier:?}, got {}",
            matching[0]
        );

        // And that service's own describe resolves the published identifier to the resource
        // the declaration asked for.
        let (status, answer) = transfer(
            &router,
            row.describe_operation,
            &json!({row.identifier: &identifier}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {} on the published identifier, got {status} \
             with body {answer}",
            row.describe_operation
        );
        let description = answer
            .get(row.describe_member)
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            description.get(row.declared_member).and_then(Value::as_str),
            Some(row.declared_value),
            "case {case:?}: expected the described resource's {} to be {:?}, got {description}",
            row.declared_member,
            row.declared_value
        );
        assert_eq!(
            description.get("Arn").and_then(Value::as_str),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the described resource to report the published ARN, got \
             {description}"
        );
        published.insert(row.identifier, identifier);
    }

    // The profile's `CertificateIds` named the certificate beside it through `Ref`, so the
    // profile Transfer Family holds carries the certificate id that service really assigned —
    // the published Ref resolving to a resource of that service, not to a name.
    let (_, profile) = transfer(
        &router,
        "DescribeProfile",
        &json!({"ProfileId": published["ProfileId"]}),
    )
    .await;
    let certificate_ids: Vec<String> = profile
        .get("Profile")
        .and_then(|profile| profile.get("CertificateIds"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    assert_eq!(
        certificate_ids,
        vec![published["CertificateId"].clone()],
        "expected the profile to name the certificate the stack created, got {profile}"
    );

    // Deleting the stack removes every one of them in the service that holds them.
    let (status, body) =
        cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    for row in ROWS {
        let case = row.case;
        let identifier = published[row.identifier].clone();
        let (status, gone) = transfer(
            &router,
            row.describe_operation,
            &json!({row.identifier: &identifier}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the deleted resource to stop resolving, got {status} with \
             body {gone}"
        );
        assert!(
            gone.get("__type")
                .and_then(Value::as_str)
                .is_some_and(|code| code.ends_with("ResourceNotFoundException")),
            "case {case:?}: expected ResourceNotFoundException once the stack deleted the \
             resource, got {gone}"
        );
    }
}

/// The template the rollback test deploys: the same connector shape, with a trusted host key
/// of an algorithm `TrustedHostKeys` does not accept.
fn refused_connector_template() -> String {
    json!({
        "Resources": {
            "Connector": {
                "Type": "AWS::Transfer::Connector",
                "Properties": {
                    "AccessRole": ACCESS_ROLE,
                    "Url": CONNECTOR_URL,
                    "SftpConfig": {
                        "UserSecretId": USER_SECRET,
                        "TrustedHostKeys": [unaccepted_host_key()],
                    },
                },
            },
        },
    })
    .to_string()
}

/// The `HandlerErrorCode` class a refusal of the REQUEST the declaration asked for is filed
/// under — a value of the CloudFormation model's own `HandlerErrorCode` enum, and what a
/// client branches on to decide whether to retry or to send the template back to its author.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The SDK name AWS Transfer Family's own client reports the called service under, which the
/// diagnostic the provider quotes names it by (that model's `sdkId`, `Transfer`).
const SDK_SERVICE: &str = "Transfer";

/// A declaration AWS Transfer Family refuses fails the resource and rolls the stack back, with
/// the refusal reported in the resource provider's own envelope — and nothing is left behind in
/// that service for the configuration the template asked for.
#[tokio::test]
async fn a_connector_transfer_family_refuses_fails_the_resource_and_rolls_the_stack_back() {
    let router = build_router();
    let case = "a connector pinning a host key of an unaccepted algorithm";
    let stack_name = "transfer-refused-connector";

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", &refused_connector_template()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let described = settled(
        &router,
        case,
        stack_name,
        &["ROLLBACK_COMPLETE", "CREATE_COMPLETE", "CREATE_FAILED"],
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the refused stack to settle ROLLBACK_COMPLETE, got {described}"
    );

    // The failed resource's own event carries the provider's report of the refusal: the
    // service's sentence, the diagnostic its SDK appends to the call, and the
    // `HandlerErrorCode` class the refusal falls in.
    let (status, events) =
        cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {events}"
    );
    let reasons: Vec<String> = members_of(&events)
        .into_iter()
        .filter(|event| {
            elements(event, "LogicalResourceId")
                .iter()
                .any(|id| id == "Connector")
                && elements(event, "ResourceStatus")
                    .iter()
                    .any(|status| status == "CREATE_FAILED")
        })
        .flat_map(|event| elements(event, "ResourceStatusReason"))
        .map(|reason| unescape(&reason))
        .collect();
    assert_eq!(
        reasons.len(),
        1,
        "case {case:?}: expected exactly one CREATE_FAILED reason for the connector, got \
         {reasons:?} in {events}"
    );
    let reason = &reasons[0];
    for fragment in [
        "Resource handler returned message: \"Invalid host key algorithm.",
        &format!("(Service: {SDK_SERVICE}, Status Code: 400, Request ID: "),
        "(SDK Attempt Count: ",
        &format!("HandlerErrorCode: {INVALID_REQUEST})"),
    ] {
        assert!(
            reason.contains(fragment),
            "case {case:?}: expected the failure reason to carry {fragment:?}, got {reason:?}"
        );
    }

    // And no connector exists in AWS Transfer Family for the URL the template declared: the
    // rollback left nothing behind.
    let (status, listed) = transfer(&router, "ListConnectors", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListConnectors, got {status} with body {listed}"
    );
    let holding: Vec<&Value> = listed
        .get("Connectors")
        .and_then(Value::as_array)
        .map(|records| {
            records
                .iter()
                .filter(|record| {
                    record.get("Url").and_then(Value::as_str) == Some(CONNECTOR_URL)
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        holding.is_empty(),
        "case {case:?}: expected no connector for the declared URL after the rollback, got \
         {listed}"
    );
}
