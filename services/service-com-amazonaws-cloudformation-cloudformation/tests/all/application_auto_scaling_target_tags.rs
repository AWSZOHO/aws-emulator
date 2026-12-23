// SPDX-License-Identifier: CC0-1.0

//! The tags an `AWS::ApplicationAutoScaling::ScalableTarget` a stack manages carries in
//! Application Auto Scaling itself, across the stack operations that state them.
//!
//! RULE: a declared resource of a TAGGABLE type carries the tags its own declaration asks for
//! plus the stack-level tags CloudFormation propagates to it, applied through the owning
//! service's own tagging surface — the tag set its CREATE takes, then that service's
//! `TagResource` and `UntagResource` for a resource that already exists — so a client reads the
//! stated set back off the resource's own handle, a later operation that states the set
//! differently re-tags the SAME resource rather than replacing it, and a key the operation no
//! longer states is taken away while a key something else put there is left alone.
//!
//! For this type the create is `RegisterScalableTarget`, whose `Tags` member tags "the scalable
//! target when it is created", and the handle is the `ScalableTargetARN` that register answers —
//! which is what `ListTagsForResource` reads the set back off.
//!
//! The rows differ along what the rule generalises over: which spelling the declaration writes
//! its tag set in (the `[{Key, Value}]` list most types publish, or the map a few do), how many
//! tags the declaration and the stack each state, whether the second operation re-values a tag,
//! drops one or states none at all, and which scalable dimension of the resource is scaled.
//!
//! Every case drives the real request path for both services through one router — the
//! CloudFormation calls over the awsQuery wire and the Application Auto Scaling calls as a
//! client's SDK makes them — so what is asserted is what a client that deploys autoscaling by
//! template and then reads its tags observes.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::dynamodb_table_resources::dynamodb;
use crate::harness::{call, create_stack, member, router_with_engine, xml_text, REGION};
use crate::stack_lifecycle::{describe_stack, ACCOUNT_ID};

/// The awsJson version Application Auto Scaling's model declares (`awsJson1_1`).
const APPLICATION_AUTO_SCALING_JSON: &str = "application/x-amz-json-1.1";

/// The namespace every row scales in, and the service namespace its calls carry.
const NAMESPACE: &str = "dynamodb";

/// The logical id every row's target is declared under.
const TARGET: &str = "Target";

/// A tag a CLIENT puts on the target itself, through that service's own `TagResource`: a key no
/// deployment gave the target, so no deployment may take it away.
const CLIENT_TAG: (&str, &str) = ("owner-of-record", "the-client");

