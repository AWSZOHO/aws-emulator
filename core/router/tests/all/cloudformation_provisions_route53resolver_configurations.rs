// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the Route 53 Resolver CONFIGURATION types really
//! creates them in Route 53 Resolver, and the identifiers the stack hands back are the ones
//! that service answers to.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is accepted by every
//! operation that submits a template and is then DEPLOYED — the resource is created in the
//! service that owns it, the stack reports the identifier that service assigned, and deleting
//! the stack takes the resource away there — so the `Template format error: Unrecognized
//! resource types: [<types>]` refusal is reserved for a type that is no registered resource
//! type at all.** Four crates have to agree for that to hold (CloudFormation makes the calls,
//! Amazon EC2 holds the VPC a configuration is for, Amazon S3 holds the bucket the query logs
//! are delivered to, and Route 53 Resolver serves the calls and mints the ids), so the suite
//! lives here rather than in any one of them.
//!
//! The types covered are the five the catalogue of recognised types gained alongside the
//! endpoint, rule and firewall types it already carried:
//! `AWS::Route53Resolver::ResolverQueryLoggingConfig` and its
//! `::ResolverQueryLoggingConfigAssociation`, the per-VPC `::ResolverConfig` and
//! `::ResolverDNSSECConfig`, and `::OutpostResolver`.
//!
//! The rows differ along what the rule generalises over: the Region the estate is deployed
//! in, the template spelling (JSON and YAML), how the destination of the query logs is
//! referenced (`Fn::GetAtt` of the bucket's ARN, and `Fn::Sub` built from its name), the
//! autodefined-reverse setting the declaration asks for, and whether the Outpost Resolver's
//! instance count is written as a number or as a quoted scalar.
//!
//! Every expected value is computed here from what the row declares, never read back out of
//! the answer being checked — except the identifiers themselves, which are Route 53 Resolver's
//! to mint: what is checked about those is that ONE value appears everywhere the stack reports
//! a resource's identity, that it has the form that service mints, and that that service's own
//! read resolves it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{elements, form_encode, opt_element, outputs_of, physical_ids_of};

/// How long a test waits for a status the CLOCK owes — the stack's own transition, the
/// provisioning of the resources it declares and the settling of a per-VPC setting — before
/// giving up, and how often it looks again while it waits.
///
/// Generous on purpose: every wait here is for the CONDITION rather than for a span, so what
/// these tests assert does not depend on how fast or how loaded the host is.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The prefixes Route 53 Resolver mints these identifiers under.
const QUERY_LOG_CONFIG_ID_PREFIX: &str = "rqlc-";
const QUERY_LOG_ASSOCIATION_ID_PREFIX: &str = "rqlca-";
const RESOLVER_CONFIG_ID_PREFIX: &str = "rslvr-rc-";
const DNSSEC_CONFIG_ID_PREFIX: &str = "rdsc-";
const OUTPOST_RESOLVER_ID_PREFIX: &str = "rslvr-op-";

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, with the VPC each row configures already in the
/// account's own Amazon EC2 store.
///
/// Request authentication is off, as in every other suite here; the in-process callback
/// CloudFormation makes signs its request either way (the credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    for row in ROWS {
        crate::ec2_network::register_network(&engine, row.vpc_id, &[], row.availability_zone);
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    // Amazon EC2 holds the VPC a per-VPC configuration is for, and Amazon S3 the bucket the
    // query logs are delivered to: Route 53 Resolver resolves both against those services'
    // own stores before it writes anything, so both have to be mounted beside CloudFormation.
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    // AWS Outposts holds the Outpost a Resolver on one is racked in, which Route 53 Resolver
    // resolves against that service's own inventory before it creates the Resolver.
    router.register_service(
        service_com_amazonaws_outposts_outpostsolafservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_route53resolver_route53resolver::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from. The signature is never
/// checked: this router runs with request authentication off.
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
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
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

/// Call one Route 53 Resolver operation over its awsJson1_1 wire, signed for `region`.
async fn route53resolver(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("route53resolver.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Route53Resolver.{operation}"))
        .header("authorization", authorization("route53resolver", region))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Rack one Outpost in `region` and answer the `OutpostArn` AWS Outposts minted for it.
///
/// Driven over that service's own restJson1 wire (`POST /sites` then `POST /outposts`), so the
/// Outpost a declared `AWS::Route53Resolver::OutpostResolver` is placed on is one the account
/// really holds — which is what Route 53 Resolver resolves the declared `OutpostArn` against —
/// and the ARN the template carries is the one that service assigned, never a value written out
/// here.
async fn rack_outpost(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let site = outposts(
        router,
        region,
        "POST",
        "/sites",
        Some(json!({ "Name": format!("site for {name}") })),
    )
    .await;
    let site_id = site
        .pointer("/Site/SiteId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateSite must answer with the Site it created, got {site}"))
        .to_string();
    let outpost = outposts(
        router,
        region,
        "POST",
        "/outposts",
        Some(json!({ "Name": name, "SiteId": site_id })),
    )
    .await;
    outpost
        .pointer("/Outpost/OutpostArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("CreateOutpost must answer with the Outpost it created, got {outpost}")
        })
        .to_string()
}

