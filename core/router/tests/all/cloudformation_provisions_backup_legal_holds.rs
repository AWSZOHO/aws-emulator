// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares `AWS::Backup::LegalHold` really places the hold in AWS
//! Backup, and the identity the stack hands back is the one that service answers to — and
//! deleting the stack RELEASES the hold there rather than leaving it in force.
//!
//! The rule under test: **a resource type AWS publishes for a service this emulator ships is
//! admitted by the template's type registry and created, when a stack declares it, in the service
//! that OWNS it, through that service's own public API, under the identifier that type's
//! published return values define — so the handle a stack's output carries is one
//! `backup get-legal-hold` resolves to the resource the template declared, the removal a stack
//! deletion asks for is the one that service publishes for the resource, and a declaration that
//! service REFUSES fails its resource and rolls the stack back with that service's own
//! sentence.** Two crates have to agree for that to hold (CloudFormation makes the call, AWS
//! Backup serves it), so the suite lives here rather than in either crate.
//!
//! The rows differ along what the rule generalises over: how the declaration selects the recovery
//! points the hold is placed on (every vault, one named vault, a resource identifier, a date
//! range), which optional members it states (a tag set in either spelling, the window a released
//! hold's record is kept for), the Region deployed in, both template spellings, which intrinsic an
//! output reads the resource with (`Ref`, `Fn::GetAtt`), and — for the refusals — which of AWS
//! Backup's own validations the declaration breaks.
//!
//! Every expected value is computed here from what the row declares, never read back out of the
//! answer being checked, except the `LegalHoldId` AWS Backup MINTS, which is checked for its FORM
//! and then against what that service resolves.
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cfn_pipes_pipe_stabilisation_failure_class::CREATE_FAILED;
use crate::query_wire::{
    elements, form_encode, is_minted_uuid, members_of, opt_element, outputs_of, physical_ids_of,
};

/// How long a wait for a condition may run before the suite calls it a failure. What is waited
/// for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses, the hold in the state the
/// stack's deletion left it in — and the deadline is only a safety net so a wait that will never
/// be satisfied still ends. It is far above every clock-owed span involved, so a loaded host
/// cannot decide the outcome, and nothing here is asserted about elapsed time.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The account id every ARN this emulator mints carries.
///
/// `pub(crate)` for the sibling suite whose subject is the COMPOSITE backup of a stack
/// ([`crate::backup_composite_stack_backup`]): it works with the same two services on one
/// engine, so it reads this suite's account id, emulator, CloudFormation wire and stack wait
/// rather than growing copies of them.
pub(crate) const ACCOUNT: &str = "000000000000";

/// The two terminal stack statuses the rows below expect. `CREATE_COMPLETE` is `pub(crate)`
/// for the reason [`ACCOUNT`] is.
pub(crate) const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The `LegalHoldStatus` a placed hold is in force in, and the one a cancellation leaves it in
/// (AWS Backup's own `LegalHoldStatus`: `CREATING | ACTIVE | CANCELING | CANCELED`).
const LEGAL_HOLD_ACTIVE: &str = "ACTIVE";
const LEGAL_HOLD_CANCELED: &str = "CANCELED";

