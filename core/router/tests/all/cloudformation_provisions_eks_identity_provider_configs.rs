// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::EKS::IdentityProviderConfig` really
//! associates that OpenID Connect provider with the cluster in Amazon EKS — and deleting the
//! stack disassociates it again.
//!
//! The rule under test: **a resource type CloudFormation provisions is created through the
//! owning service's own API, so the resource a completed stack reports is one that service
//! returns from its own read — and a declaration that service refuses fails the resource and
//! the stack rather than completing it.** For an identity provider configuration that call is
//! `AssociateIdentityProviderConfig`, which leaves the configuration `CREATING` until Amazon
//! EKS has carried the association out, so the resource's creation is held open until that
//! service reports it `ACTIVE` and `DescribeIdentityProviderConfig` answers the association.
//! Three crates have to agree for that to hold (CloudFormation makes the calls, Amazon EKS
//! serves them, and EC2 owns the subnets the host cluster is placed in), so the suite lives
//! here rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: which members of the declared `Oidc`
//! the template carries (the two required ones alone, and every claim and prefix the type
//! publishes, with the required claims it states as key-value entries), and whether the
//! declaration carries tags of its own. The refusal half differs along what Amazon EKS
//! rejects (an issuer URL outside the scheme it admits, a cluster it does not hold). Every
//! expected value is computed from what the row declares.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request here is signed for, and so the region the cluster, its identity
/// provider configurations and the stack belong to.
const REGION: &str = "us-west-2";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// How long a clock-owed move is given before this suite calls it a failure. Generous on
/// purpose: what the suite asserts is the state a call REACHES, never how fast the host gets
/// there, so every wait below looks again rather than sleeping a span out.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often one of those waits looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The logical id every row declares its configuration under.
const LOGICAL_ID: &str = "Trust";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly
/// as `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other
/// suite here; the in-process call CloudFormation makes signs its request either way (the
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
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One answer, as this suite reads it: the status, the body as text and as JSON.
struct Answer {
    status: u16,
    text: String,
    body: Value,
}

/// Drive one request at `signing_name`'s wire.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    content_type: &str,
    body: String,
) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header("content-type", content_type)
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Answer { status, text, body }
}

/// Percent-encode one value: the test crate's single encoder (`query_wire::form_encode`),
/// which leaves only RFC 3986's unreserved characters literal — what an awsQuery form
/// component needs and what an AWS SDK puts in the URI for a non-greedy `@httpLabel`.
fn encoded(value: &str) -> String {
    crate::query_wire::form_encode(value)
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> Answer {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&encoded(key));
        body.push('=');
        body.push_str(&encoded(value));
    }
    send(
        router,
        "cloudformation",
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        body,
    )
    .await
}

/// Call one EC2 action over its ec2Query wire.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> Answer {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push_str(&format!("&{name}={}", encoded(value)));
    }
    send(
        router,
        "ec2",
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        body,
    )
    .await
}

/// Call one Amazon EKS operation over its restJson1 wire.
async fn eks(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|json| json.to_string()).unwrap_or_default();
    send(router, "eks", method, uri, "application/json", payload).await
}

/// The text of the first `<name>…</name>` element of an XML body, with the serializer's
/// escaping undone (`query_wire::elements`).
fn element(xml: &str, name: &str) -> Option<String> {
    crate::query_wire::elements(xml, name).into_iter().next()
}

/// A role ARN of the account this emulator serves.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// Create the VPC and the two subnets a cluster is placed in, through EC2 itself, and answer
/// the subnet ids: Amazon EKS resolves every subnet a cluster names against EC2, so they have
/// to exist before any cluster can be created.
async fn given_subnets(router: &MultiServiceRouter) -> Vec<String> {
    let created = ec2(router, "CreateVpc", &[("CidrBlock", "10.9.0.0/16")]).await;
    assert_eq!(
        created.status, 200,
        "setup: CreateVpc must succeed, got {} with body {}",
        created.status, created.text
    );
    let vpc_id = element(&created.text, "vpcId")
        .unwrap_or_else(|| panic!("setup: no <vpcId> in {}", created.text));
    let mut subnets = Vec::new();
    // Each in its OWN Availability Zone: an Amazon EKS control plane is placed across at least
    // two zones, so a VPC whose subnets all sit in one is a layout no cluster can be created
    // in.
    let zones = [format!("{REGION}a"), format!("{REGION}b")];
    for (cidr_block, zone) in ["10.9.1.0/24", "10.9.2.0/24"].into_iter().zip(&zones) {
        let answer = ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", cidr_block),
                ("AvailabilityZone", zone),
            ],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "setup: CreateSubnet {cidr_block} must succeed, got {} with body {}",
            answer.status, answer.text
        );
        subnets.push(
            element(&answer.text, "subnetId")
                .unwrap_or_else(|| panic!("setup: no <subnetId> in {}", answer.text)),
        );
    }
    subnets
}

