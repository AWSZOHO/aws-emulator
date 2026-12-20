// SPDX-License-Identifier: CC0-1.0

//! A reference a template COMPOSES into a longer value — the ARN an `Fn::Sub`, an `Fn::Join` or
//! an `Fn::GetAtt` builds around it — reaching the owning service as the identifier that service
//! really minted.
//!
//! RULE: for a resource type whose identifier its OWNING SERVICE assigns
//! (`crate::state::template::identity_is_service_assigned`), the name the declaration asks for is
//! only what the create is made under and is no identifier any call of that service answers to —
//! so a reference to such a resource resolves to the identifier it really has wherever the
//! referring declaration put it, including as one whole token of a longer value the template
//! composed around it. A declaration that builds the ARN of a resource of the same stack therefore
//! reaches its own service with the minted identifier inside that ARN, rather than with the name
//! the resource was created under, which addresses nothing.
//!
//! `AWS::AppConfig::ExtensionAssociation` is the declaration that reads such a composed value:
//! `CreateExtensionAssociation$ResourceIdentifier` is "the ARN of an application, configuration
//! profile, or environment"
//! (`smithy_query(query="doc",shape="CreateExtensionAssociationRequest",member="ResourceIdentifier")`),
//! and AppConfig's own ARN for an environment is rooted at the application it belongs to
//! (`application/<application id>/environment/<environment id>`), so a template that attaches an
//! extension to an environment of the same stack has to compose the environment's identifier into
//! that ARN. Each identifier in it is one AppConfig MINTS — modelled `Id`, `@pattern
//! ^[a-z0-9]{4,7}$` — which no name CloudFormation decides satisfies.
//!
//! `appconfig_extension_provisioning.rs` is the suite for what one extension and one association
//! publish; this one is the suite for the composed IDENTIFIER such a declaration reaches AppConfig
//! with, and the rows differ along the form the composition takes: a `Ref` inside an `Fn::Sub`, an
//! `Fn::GetAtt` of the id inside one, a reference as one element of an `Fn::Join`, and the whole
//! `Fn::GetAtt … Arn` value that carries no composition at all. The negative side is the value a
//! declaration wrote out ITSELF: a literal that merely coincides with a resource's name is the
//! template's own and reaches the owning service exactly as written.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds,
//! and every stack is waited for by POLLING its status, never for a span of time.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_estate_provisioning::{appconfig, is_appconfig_id, output, outputs};
use crate::stack_lifecycle::{
    create_stack, resource_event_reason, router, settled_stack, xml_text, REGION,
};

/// The action point the extension of these templates acts at: one of `ActionPoint`'s own
/// enumeration (`smithy_query(query="shape",shape="ActionPoint")`).
const ACTION_POINT: &str = "ON_DEPLOYMENT_START";

/// The URI that action invokes: the default event bus of this account, the form the resource
/// type's own reference gives a custom EventBridge notification extension.
const EVENT_BUS_URI: &str = "arn:aws:events:us-east-1:000000000000:event-bus/default";

/// The name the environment of every template below declares, which is what a composed ARN
/// carried before the environment's create had answered — and what no AppConfig call resolves,
/// the identifier of an environment being the one that service mints.
const ENVIRONMENT_NAME: &str = "composed-environment";

/// The parameter the extension declares and the association supplies a LITERAL value for: that
/// value is the environment's own name, written out by the declaration itself, which is the
/// negative side of the rule — a value of the template's own reaches the owning service exactly as
/// written.
const PARAMETER: &str = "note";