/// The sentence AWS Backup words for a recovery-point selection whose date range reaches into the
/// future: "both values are required. Future DateTime values are not permitted" (the model's own
/// documentation for `DateRange`). It names the bound that broke the rule and nothing else of the
/// request.
const FUTURE_DATE_MESSAGE: &str = "Date Range Selection is invalid: To date can not be future date.";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
///
/// `pub(crate)` for the reason [`ACCOUNT`] is.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService::new(engine),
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
///
/// `pub(crate)` for the reason [`ACCOUNT`] is.
pub(crate) async fn cloudformation(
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

/// Read one AWS Backup resource over its restJson1 wire, signed for `region`: the `GET` and the
/// URI its model binds the read to.
async fn backup_get(router: &MultiServiceRouter, region: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("backup.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("backup", region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The ARN AWS Backup mints for one legal hold in `region`: the same total function of the Region
/// and the hold's identity both services compute it from.
fn legal_hold_arn(region: &str, id: &str) -> String {
    format!("arn:aws:backup:{region}:{ACCOUNT}:legal-hold:{id}")
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
///
/// `pub(crate)` for the reason [`ACCOUNT`] is.
pub(crate) async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks({stack_name}) must answer 200, got {status} with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `(logical id, reason)` of every resource whose create the stack recorded as FAILED, so an
/// assertion about a stack that did not reach the status it was expected to names WHY.
async fn failure_reasons(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> Vec<(String, String)> {
    let (_, events) = cloudformation(
        router,
        region,
        "DescribeStackEvents",
        &[("StackName", stack_name)],
    )
    .await;
    members_of(&events)
        .into_iter()
        .filter(|event| {
            elements(event, "ResourceStatus").first().map(String::as_str) == Some(CREATE_FAILED)
        })
        .map(|event| {
            (
                elements(event, "LogicalResourceId")
                    .first()
                    .cloned()
                    .unwrap_or_default(),
                elements(event, "ResourceStatusReason")
                    .first()
                    .cloned()
                    .unwrap_or_default(),
            )
        })
        .collect()
}

/// The hold AWS Backup reports for `id`, once its status is `expected` or [`TERMINAL_DEADLINE`]
/// passes: the hold's record, read through `GetLegalHold`.
async fn held_until(
    router: &MultiServiceRouter,
    region: &str,
    id: &str,
    expected: &str,
) -> (u16, Value) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, hold) = backup_get(router, region, &format!("/legal-holds/{id}")).await;
        let reached = hold.get("Status").and_then(Value::as_str).unwrap_or_default();
        if status != 200 || reached == expected || Instant::now() >= deadline {
            return (status, hold);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The tags AWS Backup holds on one resource, read by the ARN its tagging calls address it by.
async fn held_tags(router: &MultiServiceRouter, region: &str, arn: &str) -> BTreeMap<String, String> {
    let (status, answered) = backup_get(router, region, &format!("/tags/{arn}")).await;
    assert_eq!(
        status, 200,
        "ListTags({arn}) must answer 200, got {status} with body {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// One LEGAL HOLD row: a template, and what AWS Backup must then hold.
struct Row {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    title: &'static str,
    description: &'static str,
    /// The vault names the declaration's selection carries, which the hold records as declared.
    vault_names: Option<Value>,
    /// The tags the declaration asks the hold to carry, beside the ones CloudFormation
    /// propagates to every resource it creates.
    declared_tags: &'static [(&'static str, &'static str)],
    /// The output keys the row's template declares, each read back and compared.
    outputs: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        // A hold over every vault, declared in JSON with the tag LIST the type publishes, reading
        // its identity with `Ref` and the rest with `Fn::GetAtt`.
        Row {
            case: "a hold over every vault, with the type's tag list, in JSON",
            region: "us-east-1",
            stack_name: "legal-hold-account-wide",
            template: || {
                json!({
                    "Resources": {
                        "Hold": {
                            "Type": "AWS::Backup::LegalHold",
                            "Properties": {
                                "Title": "quarterly audit",
                                "Description": "held for the quarterly audit",
                                "RecoveryPointSelection": {"VaultNames": ["*"]},
                                "Tags": [{"Key": "Owner", "Value": "legal"}]
                            }
                        }
                    },
                    "Outputs": {
                        "HoldRef": {"Value": {"Ref": "Hold"}},
                        "HoldId": {"Value": {"Fn::GetAtt": ["Hold", "LegalHoldId"]}},
                        "HoldArn": {"Value": {"Fn::GetAtt": ["Hold", "LegalHoldArn"]}},
                        "HoldConventionalArn": {"Value": {"Fn::GetAtt": ["Hold", "Arn"]}},
                        "HoldStatus": {"Value": {"Fn::GetAtt": ["Hold", "Status"]}}
                    }
                })
                .to_string()
            },
            title: "quarterly audit",
            description: "held for the quarterly audit",
            vault_names: Some(json!(["*"])),
            declared_tags: &[("Owner", "legal")],
            outputs: &["HoldRef", "HoldId", "HoldArn", "HoldConventionalArn", "HoldStatus"],
        },
        // A hold narrowed to one named vault and one resource, over a past date range, declared
        // in YAML with the record window a released hold is kept for and no tags of its own.
        Row {
            case: "a hold over one vault, one resource and a date range, in YAML",
            region: "us-west-2",
            stack_name: "legal-hold-date-ranged",
            template: || {
                [
                    "Resources:",
                    "  Hold:",
                    "    Type: AWS::Backup::LegalHold",
                    "    Properties:",
                    "      Title: litigation hold",
                    "      Description: held while the matter is open",
                    "      RetainRecordUntilDays: 30",
                    "      RecoveryPointSelection:",
                    "        VaultNames:",
                    "          - audited-vault",
                    "        ResourceIdentifiers:",
                    "          - arn:aws:ec2:us-west-2:000000000000:volume/vol-0123456789abcdef0",
                    "        DateRange:",
                    "          FromDate: '2020-01-01T00:00:00Z'",
                    "          ToDate: '2020-06-01T00:00:00Z'",
                    "Outputs:",
                    "  HoldRef:",
                    "    Value: !Ref Hold",
                    "  HoldArn:",
                    "    Value: !GetAtt Hold.LegalHoldArn",
                    "  HoldConventionalArn:",
                    "    Value: !GetAtt Hold.Arn",
                    "  HoldStatus:",
                    "    Value: !GetAtt Hold.Status",
                ]
                .join("\n")
            },
            title: "litigation hold",
            description: "held while the matter is open",
            vault_names: Some(json!(["audited-vault"])),
            declared_tags: &[],
            outputs: &["HoldRef", "HoldArn", "HoldConventionalArn", "HoldStatus"],
        },
        // A hold whose selection names resources alone, declared with the tag MAP spelling, in a
        // third Region.
        Row {
            case: "a hold selecting resources alone, with the tag map spelling",
            region: "eu-west-1",
            stack_name: "legal-hold-resource-scoped",
            template: || {
                json!({
                    "Resources": {
                        "Hold": {
                            "Type": "AWS::Backup::LegalHold",
                            "Properties": {
                                "Title": "one volume",
                                "Description": "held over a single protected resource",
                                "RecoveryPointSelection": {
                                    "ResourceIdentifiers": [
                                        "arn:aws:ec2:eu-west-1:000000000000:volume/vol-00ff"
                                    ]
                                },
                                "Tags": {"Owner": "legal", "Matter": "2024-17"}
                            }
                        }
                    },
                    "Outputs": {
                        "HoldArn": {"Value": {"Fn::GetAtt": ["Hold", "LegalHoldArn"]}},
                        "HoldConventionalArn": {"Value": {"Fn::GetAtt": ["Hold", "ARN"]}}
                    }
                })
                .to_string()
            },
            title: "one volume",
            description: "held over a single protected resource",
            vault_names: None,
            declared_tags: &[("Matter", "2024-17"), ("Owner", "legal")],
            outputs: &["HoldArn", "HoldConventionalArn"],
        },
    ]
}

/// A stack that declares a legal hold places it in AWS Backup under the identity that service
/// minted, publishes that identity and the values it decided, and RELEASES the hold there when
/// the stack is deleted.
#[tokio::test]
async fn a_declared_legal_hold_is_placed_in_aws_backup_and_released_with_the_stack() {
    let router = build_router();
    for row in rows() {
        let case = row.case;
        let region = row.region;
        let template = (row.template)();

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", row.stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        let (reached, described) = settled_stack(&router, region, row.stack_name).await;
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, the failures it \
             recorded were {:?} and it reported {described}",
            failure_reasons(&router, region, row.stack_name).await
        );

        let (status, resources) = cloudformation(
            &router,
            region,
            "DescribeStackResources",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with body \
             {resources}"
        );
        let physical_ids = physical_ids_of(&resources);
        let arn = physical_ids
            .get("Hold")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no physical id for \"Hold\" in {resources}"));
        // The identity is AWS Backup's to mint: `CreateLegalHold` takes none, so the stack
        // publishes the ARN that service answered rather than a name CloudFormation chose, and
        // the id inside it is the one that service minted.
        let id = arn.rsplit(':').next().unwrap_or_default().to_string();
        assert!(
            is_minted_uuid(&id),
            "case {case:?}: expected the physical id to carry the identity AWS Backup minted, got \
             {arn:?}"
        );
        assert_eq!(
            arn,
            legal_hold_arn(region, &id),
            "case {case:?}: expected the physical id to be the hold's own ARN, got {arn:?}"
        );

        // AWS Backup's own read resolves the handle the stack published to the hold the template
        // declared, in the state a placed hold is in force in.
        let (status, hold) = held_until(&router, region, &id, LEGAL_HOLD_ACTIVE).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLegalHold({id}) to answer 200, got {status} with body \
             {hold}"
        );
        for (member, expected) in [
            ("Title", row.title),
            ("Description", row.description),
            ("LegalHoldId", id.as_str()),
            ("LegalHoldArn", arn.as_str()),
            ("Status", LEGAL_HOLD_ACTIVE),
        ] {
            assert_eq!(
                hold.get(member).and_then(Value::as_str),
                Some(expected),
                "case {case:?}: expected {member} {expected:?} on the hold, got {hold}"
            );
        }
        assert_eq!(
            hold.get("RecoveryPointSelection")
                .and_then(|selection| selection.get("VaultNames"))
                .cloned(),
            row.vault_names,
            "case {case:?}: expected the declared vault names on the hold, got {hold}"
        );

        // The outputs publish what AWS Backup decided, not what the template guessed.
        let outputs = outputs_of(&described);
        for (key, expected) in [
            ("HoldRef", arn.as_str()),
            ("HoldId", id.as_str()),
            ("HoldArn", arn.as_str()),
            // Every name the type's ARN is published under answers the ARN AWS Backup minted:
            // the conventional `Arn` of a resource, and the upper-case `ARN` spelling of it,
            // are the SAME string as the `LegalHoldArn` the type publishes and as the identity
            // `Ref` returns — a `GetAtt` over one of them must not address another hold.
            ("HoldConventionalArn", arn.as_str()),
            ("HoldStatus", LEGAL_HOLD_ACTIVE),
        ] {
            if !row.outputs.contains(&key) {
                continue;
            }
            let published = outputs
                .get(key)
                .unwrap_or_else(|| panic!("case {case:?}: no output {key:?} in {outputs:?}"));
            assert_eq!(
                published, expected,
                "case {case:?}: expected the output {key} to be {expected:?}, got {published:?}"
            );
        }

        // The hold carries the tags its declaration asked for beside the three CloudFormation
        // records on every resource it creates.
        let held = held_tags(&router, region, &arn).await;
        for (key, value) in row.declared_tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key}={value} on the hold, got {held:?}"
            );
        }
        assert_eq!(
            held.get("aws:cloudformation:logical-id").map(String::as_str),
            Some("Hold"),
            "case {case:?}: expected CloudFormation's own logical-id tag on the hold, got {held:?}"
        );
        assert_eq!(
            held.get("aws:cloudformation:stack-name").map(String::as_str),
            Some(row.stack_name),
            "case {case:?}: expected CloudFormation's own stack-name tag on the hold, got {held:?}"
        );

        // Deleting the stack RELEASES the hold rather than deleting it: AWS Backup publishes no
        // delete for a hold, and a cancelled hold's record is kept, so the hold is still reported
        // — in the state a cancellation leaves it in.
        let (status, body) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (status, released) = held_until(&router, region, &id, LEGAL_HOLD_CANCELED).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the cancelled hold to stay readable, got {status} with body \
             {released}"
        );
        assert_eq!(
            released.get("Status").and_then(Value::as_str),
            Some(LEGAL_HOLD_CANCELED),
            "case {case:?}: expected the stack's deletion to release the hold, got {released}"
        );
        assert_eq!(
            released.get("LegalHoldId").and_then(Value::as_str),
            Some(id.as_str()),
            "case {case:?}: expected the released hold to keep its identity, got {released}"
        );
    }
}