/// Create the cluster the configuration is associated with, through Amazon EKS itself, and
/// wait until that service reports it `ACTIVE` — an identity provider is associated with a
/// RUNNING control plane, so the cluster has to be up before any stack can declare one.
async fn given_active_cluster(router: &MultiServiceRouter, name: &str, subnets: &[String]) {
    let answer = eks(
        router,
        "POST",
        "/clusters",
        Some(json!({
            "name": name,
            "roleArn": role_arn("eksClusterRole"),
            "resourcesVpcConfig": { "subnetIds": subnets },
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "setup: CreateCluster {name:?} must succeed, got {} with body {}",
        answer.status, answer.text
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = eks(router, "GET", &format!("/clusters/{}", encoded(name)), None).await;
        if described.body["cluster"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: cluster {name:?} never became ACTIVE, last read {}",
            described.text
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The template a row deploys: one `AWS::EKS::IdentityProviderConfig` whose properties the
/// row declares, with the configuration's ARN as the stack's one output so `Fn::GetAtt` is
/// exercised too.
fn template(properties: Value) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": "AWS::EKS::IdentityProviderConfig",
                "Properties": properties,
            }
        },
        "Outputs": {
            "ConfigArn": {
                "Value": { "Fn::GetAtt": [LOGICAL_ID, "IdentityProviderConfigArn"] }
            }
        }
    })
    .to_string()
}

/// `DescribeIdentityProviderConfig` for one `{oidc, name}` pair on one cluster.
async fn describe_identity_provider_config(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
) -> Answer {
    eks(
        router,
        "POST",
        &format!(
            "/clusters/{}/identity-provider-configs/describe",
            encoded(cluster)
        ),
        Some(json!({ "identityProviderConfig": { "type": "oidc", "name": name } })),
    )
    .await
}

/// The `DescribeStacks` body for one stack, once its status is one `holds` accepts.
async fn stack_until(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    holds: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        let status = element(&answer.text, "StackStatus").unwrap_or_default();
        if answer.status == 200 && holds(&status) {
            return answer.text;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never settled, last status {status:?} in body {}",
            answer.text
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a stack status is one a deployment has finished in — completed or rolled back —
/// which is what every wait here looks for rather than waiting a span out.
fn settled(status: &str) -> bool {
    status.ends_with("_COMPLETE") || status.ends_with("_FAILED")
}

/// One row of the table: the `Oidc` the template declares, the tags beside it, and what
/// Amazon EKS must then report for the configuration.
struct Row {
    case: &'static str,
    oidc: fn() -> Value,
    tags: fn() -> Value,
    /// The members the described configuration must carry, as (member, expected value).
    expected: fn() -> Vec<(&'static str, Value)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the two required members alone",
            oidc: || {
                json!({
                    "ClientId": "kubernetes",
                    "IssuerUrl": "https://oidc.example.com",
                })
            },
            tags: || json!([]),
            expected: || {
                vec![
                    ("clientId", json!("kubernetes")),
                    ("issuerUrl", json!("https://oidc.example.com")),
                ]
            },
        },
        Row {
            case: "every claim and prefix the type publishes, with required claims and tags",
            oidc: || {
                json!({
                    "ClientId": "platform-console",
                    "IssuerUrl": "https://login.example.org/tenant",
                    "UsernameClaim": "sub",
                    "UsernamePrefix": "oidc:",
                    "GroupsClaim": "cognito:groups",
                    "GroupsPrefix": "oidc:",
                    "RequiredClaims": [
                        { "Key": "aud", "Value": "platform-console" },
                        { "Key": "tenant", "Value": "platform" },
                    ],
                })
            },
            tags: || json!([{ "Key": "team", "Value": "platform" }]),
            expected: || {
                vec![
                    ("clientId", json!("platform-console")),
                    ("issuerUrl", json!("https://login.example.org/tenant")),
                    ("usernameClaim", json!("sub")),
                    ("usernamePrefix", json!("oidc:")),
                    ("groupsClaim", json!("cognito:groups")),
                    ("groupsPrefix", json!("oidc:")),
                    (
                        "requiredClaims",
                        json!({ "aud": "platform-console", "tenant": "platform" }),
                    ),
                ]
            },
        },
    ]
}

/// Every row: the stack completes, the configuration it declared is associated in Amazon EKS
/// and `ACTIVE` there, the stack's `Fn::GetAtt` reports the ARN that service minted, a
/// deployment that changes only the tags keeps that same ARN, and deleting the stack takes
/// the association away.
#[tokio::test]
async fn a_stack_associates_the_identity_provider_its_template_declares() {
    let router = build_router();
    let subnets = given_subnets(&router).await;
    let cluster = "oidc-trust-host";
    given_active_cluster(&router, cluster, &subnets).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let stack_name = format!("oidc-trust-{index}");
        let config_name = format!("oidc-provider-{index}");
        let properties = json!({
            "ClusterName": cluster,
            "Type": "oidc",
            "IdentityProviderConfigName": config_name,
            "Oidc": (row.oidc)(),
            "Tags": (row.tags)(),
        });
        let created = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", &stack_name),
                ("TemplateBody", &template(properties)),
            ],
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {} with body {}",
            created.status, created.text
        );

        let body = stack_until(&router, case, &stack_name, settled).await;
        assert_eq!(
            element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete, got {body}"
        );

        // The association is readable through the Amazon EKS API itself, independently of
        // the stack — which is the whole point of provisioning it there.
        let read = describe_identity_provider_config(&router, cluster, &config_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the declared configuration to be readable, got {} with \
             body {}",
            read.status, read.text
        );
        let config = &read.body["identityProviderConfig"]["oidc"];
        assert_eq!(
            config["identityProviderConfigName"],
            json!(config_name),
            "case {case:?}: expected the configuration to carry its declared name, got {}",
            read.text
        );
        assert_eq!(
            config["clusterName"],
            json!(cluster),
            "case {case:?}: expected the configuration to be on cluster {cluster:?}, got {}",
            read.text
        );
        assert_eq!(
            config["status"],
            json!("ACTIVE"),
            "case {case:?}: expected the association to be in force, got {}",
            read.text
        );
        for (member, expected) in (row.expected)() {
            assert_eq!(
                config[member], expected,
                "case {case:?}: expected {member} to be {expected}, got {}",
                read.text
            );
        }
        // The tags the declaration asked for are on the configuration beside the ones
        // CloudFormation gives every resource it creates.
        for tag in (row.tags)().as_array().cloned().unwrap_or_default() {
            let key = tag["Key"].as_str().unwrap_or_default();
            assert_eq!(
                config["tags"][key], tag["Value"],
                "case {case:?}: expected the declared tag {key:?} on the configuration, got {}",
                read.text
            );
        }
        assert_eq!(
            config["tags"]["aws:cloudformation:logical-id"],
            json!(LOGICAL_ID),
            "case {case:?}: expected the propagated logical-id tag to name the resource, got {}",
            read.text
        );

        // The stack's `Fn::GetAtt` reports the ARN Amazon EKS minted, not a handle
        // CloudFormation invented.
        let reported_arn = element(&body, "OutputValue").unwrap_or_default();
        assert_eq!(
            json!(reported_arn),
            config["identityProviderConfigArn"],
            "case {case:?}: expected the stack to report the configuration's own ARN, got \
             {reported_arn:?} against {}",
            read.text
        );

        // A deployment that changes only the tags is applied to the configuration that
        // exists: it keeps the ARN Amazon EKS minted, and the new tag is on it.
        let retagged = json!({
            "ClusterName": cluster,
            "Type": "oidc",
            "IdentityProviderConfigName": config_name,
            "Oidc": (row.oidc)(),
            "Tags": [{ "Key": "stage", "Value": "production" }],
        });
        let updated = cloudformation(
            &router,
            "UpdateStack",
            &[
                ("StackName", &stack_name),
                ("TemplateBody", &template(retagged)),
            ],
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {} with body {}",
            updated.status, updated.text
        );
        let body = stack_until(&router, case, &stack_name, settled).await;
        assert_eq!(
            element(&body, "StackStatus").as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: expected the tag change to be applied in place, got {body}"
        );
        let reread = describe_identity_provider_config(&router, cluster, &config_name).await;
        assert_eq!(
            reread.status, 200,
            "case {case:?}: expected the configuration to still be there after the update, \
             got {} with body {}",
            reread.status, reread.text
        );
        let after = &reread.body["identityProviderConfig"]["oidc"];
        assert_eq!(
            after["identityProviderConfigArn"], config["identityProviderConfigArn"],
            "case {case:?}: expected the in-place update to keep the configuration's ARN, got \
             {}",
            reread.text
        );
        assert_eq!(
            after["tags"]["stage"],
            json!("production"),
            "case {case:?}: expected the newly declared tag on the configuration, got {}",
            reread.text
        );

        // Deleting the stack disassociates the provider: the read is then the 404 Amazon EKS
        // answers for a configuration it does not hold.
        let deleted = cloudformation(&router, "DeleteStack", &[("StackName", &stack_name)]).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {} with body {}",
            deleted.status, deleted.text
        );
        let deadline = Instant::now() + DEADLINE;
        let gone = loop {
            let answer = describe_identity_provider_config(&router, cluster, &config_name).await;
            if answer.status == 404 {
                break answer;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stack's deletion never removed the association, last read \
                 {} with body {}",
                answer.status,
                answer.text
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            gone.status, 404,
            "case {case:?}: expected the association to be gone, got {}",
            gone.text
        );
    }
}