/// The whole template of one row: the application, the environment, the extension, and the
/// association that attaches the extension to the environment through `resource_identifier`.
fn template_with(resource_identifier: Value) -> String {
    json!({
        "Resources": {
            "App": {
                "Type": "AWS::AppConfig::Application",
                "Properties": { "Name": "composed-application" }
            },
            "Env": {
                "Type": "AWS::AppConfig::Environment",
                "Properties": {
                    "ApplicationId": { "Ref": "App" },
                    "Name": ENVIRONMENT_NAME
                }
            },
            "Ext": {
                "Type": "AWS::AppConfig::Extension",
                "Properties": {
                    "Name": "composed-extension",
                    "Actions": {
                        ACTION_POINT: [{ "Name": "notify", "Uri": EVENT_BUS_URI }]
                    },
                    "Parameters": { PARAMETER: { "Required": false } }
                }
            },
            "Assoc": {
                "Type": "AWS::AppConfig::ExtensionAssociation",
                "Properties": {
                    "ExtensionIdentifier": { "Ref": "Ext" },
                    "ResourceIdentifier": resource_identifier,
                    // A value the declaration writes out itself, which happens to be the name
                    // the environment was created under.
                    "Parameters": { PARAMETER: ENVIRONMENT_NAME }
                }
            }
        },
        "Outputs": {
            "AppId": { "Value": { "Ref": "App" } },
            "EnvId": { "Value": { "Ref": "Env" } },
            "AssocId": { "Value": { "Ref": "Assoc" } }
        }
    })
    .to_string()
}

/// Deploy one row's template, assert the create completed, and answer the stack's outputs.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> Vec<(String, String)> {
    let (status, body) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {settled}"
    );
    outputs(router, case, stack).await
}