/// Call one Application Auto Scaling operation through the same router, signed the way a
/// client's SDK signs it: the HTTP status, the parsed answer document and the raw body (which is
/// what a refusal's own envelope is read from).
async fn application_auto_scaling(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value, String) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://application-autoscaling.{REGION}.amazonaws.com/"
        ))
        .header("content-type", APPLICATION_AUTO_SCALING_JSON)
        .header(
            "x-amz-target",
            format!("AnyScaleFrontendService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                 application-autoscaling/aws4_request, SignedHeaders=host;x-amz-target, \
                 Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(request.to_string()))
        .expect("a well-formed Application Auto Scaling request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8(response.into_body().to_vec()).expect("a UTF-8 response body");
    let document: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    (status, document, body)
}

/// Create the provisioned DynamoDB table a row's target scales, through DynamoDB's own wire: a
/// scalable target is a capacity dimension OF A RESOURCE, so the resource has to exist before a
/// target can be registered on it.
async fn given_table(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, body) = dynamodb(
        router,
        "CreateTable",
        &json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateTable to answer 200, got {status} {body}"
    );
}

/// The scalable targets Application Auto Scaling reports on one resource id and dimension.
async fn scalable_targets(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
    dimension: &str,
) -> Vec<Value> {
    let (status, document, body) = application_auto_scaling(
        router,
        "DescribeScalableTargets",
        &json!({
            "ServiceNamespace": NAMESPACE,
            "ResourceIds": [resource_id],
            "ScalableDimension": dimension,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalableTargets to answer 200, got {status} {body}"
    );
    document["ScalableTargets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The tags Application Auto Scaling holds for the target `arn` names, read with its own
/// `ListTagsForResource` — the call a client reads a target's tags with.
async fn listed_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, document, body) = application_auto_scaling(
        router,
        "ListTagsForResource",
        &json!({"ResourceARN": arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got {status} {body}"
    );
    document["Tags"]
        .as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `Tags.member.N.Key`/`Value` request members a stack-level tag list is.
fn tag_members(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut members = Vec::new();
    for (index, (key, value)) in tags.iter().enumerate() {
        let position = index + 1;
        members.push(member(&format!("Tags.member.{position}.Key"), key));
        members.push(member(&format!("Tags.member.{position}.Value"), value));
    }
    members
}

/// One tag set as the map a comparison is about: a tag set is keyed by its keys, so the order
/// either side was read in says nothing about whether they agree.
fn tag_set(tags: &[(&str, &str)]) -> BTreeMap<String, String> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// That set with the tag the CLIENT put on the target itself, which every deployment must leave
/// where it is.
fn with_the_clients_own(tags: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut expected = tag_set(tags);
    expected.insert(CLIENT_TAG.0.to_string(), CLIENT_TAG.1.to_string());
    expected
}

/// What ONE stack operation of a row states: the resource's own `Tags` property as the template
/// writes it, the stack-level tags the operation carries, and the set the target must end up
/// carrying.
struct Operation {
    /// The `Tags` property the declaration states, or `None` for a declaration with none.
    declared: Option<Value>,
    /// The stack-level `Tags` the operation carries.
    stack: &'static [(&'static str, &'static str)],
    /// The tags the target must carry afterwards, beside the client's own.
    expected: &'static [(&'static str, &'static str)],
}

/// One row: the stack, the table its target scales, and the two operations deployed on it.
struct Row {
    case: &'static str,
    stack: &'static str,
    table: &'static str,
    /// The `ScalableDimension` the row scales, a value of the model's own enum.
    dimension: &'static str,
    min: i64,
    max: i64,
    create: Operation,
    update: Operation,
}

/// The `ResourceId` a row's table is scaled under.
fn resource_id(row: &Row) -> String {
    format!("table/{}", row.table)
}

/// The template one operation of a row deploys: the scalable target with the window the row
/// declares and the tag property that operation states.
fn template(row: &Row, operation: &Operation) -> String {
    let mut properties = json!({
        "MinCapacity": row.min,
        "MaxCapacity": row.max,
        "ResourceId": resource_id(row),
        "ScalableDimension": row.dimension,
        "ServiceNamespace": NAMESPACE,
    });
    if let Some(tags) = &operation.declared {
        properties["Tags"] = tags.clone();
    }
    json!({
        "Resources": {
            TARGET: {
                "Type": "AWS::ApplicationAutoScaling::ScalableTarget",
                "Properties": properties,
            },
        },
    })
    .to_string()
}

/// The rows, differing along the tag spelling declared, how many tags each side states, what the
/// second operation does to them, and which dimension is scaled.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a declared tag re-valued by the update, beside a propagated stack tag",
            stack: "aas-tag-revalued",
            table: "aas-tag-revalued-store",
            dimension: "dynamodb:table:ReadCapacityUnits",
            min: 5,
            max: 10,
            create: Operation {
                declared: Some(json!([{"Key": "Environment", "Value": "test"}])),
                stack: &[("sim2real", "aas-tag-revalued")],
                expected: &[("Environment", "test"), ("sim2real", "aas-tag-revalued")],
            },
            update: Operation {
                declared: Some(json!([{"Key": "Environment", "Value": "staging"}])),
                stack: &[("sim2real", "aas-tag-revalued")],
                expected: &[("Environment", "staging"), ("sim2real", "aas-tag-revalued")],
            },
        },
        Row {
            case: "the map spelling, two declared tags, one dropped by the update",
            stack: "aas-tag-map-spelling",
            table: "aas-tag-map-store",
            dimension: "dynamodb:table:WriteCapacityUnits",
            min: 2,
            max: 20,
            create: Operation {
                declared: Some(json!({"Environment": "test", "team": "orders"})),
                stack: &[],
                expected: &[("Environment", "test"), ("team", "orders")],
            },
            update: Operation {
                declared: Some(json!({"Environment": "test"})),
                stack: &[],
                expected: &[("Environment", "test")],
            },
        },
        Row {
            case: "no declared tags at all: the stack's own, re-stated by the update",
            stack: "aas-tag-stack-only",
            table: "aas-tag-stack-only-store",
            dimension: "dynamodb:table:ReadCapacityUnits",
            min: 1,
            max: 4,
            create: Operation {
                declared: None,
                stack: &[("sim2real", "before"), ("team", "platform")],
                expected: &[("sim2real", "before"), ("team", "platform")],
            },
            update: Operation {
                declared: None,
                stack: &[("sim2real", "after")],
                expected: &[("sim2real", "after")],
            },
        },
        Row {
            case: "a declared tag the update takes away, leaving the target untagged by the stack",
            stack: "aas-tag-dropped",
            table: "aas-tag-dropped-store",
            dimension: "dynamodb:table:ReadCapacityUnits",
            min: 3,
            max: 30,
            create: Operation {
                declared: Some(json!([
                    {"Key": "Environment", "Value": "test"},
                    {"Key": "cost-centre", "Value": "4711"},
                ])),
                stack: &[],
                expected: &[("Environment", "test"), ("cost-centre", "4711")],
            },
            update: Operation {
                declared: None,
                stack: &[],
                expected: &[],
            },
        },
    ]
}

/// RULE (see the module docs): a stack's scalable target carries the declaration's own tags plus
/// the stack's, read back off the `ScalableTargetARN` that service holds it under; a later
/// operation re-tags THAT target — same ARN, nothing replaced — and the keys it no longer states
/// are taken away while the one a client put there itself stays.
#[tokio::test]
async fn a_declared_scalable_target_carries_the_tags_the_stack_states() {
    for row in rows() {
        let (router, engine) = router_with_engine();
        let case = row.case;
        let resource_id = resource_id(&row);
        given_table(&router, case, row.table).await;

        // The create, with the resource's own tags and the stack's.
        let (status, body) = create_stack(
            &router,
            row.stack,
            &template(&row, &row.create),
            &tag_members(row.create.stack),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} {body}"
        );
        settle_the_store(&router, &engine).await;
        let (_, described) = describe_stack(&router, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete, got {described}"
        );

        // The target really is registered, with the window the declaration asked for and an ARN
        // of the documented form.
        let targets = scalable_targets(&router, case, &resource_id, row.dimension).await;
        assert_eq!(
            targets.len(),
            1,
            "case {case:?}: expected exactly one registered target on {resource_id:?}, got \
             {targets:?}"
        );
        assert_eq!(
            (
                targets[0]["MinCapacity"].clone(),
                targets[0]["MaxCapacity"].clone()
            ),
            (json!(row.min), json!(row.max)),
            "case {case:?}: expected the declared capacity window, got {:?}",
            targets[0]
        );
        let arn = targets[0]["ScalableTargetARN"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // `^arn:.+:application-autoscaling:.+:[0-9]+:scalable-target\/[a-zA-Z0-9-]+$`, the
        // modelled `ResourceARN` pattern, over this emulator's own Region and account.
        let prefix =
            format!("arn:aws:application-autoscaling:{REGION}:{ACCOUNT_ID}:scalable-target/");
        let minted = arn.strip_prefix(&prefix);
        assert!(
            minted.is_some_and(|id| !id.is_empty()
                && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')),
            "case {case:?}: expected a scalable-target ARN under {prefix:?}, got {arn:?}"
        );

        // The tags the create stated are the ones that service holds for it.
        let held = listed_tags(&router, case, &arn).await;
        assert_eq!(
            held,
            tag_set(row.create.expected),
            "case {case:?}: after the create the target must carry {:?}, got {held:?}",
            tag_set(row.create.expected)
        );

        // A tag the CLIENT puts on the target through that service's own call is no
        // deployment's to remove, so it is put there before the update and expected after it.
        let (status, _, body) = application_auto_scaling(
            &router,
            "TagResource",
            &json!({"ResourceARN": arn, "Tags": {CLIENT_TAG.0: CLIENT_TAG.1}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the client's own TagResource to answer 200, got {status} \
             {body}"
        );

        // The second operation, which states the tags differently.
        let mut members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &template(&row, &row.update)),
        ];
        members.extend(tag_members(row.update.stack));
        let (status, body) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} {body}"
        );
        settle_the_store(&router, &engine).await;
        let (_, described) = describe_stack(&router, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: expected the tag update to complete, got {described}"
        );

        // Nothing was replaced: the same target, under the same ARN, carries the new set.
        let targets = scalable_targets(&router, case, &resource_id, row.dimension).await;
        assert_eq!(
            targets.len(),
            1,
            "case {case:?}: expected the update to leave one target, got {targets:?}"
        );
        assert_eq!(
            targets[0]["ScalableTargetARN"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the update to keep the target's ARN {arn:?}, got {:?}",
            targets[0]
        );
        let held = listed_tags(&router, case, &arn).await;
        let expected = with_the_clients_own(row.update.expected);
        assert_eq!(
            held, expected,
            "case {case:?}: after the update the target must carry {expected:?}, got {held:?}"
        );

        // Deleting the stack deregisters the target, so the ARN names a resource that service no
        // longer holds and its tags are gone with it.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} {body}"
        );
        settle_the_store(&router, &engine).await;
        let left = scalable_targets(&router, case, &resource_id, row.dimension).await;
        assert!(
            left.is_empty(),
            "case {case:?}: expected the deletion to deregister the target, got {left:?}"
        );
        let (status, _, body) = application_auto_scaling(
            &router,
            "ListTagsForResource",
            &json!({"ResourceARN": arn}),
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected the tag read of a deregistered target to be refused, got \
             {status} {body}"
        );
        assert!(
            body.contains("ResourceNotFoundException"),
            "case {case:?}: expected the refusal to report the resource absent, got {body}"
        );
    }
}