/// One refused row: a declaration AWS Backup will not accept, the sentence it words for it, and
/// the body its answer carries.
struct RefusalRow {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    failed: &'static str,
    sentence: &'static str,
    /// The refused answer's own body as the provider logs it: the `Code` the condition carries,
    /// the `Context` it attributes itself to and its `Type`, each as JSON — `null` for a member
    /// that answer does not carry, since the field names are the provider's rather than the
    /// answer's.
    body: &'static str,
    /// The error SHAPE AWS Backup refused the create with, which the diagnostic names as the
    /// error code.
    error_shape: &'static str,
}

fn refusal_rows() -> Vec<RefusalRow> {
    vec![
        // The reported case: a date range whose end reaches into the future, which selects
        // recovery points that cannot exist.
        RefusalRow {
            case: "a hold whose date range ends in the future",
            region: "us-east-1",
            stack_name: "legal-hold-future-to-date",
            template: || {
                json!({
                    "Resources": {
                        "Hold": {
                            "Type": "AWS::Backup::LegalHold",
                            "Properties": {
                                "Title": "future window",
                                "Description": "held over a window that has not happened",
                                "RecoveryPointSelection": {
                                    "VaultNames": ["*"],
                                    "DateRange": {
                                        "FromDate": "2020-01-01T00:00:00Z",
                                        "ToDate": "2999-01-01T00:00:00Z"
                                    }
                                }
                            }
                        }
                    }
                })
                .to_string()
            },
            failed: "Hold",
            sentence: FUTURE_DATE_MESSAGE,
            body: "{\"Code\":\"ERROR_4124\",\"Context\":\"To date can not be future date\",\"Type\":null}",
            error_shape: "InvalidParameterValueException",
        },
        // The same rule one member along: a hold declared with no selection at all names no
        // recovery point, which is what a legal hold IS.
        RefusalRow {
            case: "a hold declared with no recovery-point selection",
            region: "us-west-2",
            stack_name: "legal-hold-no-selection",
            template: || {
                json!({
                    "Resources": {
                        "Hold": {
                            "Type": "AWS::Backup::LegalHold",
                            "Properties": {
                                "Title": "no selection",
                                "Description": "held over nothing at all"
                            }
                        }
                    }
                })
                .to_string()
            },
            failed: "Hold",
            sentence: "Missing Resource Selection.",
            // That condition carries no token of its own, and the provider still logs the body's
            // field names: a member the answer does not carry is `null`.
            body: "{\"Code\":null,\"Context\":null,\"Type\":null}",
            error_shape: "MissingParameterValueException",
        },
    ]
}