/// Dispatch one restJson1 request to AWS Outposts, addressed to `region`, and require HTTP 200.
async fn outposts(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Value {
    let payload = body.map(|body| body.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://outposts.{region}.amazonaws.com{path}"))
        .header("host", format!("outposts.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("outposts", region))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "expected HTTP 200 from {method} {path} on AWS Outposts, got {status} with body \
         {answered}"
    );
    answered
}

/// `DescribeStacks` for `stack_name`, looked at again until it reports `status`.
///
/// The wait is for the CONDITION the clock owes rather than for a span ([`SETTLE_DEADLINE`]):
/// a stack's own transition and the provisioning of the resources it declares are each owed a
/// span the service chooses, and a test that slept for the sum of them would depend on how
/// fast the host runs.
async fn stack_reporting(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack_name: &str,
    status: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (answered, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            answered, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {answered} with body \
             {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if reported == status {
            return described;
        }
        // A stack that has already settled somewhere ELSE is never going to reach the awaited
        // status, so the wait says so straight away and quotes the reasons the resources that
        // failed carry — which is what a client reads off `DescribeStackEvents`.
        let settled_elsewhere = reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED");
        assert!(
            !settled_elsewhere && Instant::now() < deadline,
            "case {case:?}: expected the stack {stack_name} to report {status} within \
             {SETTLE_DEADLINE:?}, got {reported} with the reasons {:?} and body {described}",
            failure_reasons(router, region, stack_name).await
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Why the resources of a stack that did not reach the awaited status failed: every
/// `ResourceStatusReason` its events carry, and the `Reason` of every validation result
/// `DescribeEvents` reports for the operation — which is where a stack that failed a
/// PRE-DEPLOYMENT validation sends a client for the detail.
async fn failure_reasons(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> Vec<String> {
    let (_, events) = cloudformation(
        router,
        region,
        "DescribeStackEvents",
        &[("StackName", stack_name)],
    )
    .await;
    let mut reasons = elements(&events, "ResourceStatusReason");
    let (_, validations) = cloudformation(
        router,
        region,
        "DescribeEvents",
        &[("StackName", stack_name)],
    )
    .await;
    reasons.extend(elements(&validations, "ValidationStatusReason"));
    reasons.extend(elements(&validations, "ValidationPath"));
    reasons
}

/// What one Route 53 Resolver read is looked at again until it reports: the output member the
/// resource is carried in, the member of that resource to look at, and the value it must hold.
struct Awaited<'a> {
    shape: &'a str,
    member: &'a str,
    expected: &'a str,
}

/// One Route 53 Resolver read, looked at again until the answer reports what `awaited` names;
/// see [`stack_reporting`] for why it waits for the condition.
async fn resolver_reporting(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    request: &Value,
    awaited: Awaited<'_>,
) -> Value {
    let Awaited {
        shape,
        member,
        expected,
    } = awaited;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (answered, body) = route53resolver(router, region, operation, request).await;
        assert_eq!(
            answered, 200,
            "case {case:?}: expected HTTP 200 from {operation} on {request}, got {answered} with \
             body {body}"
        );
        let reported = body.get(shape).cloned().unwrap_or(Value::Null);
        if reported.get(member).and_then(Value::as_str) == Some(expected) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {operation} to report {member} {expected:?} within \
             {SETTLE_DEADLINE:?}, got {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One row of the table: a template, and what the rule says the Route 53 Resolver resources it
/// declares must then be.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is also the Region the resources are created in.
    region: &'static str,
    /// The Availability Zone the row's VPC is registered in, which is one of `region`'s.
    availability_zone: &'static str,
    /// The VPC the row's per-VPC configurations and its query-logging association name.
    vpc_id: &'static str,
    /// The bucket the row's template declares and sends its query logs to.
    bucket: &'static str,
    /// The template body, in the form the row writes it (JSON or YAML), built around the ARN of
    /// the Outpost racked for the row.
    template: fn(&Row, &str) -> String,
    /// The `Name` the declared query logging configuration carries.
    query_log_name: &'static str,
    /// The `AutodefinedReverseFlag` the declared `::ResolverConfig` asks for, and the settled
    /// `AutodefinedReverse` status that flag moves the VPC to.
    autodefined_reverse_flag: &'static str,
    settled_autodefined_reverse: &'static str,
    /// The instance count the declared Outpost Resolver carries: the text the YAML row writes
    /// it as (a quoted scalar is still the number it spells), and the number Route 53 Resolver
    /// must report either way.
    declared_instance_count: &'static str,
    expected_instance_count: i64,
    /// The instance type the declared Outpost Resolver carries.
    instance_type: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the whole configuration estate in JSON, with the bucket ARN read by Fn::GetAtt",
        region: "us-east-1",
        availability_zone: "us-east-1a",
        vpc_id: "vpc-0a1b2c3d4e5f60718",
        bucket: "resolver-query-logs-east",
        template: json_template,
        query_log_name: "estate-query-logs",
        autodefined_reverse_flag: "DISABLE",
        settled_autodefined_reverse: "DISABLED",
        declared_instance_count: "4",
        expected_instance_count: 4,
        instance_type: "m5.large",
    },
    Row {
        case: "the same estate in YAML, with the bucket ARN built by Fn::Sub and a quoted count",
        region: "eu-west-1",
        availability_zone: "eu-west-1b",
        vpc_id: "vpc-1a1b2c3d4e5f60719",
        bucket: "resolver-query-logs-west",
        template: yaml_template,
        query_log_name: "estate query logs",
        autodefined_reverse_flag: "USE_LOCAL_RESOURCE_SETTING",
        settled_autodefined_reverse: "USE_LOCAL_RESOURCE_SETTING",
        declared_instance_count: "\"8\"",
        expected_instance_count: 8,
        instance_type: "m5.xlarge",
    },
];

/// The JSON spelling of the estate: the bucket the logs go to, the query logging configuration
/// and its association, the two per-VPC settings and the Resolver on an Outpost.
fn json_template(row: &Row, outpost_arn: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "LogBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": row.bucket }
            },
            "QueryLogging": {
                "Type": "AWS::Route53Resolver::ResolverQueryLoggingConfig",
                "Properties": {
                    "Name": row.query_log_name,
                    "DestinationArn": { "Fn::GetAtt": ["LogBucket", "Arn"] }
                }
            },
            "QueryLoggingAssociation": {
                "Type": "AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation",
                "Properties": {
                    "ResolverQueryLogConfigId": { "Ref": "QueryLogging" },
                    "ResourceId": row.vpc_id
                }
            },
            "ReverseLookups": {
                "Type": "AWS::Route53Resolver::ResolverConfig",
                "Properties": {
                    "ResourceId": row.vpc_id,
                    "AutodefinedReverseFlag": row.autodefined_reverse_flag
                }
            },
            "Dnssec": {
                "Type": "AWS::Route53Resolver::ResolverDNSSECConfig",
                "Properties": { "ResourceId": row.vpc_id }
            },
            "OutpostResolver": {
                "Type": "AWS::Route53Resolver::OutpostResolver",
                "Properties": {
                    "Name": "edge-resolver",
                    "OutpostArn": outpost_arn,
                    "PreferredInstanceType": row.instance_type,
                    "InstanceCount": row.expected_instance_count
                }
            }
        },
        "Outputs": {
            "QueryLoggingId": { "Value": { "Ref": "QueryLogging" } },
            "QueryLoggingArn": { "Value": { "Fn::GetAtt": ["QueryLogging", "Arn"] } },
            "AssociationId": { "Value": { "Ref": "QueryLoggingAssociation" } },
            "ReverseLookupsId": { "Value": { "Ref": "ReverseLookups" } },
            "DnssecId": { "Value": { "Ref": "Dnssec" } },
            "OutpostResolverId": { "Value": { "Ref": "OutpostResolver" } }
        }
    })
    .to_string()
}

/// The YAML spelling of the same estate, with the destination ARN built from the bucket's name
/// and the instance count written as a quoted scalar.
fn yaml_template(row: &Row, outpost_arn: &str) -> String {
    let Row {
        bucket,
        query_log_name,
        vpc_id,
        autodefined_reverse_flag,
        instance_type,
        declared_instance_count,
        ..
    } = row;
    format!(
        "\
Resources:
  LogBucket:
    Type: AWS::S3::Bucket
    Properties:
      BucketName: {bucket}
  QueryLogging:
    Type: AWS::Route53Resolver::ResolverQueryLoggingConfig
    Properties:
      Name: {query_log_name:?}
      DestinationArn:
        Fn::Sub: \"arn:aws:s3:::${{LogBucket}}\"
  QueryLoggingAssociation:
    Type: AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation
    Properties:
      ResolverQueryLogConfigId: !Ref QueryLogging
      ResourceId: {vpc_id}
  ReverseLookups:
    Type: AWS::Route53Resolver::ResolverConfig
    Properties:
      ResourceId: {vpc_id}
      AutodefinedReverseFlag: {autodefined_reverse_flag}
  Dnssec:
    Type: AWS::Route53Resolver::ResolverDNSSECConfig
    Properties:
      ResourceId: {vpc_id}
  OutpostResolver:
    Type: AWS::Route53Resolver::OutpostResolver
    Properties:
      Name: edge-resolver
      OutpostArn: {outpost_arn}
      PreferredInstanceType: {instance_type}
      InstanceCount: {declared_instance_count}
Outputs:
  QueryLoggingId:
    Value: !Ref QueryLogging
  QueryLoggingArn:
    Value: !GetAtt QueryLogging.Arn
  AssociationId:
    Value: !Ref QueryLoggingAssociation
  ReverseLookupsId:
    Value: !Ref ReverseLookups
  DnssecId:
    Value: !Ref Dnssec
  OutpostResolverId:
    Value: !Ref OutpostResolver
"
    )
}

/// The physical resource id the stack reports for one declared resource, checked to be an
/// identifier Route 53 Resolver MINTED rather than one CloudFormation's naming rules computed:
/// the prefix that service uses for the resource, followed by lower-case hexadecimal.
fn minted_id(
    case: &str,
    physical_ids: &BTreeMap<String, String>,
    logical_id: &str,
    prefix: &str,
    reported: &str,
) -> String {
    let id = physical_ids.get(logical_id).cloned().unwrap_or_else(|| {
        panic!("case {case:?}: no physical resource id for {logical_id:?} in {reported}")
    });
    let Some(suffix) = id.strip_prefix(prefix) else {
        panic!(
            "case {case:?}: expected {logical_id:?} to report an id prefixed {prefix:?}, got \
             {id:?}"
        )
    };
    assert!(
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "case {case:?}: expected {logical_id:?} to report {prefix:?} and lower-case hexadecimal, \
         got {id:?}"
    );
    id
}

/// Assert one output carries exactly `expected`.
fn assert_output(case: &str, outputs: &BTreeMap<String, String>, key: &str, expected: &str) {
    assert_eq!(
        outputs.get(key).map(String::as_str),
        Some(expected),
        "case {case:?}: expected output {key:?} to be {expected:?}, got {:?}",
        outputs.get(key)
    );
}

/// Every row: the stack deploys, the ids it reports for its Route 53 Resolver resources are the
/// ones that service minted, each resource's own read resolves what the template configured,
/// and deleting the stack takes every one of them away again.
#[tokio::test]
async fn a_stack_provisions_the_resolver_configurations_its_template_declares() {
    let router = build_router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let stack_name = format!("resolver-configurations-{index}");
        // The Outpost the row's Resolver-on-Outpost is racked in, in the row's own Region.
        let outpost_arn = rack_outpost(&router, region, &format!("outpost-{index}")).await;
        let template = (row.template)(row, &outpost_arn);

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", &stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let described =
            stack_reporting(&router, case, region, &stack_name, "CREATE_COMPLETE").await;
        let (status, resources) = cloudformation(
            &router,
            region,
            "DescribeStackResources",
            &[("StackName", &stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with \
             body {resources}"
        );
        let physical_ids = physical_ids_of(&resources);
        let outputs = outputs_of(&described);

        // The QUERY LOGGING CONFIGURATION: its id is Route 53 Resolver's, and that service
        // resolves it to the configuration the template declared.
        let config_id = minted_id(
            case,
            &physical_ids,
            "QueryLogging",
            QUERY_LOG_CONFIG_ID_PREFIX,
            &resources,
        );
        assert_output(case, &outputs, "QueryLoggingId", &config_id);
        let expected_destination = format!("arn:aws:s3:::{}", row.bucket);
        let config = resolver_reporting(
            &router,
            case,
            region,
            "GetResolverQueryLogConfig",
            &json!({ "ResolverQueryLogConfigId": config_id }),
            Awaited {
                shape: "ResolverQueryLogConfig",
                member: "Status",
                expected: "CREATED",
            },
        )
        .await;
        assert_eq!(
            config.get("Name").and_then(Value::as_str),
            Some(row.query_log_name),
            "case {case:?}: expected the declared Name {:?}, got {config}",
            row.query_log_name
        );
        assert_eq!(
            config.get("DestinationArn").and_then(Value::as_str),
            Some(expected_destination.as_str()),
            "case {case:?}: expected the destination {expected_destination:?} the template built \
             from the bucket it declared, got {config}"
        );
        // The ARN the stack publishes for the resource is the one that service minted for it.
        assert_output(
            case,
            &outputs,
            "QueryLoggingArn",
            config
                .get("Arn")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );

        // Its ASSOCIATION: its own minted id, naming the configuration the stack created and
        // the VPC the declaration states.
        let association_id = minted_id(
            case,
            &physical_ids,
            "QueryLoggingAssociation",
            QUERY_LOG_ASSOCIATION_ID_PREFIX,
            &resources,
        );
        assert_output(case, &outputs, "AssociationId", &association_id);
        let association = resolver_reporting(
            &router,
            case,
            region,
            "GetResolverQueryLogConfigAssociation",
            &json!({ "ResolverQueryLogConfigAssociationId": association_id }),
            Awaited {
                shape: "ResolverQueryLogConfigAssociation",
                member: "Status",
                expected: "ACTIVE",
            },
        )
        .await;
        assert_eq!(
            association
                .get("ResolverQueryLogConfigId")
                .and_then(Value::as_str),
            Some(config_id.as_str()),
            "case {case:?}: expected the association to name the configuration {config_id:?}, \
             got {association}"
        );
        assert_eq!(
            association.get("ResourceId").and_then(Value::as_str),
            Some(row.vpc_id),
            "case {case:?}: expected the association to name the VPC {:?}, got {association}",
            row.vpc_id
        );

        // The per-VPC AUTODEFINED-REVERSE setting: the stack reports the id that service holds
        // the VPC's configuration under, and the setting settles where the declaration asked.
        let reverse_id = minted_id(
            case,
            &physical_ids,
            "ReverseLookups",
            RESOLVER_CONFIG_ID_PREFIX,
            &resources,
        );
        assert_output(case, &outputs, "ReverseLookupsId", &reverse_id);
        let reverse = resolver_reporting(
            &router,
            case,
            region,
            "GetResolverConfig",
            &json!({ "ResourceId": row.vpc_id }),
            Awaited {
                shape: "ResolverConfig",
                member: "AutodefinedReverse",
                expected: row.settled_autodefined_reverse,
            },
        )
        .await;
        assert_eq!(
            reverse.get("Id").and_then(Value::as_str),
            Some(reverse_id.as_str()),
            "case {case:?}: expected the VPC's configuration to be the one the stack reports \
             ({reverse_id:?}), got {reverse}"
        );

        // The per-VPC DNSSEC setting: declaring the resource turns validation on.
        let dnssec_id = minted_id(
            case,
            &physical_ids,
            "Dnssec",
            DNSSEC_CONFIG_ID_PREFIX,
            &resources,
        );
        assert_output(case, &outputs, "DnssecId", &dnssec_id);
        let dnssec = resolver_reporting(
            &router,
            case,
            region,
            "GetResolverDnssecConfig",
            &json!({ "ResourceId": row.vpc_id }),
            Awaited {
                shape: "ResolverDNSSECConfig",
                member: "ValidationStatus",
                expected: "ENABLED",
            },
        )
        .await;
        assert_eq!(
            dnssec.get("Id").and_then(Value::as_str),
            Some(dnssec_id.as_str()),
            "case {case:?}: expected the VPC's DNSSEC configuration to be the one the stack \
             reports ({dnssec_id:?}), got {dnssec}"
        );

        // The Resolver on an OUTPOST: its minted id, and the placement the template declared.
        let outpost_id = minted_id(
            case,
            &physical_ids,
            "OutpostResolver",
            OUTPOST_RESOLVER_ID_PREFIX,
            &resources,
        );
        assert_output(case, &outputs, "OutpostResolverId", &outpost_id);
        let outpost = resolver_reporting(
            &router,
            case,
            region,
            "GetOutpostResolver",
            &json!({ "Id": outpost_id }),
            Awaited {
                shape: "OutpostResolver",
                member: "Status",
                expected: "OPERATIONAL",
            },
        )
        .await;
        assert_eq!(
            outpost.get("OutpostArn").and_then(Value::as_str),
            Some(outpost_arn.as_str()),
            "case {case:?}: expected the declared Outpost, got {outpost}"
        );
        assert_eq!(
            outpost
                .get("PreferredInstanceType")
                .and_then(Value::as_str),
            Some(row.instance_type),
            "case {case:?}: expected the declared instance type {:?}, got {outpost}",
            row.instance_type
        );
        assert_eq!(
            outpost.get("InstanceCount").and_then(Value::as_i64),
            Some(row.expected_instance_count),
            "case {case:?}: expected the declared instance count {}, got {outpost}",
            row.expected_instance_count
        );

        // Deleting the stack takes every resource it created away in the owning service, and
        // puts the two per-VPC settings back where that service reports them without a
        // resource: autodefined reverse is enabled by default, and DNSSEC validation is off.
        let (status, body) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", &stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        for (operation, member, id) in [
            (
                "GetResolverQueryLogConfigAssociation",
                "ResolverQueryLogConfigAssociationId",
                association_id.as_str(),
            ),
            (
                "GetResolverQueryLogConfig",
                "ResolverQueryLogConfigId",
                config_id.as_str(),
            ),
        ] {
            let deadline = Instant::now() + SETTLE_DEADLINE;
            loop {
                let (status, gone) =
                    route53resolver(&router, region, operation, &json!({ member: id })).await;
                if status == 400 {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected {operation} to stop resolving {id:?} once the stack \
                     deleted the resource, still got {status} with body {gone}"
                );
                tokio::time::sleep(LOOK_AGAIN_AFTER).await;
            }
        }
        // The Resolver on an Outpost is gone when its read answers carrying NO `OutpostResolver`
        // member, which is how that service reports an id it holds none under.
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, gone) = route53resolver(
                &router,
                region,
                "GetOutpostResolver",
                &json!({ "Id": outpost_id }),
            )
            .await;
            if status == 200 && gone.get("OutpostResolver").is_none_or(Value::is_null) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected GetOutpostResolver to report no Resolver for \
                 {outpost_id:?} once the stack deleted it, still got {status} with body {gone}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
        resolver_reporting(
            &router,
            case,
            region,
            "GetResolverConfig",
            &json!({ "ResourceId": row.vpc_id }),
            Awaited {
                shape: "ResolverConfig",
                member: "AutodefinedReverse",
                expected: "ENABLED",
            },
        )
        .await;
        resolver_reporting(
            &router,
            case,
            region,
            "GetResolverDnssecConfig",
            &json!({ "ResourceId": row.vpc_id }),
            Awaited {
                shape: "ResolverDNSSECConfig",
                member: "ValidationStatus",
                expected: "DISABLED",
            },
        )
        .await;
    }
}