/// One refusal row: a declaration the owning service rejects, and the `HandlerErrorCode`
/// class its refusal must be reported under on the failed resource's own event.
struct RefusalRow {
    case: &'static str,
    /// The declared properties, built from the host cluster and the configuration's name.
    properties: fn(&str, &str) -> Value,
    expected_handler_code: &'static str,
}

fn refusal_rows() -> Vec<RefusalRow> {
    vec![
        RefusalRow {
            case: "an issuer URL outside the scheme Amazon EKS admits",
            properties: |cluster, name| {
                json!({
                    "ClusterName": cluster,
                    "Type": "oidc",
                    "IdentityProviderConfigName": name,
                    "Oidc": {
                        "ClientId": "kubernetes",
                        "IssuerUrl": "http://oidc.example.com",
                    },
                })
            },
            expected_handler_code: "InvalidRequest",
        },
        RefusalRow {
            case: "a cluster Amazon EKS does not hold",
            properties: |_cluster, name| {
                json!({
                    "ClusterName": "no-such-cluster",
                    "Type": "oidc",
                    "IdentityProviderConfigName": name,
                    "Oidc": {
                        "ClientId": "kubernetes",
                        "IssuerUrl": "https://oidc.example.com",
                    },
                })
            },
            expected_handler_code: "NotFound",
        },
    ]
}

