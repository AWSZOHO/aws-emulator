// SPDX-License-Identifier: CC0-1.0

//! What CloudFormation does to the Amazon Route 53 resources a stack ALREADY has when the
//! template that declares them changes, and what it sends Route 53 for an alias record set the
//! template states the short way.
//!
//! Two rules are under test, one per section:
//!
//! * **Where a resource type publishes a property as OPTIONAL while the API member it maps onto
//!   is required, the resource handler supplies that member's documented default before calling
//!   the owning service.** `AWS::Route53::RecordSet`'s `AliasTarget` publishes
//!   `EvaluateTargetHealth` as optional, while `AliasTarget$EvaluateTargetHealth` is `@required`
//!   with `@default: false` — so a declaration that leaves it out deploys, and the zone ends up
//!   holding the alias with that default, while one that states it keeps the value it states.
//! * **A changed declaration of a Route 53 resource is applied to the resource that exists,
//!   through the call Route 53 publishes for changing that setting on a live one, so the
//!   resource keeps the identity every reference to it resolves to and the stack reaches
//!   `UPDATE_COMPLETE`.** A record set and every record set a group holds are an `UPSERT` change
//!   batch (and a group entry the declaration drops is `DELETE`d from the zone); a hosted zone's
//!   comment is `UpdateHostedZoneComment`; and the tags of a zone and of a health check are
//!   `ChangeTagsForResource`, which both adds and removes.
//!
//! Each section's rows differ along what its rule generalises over: whether and how the
//! declaration states the defaulted member, and which kind of change the update makes (a value,
//! a TTL, a member of a group, a comment, a tag added, re-valued or dropped).
//!
//! Driven over the two services' own wires — CloudFormation's awsQuery and Route 53's restXml —
//! because the rules are about what one service sends the other, which no single-crate test can
//! see.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element and block readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{blocks_of, element, elements, form_encode, opt_element, outputs_of};

/// The Region every stack of this suite deploys in.
const REGION: &str = "us-east-1";

/// How long a stack is given to reach a terminal status. Generous: the stack's own clock-owed
/// span is a fraction of this, and the wait is for the CONDITION — the status no longer being
/// in progress — not for a span of time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll waits before looking at the stack again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The suffix of every status CloudFormation reports while an operation is still running.
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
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
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: this router runs with request authentication
/// off.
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