/// The rule: whichever form a template composes the environment's identifier into the ARN with,
/// the association AppConfig holds binds the environment the stack really created — its
/// `ResourceArn` carrying the ids that service minted for the application and the environment, and
/// no name the resources were created under.
#[tokio::test]
async fn a_composed_resource_identifier_binds_the_environment_the_stack_created() {
    struct Row {
        case: &'static str,
        stack: &'static str,
        /// The `ResourceIdentifier` the association declares.
        resource_identifier: Value,
    }
    let rows = [
        Row {
            case: "a Ref inside the ARN an Fn::Sub builds",
            stack: "composed-sub-ref",
            resource_identifier: json!({
                "Fn::Sub": "arn:${AWS::Partition}:appconfig:${AWS::Region}:${AWS::AccountId}\
                            :application/${App}/environment/${Env}"
            }),
        },
        Row {
            case: "the application's ARN with the environment's id composed onto it",
            stack: "composed-sub-arn",
            resource_identifier: json!({
                "Fn::Sub": [
                    "${Arn}/environment/${Id}",
                    {
                        "Arn": { "Fn::GetAtt": ["App", "Arn"] },
                        "Id": { "Ref": "Env" }
                    }
                ]
            }),
        },
        Row {
            case: "an Fn::GetAtt of the environment's id inside an Fn::Sub",
            stack: "composed-sub-getatt",
            resource_identifier: json!({
                "Fn::Sub": [
                    "${Arn}/environment/${Id}",
                    {
                        "Arn": { "Fn::GetAtt": ["App", "Arn"] },
                        "Id": { "Fn::GetAtt": ["Env", "EnvironmentId"] }
                    }
                ]
            }),
        },
        Row {
            case: "a reference as one element of an Fn::Join",
            stack: "composed-join",
            resource_identifier: json!({
                "Fn::Join": [
                    "/",
                    [{ "Fn::GetAtt": ["App", "Arn"] }, "environment", { "Ref": "Env" }]
                ]
            }),
        },
        Row {
            // The control row: the whole value is the environment's own ARN, composed by
            // nothing, which is the form that carries no token of a longer value at all.
            case: "the environment's own ARN as the whole value",
            stack: "composed-whole-arn",
            resource_identifier: json!({ "Fn::GetAtt": ["Env", "Arn"] }),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let template = template_with(row.resource_identifier.clone());
        let published = deployed(&router, case, row.stack, &template).await;
        let application_id = output(case, &published, "AppId");
        let environment_id = output(case, &published, "EnvId");
        let association_id = output(case, &published, "AssocId");
        for (what, id) in [
            ("the application", &application_id),
            ("the environment", &environment_id),
            ("the association", &association_id),
        ] {
            assert!(
                is_appconfig_id(id),
                "case {case:?}: expected {what} to be published under an id of the form \
                 AppConfig mints, got {id:?}"
            );
        }

        // The association AppConfig holds binds the environment the stack created: the ARN it
        // reports is that service's own for the environment, built from the two minted ids.
        let (status, association) = appconfig(
            &router,
            "GET",
            &format!("/extensionassociations/{association_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetExtensionAssociation({association_id}) expected 200, got {status} \
             with {association}"
        );
        let resource_arn = association
            .get("ResourceArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            resource_arn.ends_with(&format!(
                "application/{application_id}/environment/{environment_id}"
            )),
            "case {case:?}: expected the association to bind the environment the stack created \
             (application/{application_id}/environment/{environment_id}), got {resource_arn:?}"
        );
        assert!(
            !resource_arn.contains(ENVIRONMENT_NAME),
            "case {case:?}: expected no name the environment was created under in the bound ARN, \
             got {resource_arn:?}"
        );

        // ...and that environment really exists in AppConfig under those ids, which is what the
        // bound ARN addresses.
        let (status, environment) = appconfig(
            &router,
            "GET",
            &format!("/applications/{application_id}/environments/{environment_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetEnvironment on the published ids expected 200, got {status} with \
             {environment}"
        );
        assert_eq!(
            environment.get("Name").and_then(Value::as_str),
            Some(ENVIRONMENT_NAME),
            "case {case:?}: expected the environment to carry the declared name, got {environment}"
        );

        // The negative side: the parameter value the declaration wrote out ITSELF coincides with
        // that name and is the template's own, so it reaches AppConfig exactly as written.
        assert_eq!(
            association
                .pointer(&format!("/Parameters/{PARAMETER}"))
                .and_then(Value::as_str),
            Some(ENVIRONMENT_NAME),
            "case {case:?}: expected the literal parameter value to reach AppConfig as written, \
             got {association}"
        );
    }
}

/// The refusing side: an association whose composed ARN names an environment id the application
/// does not hold addresses no resource AppConfig can attach an extension to, so that service
/// refuses the create — the stack rolls back reporting the refusal, and a client's own call with
/// an identifier nothing answers to is refused the same way.
#[tokio::test]
async fn an_association_on_an_environment_the_application_does_not_hold_is_refused() {
    let case = "an association naming an environment id of no environment";
    let stack = "composed-unknown-environment";
    let router = router();
    // An id of the shape AppConfig mints that no create here answered with: well-formed, and
    // held by nothing.
    let unknown = "zz00zz0";
    let template = template_with(json!({
        "Fn::Sub": format!(
            "arn:${{AWS::Partition}}:appconfig:${{AWS::Region}}:${{AWS::AccountId}}\
             :application/${{App}}/environment/{unknown}"
        )
    }));

    let (status, body) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the stack to roll back, got {settled}"
    );
    let reason = resource_event_reason(&router, stack, "Assoc", "CREATE_FAILED").await;
    assert!(
        reason.contains(unknown) && reason.contains("could not be found"),
        "case {case:?}: expected the association's failure to carry AppConfig's own refusal of \
         the ARN it was given, got {reason:?}"
    );

    // An identifier nothing answers to is refused the same way in a client's own call: the
    // refusal is the owning service's reading of the identifier, not something the deployment
    // decided.
    let (status, extension) = appconfig(
        &router,
        "POST",
        "/extensions",
        Some(&json!({
            "Name": "a-client-authored-extension",
            "Actions": { ACTION_POINT: [{ "Name": "notify", "Uri": EVENT_BUS_URI }] }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateExtension expected 201, got {status} with {extension}"
    );
    let extension_id = extension
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (status, refused) = appconfig(
        &router,
        "POST",
        "/extensionassociations",
        Some(&json!({
            "ExtensionIdentifier": extension_id,
            "ResourceIdentifier":
                format!("arn:aws:appconfig:{REGION}:000000000000:application/{unknown}")
        })),
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: CreateExtensionAssociation on an identifier nothing answers to expected \
         404, got {status} with {refused}"
    );
    assert!(
        refused
            .get("Message")
            .and_then(Value::as_str)
            .is_some_and(|message| message.contains(unknown)),
        "case {case:?}: expected the refusal to name the identifier it could not resolve, got \
         {refused}"
    );
}