/// A declaration AWS Backup REFUSES fails the resource that declared it and rolls the stack back,
/// with that service's own sentence recorded against the failed resource — and no hold is left
/// behind in that service.
#[tokio::test]
async fn aws_backups_own_refusal_fails_the_hold_and_rolls_the_stack_back() {
    let router = build_router();
    for row in refusal_rows() {
        let case = row.case;
        let region = row.region;
        let template = (row.template)();

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", row.stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — the type is one a template may \
             declare — got {status} with body {body}"
        );

        let (reached, described) = settled_stack(&router, region, row.stack_name).await;
        assert_eq!(
            reached, ROLLBACK_COMPLETE,
            "case {case:?}: expected a refused create to roll the stack back, got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        let failed: Vec<(String, String)> = failure_reasons(&router, region, row.stack_name)
            .await
            .into_iter()
            .filter(|(logical_id, _)| logical_id == row.failed)
            .collect();
        assert!(
            !failed.is_empty(),
            "case {case:?}: expected a {CREATE_FAILED} event for {:?}, got none",
            row.failed
        );
        for (logical_id, reason) in &failed {
            assert!(
                reason.contains(row.sentence),
                "case {case:?}: expected the failure of {logical_id:?} to carry AWS Backup's own \
                 sentence {:?}, got {reason:?}",
                row.sentence
            );
            // What the provider's own SDK call raised: that service's sentence, the refused
            // answer's body, and the diagnostic naming the OPERATION that was refused and the
            // error shape it was refused with — semicolon-separated, and with no attempt count,
            // which this provider's client words none of.
            let frame = format!(
                "{} Response body: {} (Service: Backup; Operation: CreateLegalHold; Status Code: \
                 400; Error Code: {}; Request ID: ",
                row.sentence, row.body, row.error_shape
            );
            assert!(
                reason.contains(&frame),
                "case {case:?}: expected the failure of {logical_id:?} to carry {frame:?}, got \
                 {reason:?}"
            );
            assert!(
                !reason.contains("SDK Attempt Count"),
                "case {case:?}: expected no attempt count in the failure of {logical_id:?}, got \
                 {reason:?}"
            );
        }

        // Nothing was left in that service: the account holds no hold at all.
        let (status, listed) = backup_get(&router, region, "/legal-holds").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListLegalHolds to answer 200, got {status} with body {listed}"
        );
        let holds = listed
            .get("LegalHolds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            holds.is_empty(),
            "case {case:?}: expected AWS Backup to hold no legal hold, it reports {listed}"
        );
    }
}