/// Read one Route 53 resource over its restXml wire.
async fn route53(router: &MultiServiceRouter, uri: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("route53.{REGION}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header("authorization", authorization("route53"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Look at the stack until its status is no longer one an operation is still running under, and
/// answer the `DescribeStacks` body that said so.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with(IN_PROGRESS) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack was still {reported:?} at the deadline: {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Deploy a template and answer the status the stack settled in, with the body that reported it.
async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> (String, String) {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    let described = settled_stack(router, case, stack).await;
    (
        opt_element(&described, "StackStatus").unwrap_or_default(),
        described,
    )
}

/// Submit a changed template for a stack that exists and answer the status it settled in, with
/// the body that reported it.
async fn redeploy(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> (String, String) {
    let (status, body) = cloudformation(
        router,
        "UpdateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    let described = settled_stack(router, case, stack).await;
    (
        opt_element(&described, "StackStatus").unwrap_or_default(),
        described,
    )
}

/// The reason each resource of the stack last reported, so a rolled-back stack says WHY in the
/// assertion that catches it rather than only that it rolled back.
async fn resource_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<(String, String)> {
    let (_, listed) = cloudformation(
        router,
        "DescribeStackEvents",
        &[("StackName", stack)],
    )
    .await;
    blocks_of(&listed, "member")
        .into_iter()
        .filter_map(|event| {
            let reason = opt_element(event, "ResourceStatusReason")?;
            Some((opt_element(event, "LogicalResourceId")?, reason))
        })
        .collect()
}

/// Every record set the zone holds, keyed by the pair Route 53 identifies one by inside a zone:
/// its name and its type.
async fn held_records(
    router: &MultiServiceRouter,
    case: &str,
    zone: &str,
) -> BTreeMap<(String, String), String> {
    let (status, listed) = route53(
        router,
        &format!("/2013-04-01/hostedzone/{zone}/rrset?maxitems=100"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListResourceRecordSets, got {status} with {listed}"
    );
    blocks_of(&listed, "ResourceRecordSet")
        .into_iter()
        .map(|record| {
            (
                (element(record, "Name"), element(record, "Type")),
                record.to_string(),
            )
        })
        .collect()
}

/// The zone id a stack publishes as its `ZoneId` output, which is what its `Ref` to the hosted
/// zone resolved to.
fn zone_id_of(case: &str, described: &str) -> String {
    outputs_of(described)
        .get("ZoneId")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack reports no ZoneId output: {described}"))
}

// ---------------------------------------------------------------------------
// An alias record set deploys whether or not it states EvaluateTargetHealth
// ---------------------------------------------------------------------------

/// One row of the alias table: how the declaration writes `AliasTarget.EvaluateTargetHealth`,
/// and the value Route 53 must then hold for the alias.
struct AliasRow {
    case: &'static str,
    /// What the declaration states for the member, or `None` for the common short form that
    /// leaves it out altogether.
    declared: Option<Value>,
    held: &'static str,
}

/// The rows: the member left out, stated as each of the two booleans, and stated as the TEXT a
/// template may write a boolean as.
fn alias_rows() -> Vec<AliasRow> {
    vec![
        AliasRow {
            case: "the short form, with no EvaluateTargetHealth at all",
            declared: None,
            held: "false",
        },
        AliasRow {
            case: "stated true",
            declared: Some(json!(true)),
            held: "true",
        },
        AliasRow {
            case: "stated false",
            declared: Some(json!(false)),
            held: "false",
        },
        AliasRow {
            case: "stated as the text a template may write a boolean as",
            declared: Some(json!("true")),
            held: "true",
        },
    ]
}

/// Every row: the stack reaches `CREATE_COMPLETE` and the alias record set exists in the zone,
/// carrying the value the declaration stated or the member's own default where it stated none —
/// for an alias declared as a resource of its own and for one declared as an entry of a group,
/// which are the same property document in both places.
#[tokio::test]
async fn an_alias_record_set_deploys_without_stating_evaluate_target_health() {
    let router = build_router();
    for (index, row) in alias_rows().into_iter().enumerate() {
        let case = row.case;
        let stack = format!("route53-alias-default-{index}");
        let zone_name = format!("alias-{index}.example.");
        let target = format!("target.{zone_name}");
        let alias_name = format!("alias.{zone_name}");
        let grouped = format!("grouped.{zone_name}");

        let mut alias_target = json!({
            "DNSName": target,
            "HostedZoneId": { "Ref": "Zone" }
        });
        if let Some(declared) = row.declared.clone() {
            alias_target
                .as_object_mut()
                .expect("an object")
                .insert("EvaluateTargetHealth".to_string(), declared);
        }
        let template = json!({
            "Resources": {
                "Zone": { "Type": "AWS::Route53::HostedZone", "Properties": { "Name": zone_name } },
                "Target": {
                    "Type": "AWS::Route53::RecordSet",
                    "Properties": {
                        "HostedZoneId": { "Ref": "Zone" },
                        "Name": target,
                        "Type": "A",
                        "TTL": "60",
                        "ResourceRecords": ["192.0.2.10"]
                    }
                },
                "Alias": {
                    "Type": "AWS::Route53::RecordSet",
                    "Properties": {
                        "HostedZoneId": { "Ref": "Zone" },
                        "Name": alias_name,
                        "Type": "A",
                        "AliasTarget": alias_target.clone()
                    }
                },
                "Group": {
                    "Type": "AWS::Route53::RecordSetGroup",
                    "Properties": {
                        "HostedZoneId": { "Ref": "Zone" },
                        "RecordSets": [{
                            "Name": grouped,
                            "Type": "A",
                            "AliasTarget": alias_target.clone()
                        }]
                    }
                }
            },
            "Outputs": { "ZoneId": { "Value": { "Ref": "Zone" } } }
        })
        .to_string();

        let (status, described) = deploy(&router, case, &stack, &template).await;
        assert_eq!(
            status,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {status:?} with \
             reasons {:?}",
            resource_reasons(&router, &stack).await
        );

        let zone = zone_id_of(case, &described);
        let held = held_records(&router, case, &zone).await;
        for (what, name) in [("the alias resource", &alias_name), ("the group entry", &grouped)] {
            let record = held
                .get(&(name.clone(), "A".to_string()))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the zone holds no A record for {what} {name:?}: {held:?}")
                });
            assert_eq!(
                opt_element(record, "EvaluateTargetHealth").as_deref(),
                Some(row.held),
                "case {case:?}: expected {what} to carry EvaluateTargetHealth {:?}, got {record}",
                row.held
            );
            assert_eq!(
                opt_element(record, "DNSName").as_deref(),
                Some(target.as_str()),
                "case {case:?}: expected {what} to alias {target:?}, got {record}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A changed record set and a changed group are applied in place
// ---------------------------------------------------------------------------

/// One row of the record-change table: what the update changes about the record set the stack
/// already has, and what the zone must then hold for it.
struct RecordRow {
    case: &'static str,
    /// The properties the first deployment declares for `Rec`, beside its zone and its name.
    before: fn() -> Value,
    /// The properties the second one declares for it.
    after: fn() -> Value,
    /// The record type the record set ends up with, and the values and TTL the zone must report.
    held_type: &'static str,
    held_values: &'static [&'static str],
    held_ttl: &'static str,
}

/// The rows: the values alone, the TTL alone, the number of values, and the record's TYPE —
/// which is a different record set of the same name, so what the stack owns moves with it.
const RECORD_ROWS: &[RecordRow] = &[
    RecordRow {
        case: "the values",
        before: || json!({ "Type": "A", "TTL": "300", "ResourceRecords": ["192.0.2.1"] }),
        after: || json!({ "Type": "A", "TTL": "300", "ResourceRecords": ["192.0.2.2"] }),
        held_type: "A",
        held_values: &["192.0.2.2"],
        held_ttl: "300",
    },
    RecordRow {
        case: "the TTL",
        before: || json!({ "Type": "A", "TTL": "300", "ResourceRecords": ["192.0.2.1"] }),
        after: || json!({ "Type": "A", "TTL": "60", "ResourceRecords": ["192.0.2.1"] }),
        held_type: "A",
        held_values: &["192.0.2.1"],
        held_ttl: "60",
    },
    RecordRow {
        case: "how many values the record carries",
        before: || json!({ "Type": "A", "TTL": "300", "ResourceRecords": ["192.0.2.1"] }),
        after: || {
            json!({
                "Type": "A",
                "TTL": "300",
                "ResourceRecords": ["192.0.2.3", "192.0.2.4", "192.0.2.5"]
            })
        },
        held_type: "A",
        held_values: &["192.0.2.3", "192.0.2.4", "192.0.2.5"],
        held_ttl: "300",
    },
    RecordRow {
        case: "the record type",
        before: || json!({ "Type": "A", "TTL": "300", "ResourceRecords": ["192.0.2.1"] }),
        after: || {
            json!({ "Type": "TXT", "TTL": "300", "ResourceRecords": ["\"moved\""] })
        },
        held_type: "TXT",
        held_values: &["\"moved\""],
        held_ttl: "300",
    },
];

/// Every row: the update reaches `UPDATE_COMPLETE`, the zone holds the record set the new
/// declaration states, and a record set the stack no longer declares is gone from the zone — for
/// an `AWS::Route53::RecordSet` and for the entries of an `AWS::Route53::RecordSetGroup` alike.
#[tokio::test]
async fn a_changed_record_set_and_group_are_applied_in_place() {
    let router = build_router();
    for (index, row) in RECORD_ROWS.iter().enumerate() {
        let case = row.case;
        let stack = format!("route53-record-update-{index}");
        let zone_name = format!("records-{index}.example.");
        let record = format!("rec.{zone_name}");
        let kept = format!("kept.{zone_name}");
        let dropped = format!("dropped.{zone_name}");
        let joined = format!("joined.{zone_name}");

        let template = |properties: Value, entries: Value| {
            let mut declared = properties;
            let object = declared.as_object_mut().expect("an object");
            object.insert("HostedZoneId".to_string(), json!({ "Ref": "Zone" }));
            object.insert("Name".to_string(), json!(record));
            json!({
                "Resources": {
                    "Zone": {
                        "Type": "AWS::Route53::HostedZone",
                        "Properties": { "Name": zone_name }
                    },
                    "Rec": { "Type": "AWS::Route53::RecordSet", "Properties": declared },
                    "Grp": {
                        "Type": "AWS::Route53::RecordSetGroup",
                        "Properties": {
                            "HostedZoneId": { "Ref": "Zone" },
                            "RecordSets": entries
                        }
                    }
                },
                "Outputs": { "ZoneId": { "Value": { "Ref": "Zone" } } }
            })
            .to_string()
        };

        let before = template(
            (row.before)(),
            json!([
                { "Name": kept, "Type": "A", "TTL": "300", "ResourceRecords": ["198.51.100.1"] },
                { "Name": dropped, "Type": "A", "TTL": "300", "ResourceRecords": ["198.51.100.2"] }
            ]),
        );
        let (status, described) = deploy(&router, case, &stack, &before).await;
        assert_eq!(
            status,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {status:?} with \
             reasons {:?}",
            resource_reasons(&router, &stack).await
        );
        let zone = zone_id_of(case, &described);

        let after = template(
            (row.after)(),
            json!([
                { "Name": kept, "Type": "A", "TTL": "60", "ResourceRecords": ["198.51.100.9"] },
                { "Name": joined, "Type": "TXT", "TTL": "300", "ResourceRecords": ["\"new\""] }
            ]),
        );
        let (status, _) = redeploy(&router, case, &stack, &after).await;
        assert_eq!(
            status,
            "UPDATE_COMPLETE",
            "case {case:?}: expected the update to reach UPDATE_COMPLETE, got {status:?} with \
             reasons {:?}",
            resource_reasons(&router, &stack).await
        );

        let held = held_records(&router, case, &zone).await;

        // The record set the resource owns carries what the new declaration states.
        let changed = held
            .get(&(record.clone(), row.held_type.to_string()))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the zone holds no {} record for {record:?}: {held:?}",
                    row.held_type
                )
            });
        let held_values: Vec<String> =
            row.held_values.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            elements(changed, "Value"),
            held_values,
            "case {case:?}: expected the record's values to be {held_values:?}, got {changed}"
        );
        assert_eq!(
            opt_element(changed, "TTL").as_deref(),
            Some(row.held_ttl),
            "case {case:?}: expected the record's TTL to be {:?}, got {changed}",
            row.held_ttl
        );
        // ...and where the change moved the record's TYPE, the record set the stack used to own
        // is no longer in the zone: it is not left behind beside the one that replaced it.
        if row.held_type != "A" {
            assert!(
                !held.contains_key(&(record.clone(), "A".to_string())),
                "case {case:?}: expected the record set the stack no longer declares to be gone \
                 from the zone, got {held:?}"
            );
        }

        // The group's surviving entry carries its new values, the entry it gained is there, and
        // the entry it dropped is gone.
        let survivor = held
            .get(&(kept.clone(), "A".to_string()))
            .unwrap_or_else(|| panic!("case {case:?}: the zone holds no {kept:?}: {held:?}"));
        assert_eq!(
            elements(survivor, "Value"),
            vec!["198.51.100.9".to_string()],
            "case {case:?}: expected the kept group entry to carry its new value, got {survivor}"
        );
        assert_eq!(
            opt_element(survivor, "TTL").as_deref(),
            Some("60"),
            "case {case:?}: expected the kept group entry to carry its new TTL, got {survivor}"
        );
        assert!(
            held.contains_key(&(joined.clone(), "TXT".to_string())),
            "case {case:?}: expected the entry the group gained to be in the zone, got {held:?}"
        );
        assert!(
            !held.contains_key(&(dropped.clone(), "A".to_string())),
            "case {case:?}: expected the entry the group dropped to be gone from the zone, got \
             {held:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A changed zone comment and changed health-check tags are applied in place
// ---------------------------------------------------------------------------

/// One row of the zone-and-health-check table: the comment and the tag set each deployment
/// declares, and the tags the health check must end up carrying.
struct ZoneRow {
    case: &'static str,
    comment_before: &'static str,
    comment_after: &'static str,
    tags_before: &'static [(&'static str, &'static str)],
    tags_after: &'static [(&'static str, &'static str)],
}

/// The rows: a tag added, a tag re-valued, a tag dropped, and all three at once beside a comment
/// that is cleared rather than re-worded.
const ZONE_ROWS: &[ZoneRow] = &[
    ZoneRow {
        case: "a tag added",
        comment_before: "before",
        comment_after: "after",
        tags_before: &[("Owner", "platform")],
        tags_after: &[("Owner", "platform"), ("Tier", "gold")],
    },
    ZoneRow {
        case: "a tag re-valued",
        comment_before: "before",
        comment_after: "after",
        tags_before: &[("Owner", "platform")],
        tags_after: &[("Owner", "networking")],
    },
    ZoneRow {
        case: "a tag dropped",
        comment_before: "before",
        comment_after: "after",
        tags_before: &[("Owner", "platform"), ("Temporary", "yes")],
        tags_after: &[("Owner", "platform")],
    },
    ZoneRow {
        case: "one added, one re-valued, one dropped, and the comment cleared",
        comment_before: "before",
        comment_after: "",
        tags_before: &[("Owner", "platform"), ("Temporary", "yes")],
        tags_after: &[("Owner", "networking"), ("Tier", "gold")],
    },
];

/// One declared tag list as the type's `HealthCheckTags` property states it.
fn declared_tags(tags: &[(&str, &str)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// Every row: the update reaches `UPDATE_COMPLETE`, the zone reports the comment the new
/// declaration states, and the health check carries exactly the tags that declaration gives it —
/// the ones it adds and re-values written, the ones it no longer states taken away — while
/// keeping the id the stack published for it.
#[tokio::test]
async fn a_changed_zone_comment_and_health_check_tags_are_applied_in_place() {
    let router = build_router();
    for (index, row) in ZONE_ROWS.iter().enumerate() {
        let case = row.case;
        let stack = format!("route53-zone-update-{index}");
        let zone_name = format!("zones-{index}.example.");

        let template = |comment: &str, tags: &[(&str, &str)], threshold: u32| {
            json!({
                "Resources": {
                    "Zone": {
                        "Type": "AWS::Route53::HostedZone",
                        "Properties": {
                            "Name": zone_name,
                            "HostedZoneConfig": { "Comment": comment }
                        }
                    },
                    "HC": {
                        "Type": "AWS::Route53::HealthCheck",
                        "Properties": {
                            "HealthCheckConfig": {
                                "Type": "HTTP",
                                "FullyQualifiedDomainName": format!("hc.{zone_name}"),
                                "Port": 80,
                                "ResourcePath": "/health",
                                "FailureThreshold": threshold
                            },
                            "HealthCheckTags": declared_tags(tags)
                        }
                    }
                },
                "Outputs": {
                    "ZoneId": { "Value": { "Ref": "Zone" } },
                    "CheckId": { "Value": { "Ref": "HC" } }
                }
            })
            .to_string()
        };

        let (status, described) = deploy(
            &router,
            case,
            &stack,
            &template(row.comment_before, row.tags_before, 3),
        )
        .await;
        assert_eq!(
            status,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {status:?} with \
             reasons {:?}",
            resource_reasons(&router, &stack).await
        );
        let zone = zone_id_of(case, &described);
        let check = outputs_of(&described)
            .get("CheckId")
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the stack reports no CheckId output: {described}")
            });

        let (status, updated) = redeploy(
            &router,
            case,
            &stack,
            &template(row.comment_after, row.tags_after, 5),
        )
        .await;
        assert_eq!(
            status,
            "UPDATE_COMPLETE",
            "case {case:?}: expected the update to reach UPDATE_COMPLETE, got {status:?} with \
             reasons {:?}",
            resource_reasons(&router, &stack).await
        );

        // The resources kept the identities the stack published for them: nothing was replaced.
        assert_eq!(
            outputs_of(&updated).get("ZoneId"),
            Some(&zone),
            "case {case:?}: expected the zone to keep its id, got {updated}"
        );
        assert_eq!(
            outputs_of(&updated).get("CheckId"),
            Some(&check),
            "case {case:?}: expected the health check to keep its id, got {updated}"
        );

        // Route 53 reports the comment the new declaration states.
        let (status, reported) = route53(&router, &format!("/2013-04-01/hostedzone/{zone}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetHostedZone, got {status} with {reported}"
        );
        assert_eq!(
            opt_element(&reported, "Comment").unwrap_or_default(),
            row.comment_after,
            "case {case:?}: expected the zone's comment to be {:?}, got {reported}",
            row.comment_after
        );

        // ...and the health check carries the configuration and the tags it now declares.
        let (status, held_check) =
            route53(&router, &format!("/2013-04-01/healthcheck/{check}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetHealthCheck, got {status} with {held_check}"
        );
        assert_eq!(
            opt_element(&held_check, "FailureThreshold").as_deref(),
            Some("5"),
            "case {case:?}: expected the health check to carry its new FailureThreshold, got \
             {held_check}"
        );
        let (status, held_tags) = route53(
            &router,
            &format!("/2013-04-01/tags/healthcheck/{check}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListTagsForResource, got {status} with \
             {held_tags}"
        );
        let carried: BTreeMap<String, String> = blocks_of(&held_tags, "Tag")
            .into_iter()
            .map(|tag| (element(tag, "Key"), element(tag, "Value")))
            .collect();
        for (key, value) in row.tags_after {
            assert_eq!(
                carried.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the health check to carry {key:?}={value:?}, got \
                 {carried:?}"
            );
        }
        for (key, _) in row.tags_before {
            if row.tags_after.iter().any(|(wanted, _)| wanted == key) {
                continue;
            }
            assert!(
                !carried.contains_key(*key),
                "case {case:?}: expected the tag {key:?} the declaration dropped to be gone from \
                 the health check, got {carried:?}"
            );
        }
    }
}