/// Every refusal row: a declaration Amazon EKS rejects fails the resource and the stack —
/// which rolls back, reporting that service's own refusal on the resource's event — and
/// leaves no association behind for it.
#[tokio::test]
async fn a_declaration_eks_refuses_fails_the_stack_and_associates_nothing() {
    let router = build_router();
    let subnets = given_subnets(&router).await;
    let cluster = "refused-trust-host";
    given_active_cluster(&router, cluster, &subnets).await;

    for (index, row) in refusal_rows().into_iter().enumerate() {
        let case = row.case;
        let stack_name = format!("refused-trust-{index}");
        let config_name = format!("refused-provider-{index}");
        let declared = (row.properties)(cluster, &config_name);
        let created = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", &stack_name),
                ("TemplateBody", &template(declared)),
            ],
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {} with body {}",
            created.status, created.text
        );

        let body = stack_until(&router, case, &stack_name, settled).await;
        assert_eq!(
            element(&body, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the failed create to be rolled back rather than \
             completed, got {body}"
        );
        let events = cloudformation(
            &router,
            "DescribeStackEvents",
            &[("StackName", &stack_name)],
        )
        .await
        .text;
        assert!(
            crate::query_wire::elements(&events, "ResourceStatusReason")
                .iter()
                .any(|reported| reported
                    .contains(&format!("HandlerErrorCode: {}", row.expected_handler_code))),
            "case {case:?}: expected the failing resource's event to report {:?}, got {events}",
            row.expected_handler_code
        );

        let gone = describe_identity_provider_config(&router, cluster, &config_name).await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: a refused declaration must associate nothing, got {} with body {}",
            gone.status, gone.text
        );
    }
}
