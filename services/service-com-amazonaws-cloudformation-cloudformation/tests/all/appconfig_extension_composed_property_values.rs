// SPDX-License-Identifier: CC0-1.0

//! A stack whose AWS AppConfig EXTENSION and EXTENSION ASSOCIATION state their properties as
//! intrinsic EXPRESSIONS rather than literals, end to end.
//!
//! RULE: a resource's declared properties are RESOLVED before the owning service's create is
//! called — every intrinsic expression in the property document, at whatever depth it sits (a
//! scalar member, or a value nested inside a map or a list), is substituted with the value in
//! force: a pseudo-parameter's value, or the identifier or attribute a sibling resource of the
//! same stack published — so that service is handed the resolved scalar, and a template whose
//! properties are all valid ONCE RESOLVED creates every resource and settles at
//! `CREATE_COMPLETE` with nothing rolled back. Nothing is handed on as the expression itself:
//! an unsubstituted `${…}` is not a value any of these members admits, and a stack that reports
//! a rolled-back create for a template like this reports success for no resource at all.
//!
//! `appconfig_extension_provisioning.rs` is the suite for the identifiers an extension and its
//! association publish and `appconfig_extension_and_tag_reconciliation.rs` the suite for the
//! tags they carry across an update; this one is the suite for property values a template
//! COMPOSES. Its rows differ along what the rule generalises over: which intrinsic composes the
//! value (`Fn::Sub` over the pseudo-parameters, `Fn::Sub` over a sibling's `Ref`, `Fn::Join`
//! over a `Ref` of each pseudo-parameter, a bare `Ref`, an `Fn::GetAtt`), where in the property
//! document the composed value sits (a scalar member, and the `Uri` nested two levels down
//! inside the `Actions` map), which of the forms the owning service accepts the association
//! addresses the extension by (its id, its ARN) and which resource of the estate it binds (the
//! application, one of its environments).
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs`
//! builds — the CloudFormation calls over its awsQuery wire, the AppConfig reads over that
//! service's own `restJson1` wire — so what is asserted is what a client that deploys the
//! template and then calls AppConfig observes. No expected value is read out of the answer
//! being checked: each composed value is computed here from what the row states.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::template::PARTITION;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_estate_provisioning::{appconfig, is_appconfig_id, output, outputs};
use crate::harness::{
    create_stack, router, settled_stack, stack_event_reasons, xml_text, REGION,
};
use crate::lambda_function_stack_tags::percent_encoded;
use crate::stack_lifecycle::ACCOUNT_ID;

/// The logical ids every template here declares its resources under.
const APPLICATION: &str = "App";
const ENVIRONMENT: &str = "Env";
const EXTENSION: &str = "Ext";
const ASSOCIATION: &str = "Assoc";

/// The action point every extension here acts at, and the name of its one action: `ActionsMap`
/// is keyed by an `ActionPoint` and valued by a list of actions, each carrying a `Name` and the
/// `Uri` of the target AppConfig invokes
/// (`smithy_query(query="shape",shape="ActionsMap,Action,ActionPoint")` on that service's
/// model).
const ACTION_POINT: &str = "ON_DEPLOYMENT_START";
const ACTION_NAME: &str = "a-notification";

/// The tags every resource of these templates declares, as the `Tags` property each of these
/// creates takes (`TagMap`, 0..50).
const DECLARED_TAGS: &[(&str, &str)] = &[("sim2real-stage", "beta"), ("owner-team", "platform")];

/// The URI an action of these rows invokes once the template's expression is resolved: the
/// default event bus of this account in the Region the stack deploys into.
fn event_bus_uri() -> String {
    format!("arn:{PARTITION}:events:{REGION}:{ACCOUNT_ID}:event-bus/default")
}

/// A declared `Tags` property as the `[{Key, Value}]` list a template writes it in.
fn declared_tags() -> Value {
    Value::Array(
        DECLARED_TAGS
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// The tag set a resource of these stacks must carry: the keys its declaration states.
fn expected_tags() -> BTreeMap<String, String> {
    DECLARED_TAGS
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// One row of the table: how a template COMPOSES the property values of the extension and of
/// the association it declares.
struct Composed {
    case: &'static str,
    stack: &'static str,
    /// The action's `Uri`, as the template writes it — nested inside the `Actions` map, under
    /// the action point, inside the list of actions.
    uri: Value,
    /// `ExtensionIdentifier`, as the template writes it: "the name, the ID, or the Amazon
    /// Resource Name (ARN) of the extension"
    /// (`smithy_query(query="doc",shape="CreateExtensionAssociationRequest",member="ExtensionIdentifier")`).
    extension_identifier: Value,
    /// `ResourceIdentifier`, as the template writes it: "the ARN of an application,
    /// configuration profile, or environment" (that same model).
    resource_identifier: Value,
    /// The output under which the resource the association binds publishes its own ARN, which
    /// is the ARN the association must report having bound.
    bound_resource: &'static str,
}

/// The compositions the rule is asserted over.
fn compositions() -> Vec<Composed> {
    vec![
        Composed {
            case: "the action Uri and the bound application's ARN both composed by Fn::Sub over \
                   the pseudo-parameters",
            stack: "appconfig-composed-sub",
            uri: json!({
                "Fn::Sub": "arn:${AWS::Partition}:events:${AWS::Region}:${AWS::AccountId}:\
                            event-bus/default"
            }),
            extension_identifier: json!({ "Ref": EXTENSION }),
            resource_identifier: json!({
                "Fn::Sub": format!(
                    "arn:${{AWS::Partition}}:appconfig:${{AWS::Region}}:${{AWS::AccountId}}:\
                     application/${{{APPLICATION}}}"
                )
            }),
            bound_resource: "AppArn",
        },
        Composed {
            case: "the action Uri composed by Fn::Join over a Ref of each pseudo-parameter, the \
                   extension addressed by the ARN an Fn::GetAtt reads and the environment bound \
                   by the ARN it publishes",
            stack: "appconfig-composed-join",
            uri: json!({
                "Fn::Join": [
                    ":",
                    [
                        "arn",
                        { "Ref": "AWS::Partition" },
                        "events",
                        { "Ref": "AWS::Region" },
                        { "Ref": "AWS::AccountId" },
                        "event-bus/default"
                    ]
                ]
            }),
            extension_identifier: json!({ "Fn::GetAtt": [EXTENSION, "Arn"] }),
            resource_identifier: json!({ "Fn::GetAtt": [ENVIRONMENT, "Arn"] }),
            bound_resource: "EnvArn",
        },
        Composed {
            case: "the action Uri stated literally, the extension addressed by an Fn::Sub over \
                   its own Ref and the application bound by its Ref",
            stack: "appconfig-composed-refs",
            uri: Value::String(event_bus_uri()),
            extension_identifier: json!({ "Fn::Sub": format!("${{{EXTENSION}}}") }),
            resource_identifier: json!({ "Ref": APPLICATION }),
            bound_resource: "AppArn",
        },
    ]
}

/// The whole template one row declares: an application, one environment of it, an extension
/// acting at one point, and an association binding the two — every one of them carrying the
/// declared tags, with each identity the stack assigns published as an output.
fn composed_template(row: &Composed) -> String {
    let tags = declared_tags();
    json!({
        "Resources": {
            APPLICATION: {
                "Type": "AWS::AppConfig::Application",
                "Properties": {
                    "Name": format!("{}-application", row.stack),
                    "Tags": tags.clone()
                }
            },
            ENVIRONMENT: {
                "Type": "AWS::AppConfig::Environment",
                "Properties": {
                    "ApplicationId": { "Ref": APPLICATION },
                    "Name": format!("{}-environment", row.stack),
                    "Tags": tags.clone()
                }
            },
            EXTENSION: {
                "Type": "AWS::AppConfig::Extension",
                "Properties": {
                    "Name": format!("{}-extension", row.stack),
                    "Actions": {
                        ACTION_POINT: [{ "Name": ACTION_NAME, "Uri": row.uri.clone() }]
                    },
                    "Tags": tags.clone()
                }
            },
            ASSOCIATION: {
                "Type": "AWS::AppConfig::ExtensionAssociation",
                "Properties": {
                    "ExtensionIdentifier": row.extension_identifier.clone(),
                    "ResourceIdentifier": row.resource_identifier.clone(),
                    "Tags": tags
                }
            }
        },
        "Outputs": {
            "AppId": { "Value": { "Ref": APPLICATION } },
            "AppArn": { "Value": { "Fn::GetAtt": [APPLICATION, "Arn"] } },
            "EnvArn": { "Value": { "Fn::GetAtt": [ENVIRONMENT, "Arn"] } },
            "ExtId": { "Value": { "Ref": EXTENSION } },
            "ExtArn": { "Value": { "Fn::GetAtt": [EXTENSION, "Arn"] } },
            "AssocId": { "Value": { "Ref": ASSOCIATION } },
            "AssocArn": { "Value": { "Fn::GetAtt": [ASSOCIATION, "Arn"] } },
            "AssocExtensionArn": { "Value": { "Fn::GetAtt": [ASSOCIATION, "ExtensionArn"] } },
            "AssocResourceArn": { "Value": { "Fn::GetAtt": [ASSOCIATION, "ResourceArn"] } }
        }
    })
    .to_string()
}

/// Read one extension back through AppConfig's own wire, by the identifier the stack published.
async fn get_extension(router: &MultiServiceRouter, identifier: &str) -> (u16, Value) {
    appconfig(router, "GET", &format!("/extensions/{identifier}"), None).await
}

/// Read one extension association back through that same wire, by the id the stack published.
async fn get_extension_association(router: &MultiServiceRouter, identifier: &str) -> (u16, Value) {
    appconfig(
        router,
        "GET",
        &format!("/extensionassociations/{identifier}"),
        None,
    )
    .await
}

/// `appconfig:ListTagsForResource(ResourceArn)` as the map a client reads: the tags AppConfig
/// holds on the resource the published ARN addresses. An ARN that addresses nothing answers
/// something other than 200, which this asserts against.
async fn held_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, read) = appconfig(
        router,
        "GET",
        &format!("/tags/{}", percent_encoded(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource({arn:?}) must answer 200, got {status} {read}"
    );
    read.get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The `Uri` a reported `Actions` map carries for this suite's one action point.
fn reported_uri(document: &Value) -> Option<String> {
    document
        .pointer(&format!("/Actions/{ACTION_POINT}/0/Uri"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// THE RULE: every row's template deploys — the composed values are resolved and the resources
/// are created from them — and what AppConfig holds for each resource is what the resolved
/// declaration states.
#[tokio::test]
async fn composed_extension_properties_are_resolved_before_the_create() {
    for row in compositions() {
        let case = row.case;
        let router = deployed_router(&row).await;
        let published = outputs(&router, case, row.stack).await;

        // Every identity the stack publishes carries a value: an output row with a key and no
        // value is one a client cannot use at all.
        for key in [
            "AppId",
            "AppArn",
            "EnvArn",
            "ExtId",
            "ExtArn",
            "AssocId",
            "AssocArn",
            "AssocExtensionArn",
            "AssocResourceArn",
        ] {
            let value = output(case, &published, key);
            assert!(
                !value.is_empty(),
                "case {case:?}: expected the output {key:?} to carry a value, got {published:?}"
            );
        }

        let extension_id = output(case, &published, "ExtId");
        let extension_arn = output(case, &published, "ExtArn");
        let association_id = output(case, &published, "AssocId");
        let association_arn = output(case, &published, "AssocArn");
        let bound_arn = output(case, &published, row.bound_resource);

        assert!(
            is_appconfig_id(&extension_id) && is_appconfig_id(&association_id),
            "case {case:?}: expected ids of the form AppConfig mints, got {extension_id:?} and \
             {association_id:?}"
        );

        // The extension AppConfig holds carries the RESOLVED Uri: the pseudo-parameters are
        // substituted, so no `${…}` of the declaration survives into the action's target.
        let (status, extension) = get_extension(&router, &extension_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetExtension({extension_id}) to answer 200, got {status} \
             with {extension}"
        );
        let expected_uri = event_bus_uri();
        assert_eq!(
            reported_uri(&extension).as_deref(),
            Some(expected_uri.as_str()),
            "case {case:?}: expected the action to invoke {expected_uri:?}, got {extension}"
        );

        // The association AppConfig holds binds the extension and the resource the resolved
        // declaration named, each by the ARN that resource itself publishes.
        let (status, association) = get_extension_association(&router, &association_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetExtensionAssociation({association_id}) to answer 200, \
             got {status} with {association}"
        );
        assert_eq!(
            association.get("Arn").and_then(Value::as_str),
            Some(association_arn.as_str()),
            "case {case:?}: expected the published Arn to be the one AppConfig reports, got \
             {association}"
        );
        assert_eq!(
            association.get("ExtensionArn").and_then(Value::as_str),
            Some(extension_arn.as_str()),
            "case {case:?}: expected the association to bind the extension the stack published \
             ({extension_arn:?}), got {association}"
        );
        assert_eq!(
            association.get("ResourceArn").and_then(Value::as_str),
            Some(bound_arn.as_str()),
            "case {case:?}: expected the association to bind the ARN {} publishes \
             ({bound_arn:?}), got {association}",
            row.bound_resource
        );
        assert_eq!(
            output(case, &published, "AssocResourceArn"),
            bound_arn,
            "case {case:?}: expected Fn::GetAtt ResourceArn to be that same ARN, got \
             {published:?}"
        );
        assert_eq!(
            output(case, &published, "AssocExtensionArn"),
            extension_arn,
            "case {case:?}: expected Fn::GetAtt ExtensionArn to be the extension's own ARN, got \
             {published:?}"
        );

        // ...and the declared tags reached both resources, read back by the ARNs the stack
        // published for them.
        let expected = expected_tags();
        for (what, arn) in [("the extension", &extension_arn), ("the association", &association_arn)]
        {
            let held = held_tags(&router, case, arn).await;
            assert_eq!(
                held, expected,
                "case {case:?}: expected {what} ({arn:?}) to carry {expected:?}, got {held:?}"
            );
        }
    }
}

/// Deploy one row's template and assert the stack SETTLED at `CREATE_COMPLETE` — the whole of
/// what the reported defect got wrong: a rolled-back stack reports success for no resource at
/// all, so every assertion above depends on this one.
async fn deployed_router(row: &Composed) -> MultiServiceRouter {
    let case = row.case;
    let router = router();
    let template = composed_template(row);
    let (status, body) = create_stack(&router, row.stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must be accepted, got {status} {body}"
    );
    let described = settled_stack(case, &router, REGION, row.stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    if settled != "CREATE_COMPLETE" {
        // Every reason the deployment recorded, so a rolled-back stack says WHICH resource it
        // could not create and what the owning service answered.
        let recorded = stack_event_reasons(&router, REGION, row.stack).await;
        panic!(
            "case {case:?}: the stack must deploy, got {settled:?}; the deployment recorded \
             {recorded:?}"
        );
    }
    router
}
