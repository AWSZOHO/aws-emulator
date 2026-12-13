// SPDX-License-Identifier: CC0-1.0

//! The Amazon AppIntegrations APPLICATION and EVENT INTEGRATION a stack declares, end to end:
//! each exists in that service itself, under the identity the stack publishes, and deleting the
//! stack takes it away there.
//!
//! RULE: a resource type Amazon Web Services publishes is one a template may DECLARE, and a
//! declaration of it is DEPLOYED by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) resolves in that service, the values the type publishes (`Fn::GetAtt`)
//! are the ones that service reported, a changed declaration reaches the resource that exists,
//! deleting the stack takes the resource away there, and a property value outside the form the
//! type's own schema publishes fails the pre-deployment validation instead of being deployed.
//! `Template format error: Unrecognized resource types: [<types>]` is reserved for a type
//! CloudFormation does not know, and no assertion here may ever see it for either type.
//!
//! The rows of the deploy table differ along what the rule generalises over: which of the two
//! types is declared, which optional properties the declaration states (a description, tags,
//! permissions, an iframe configuration, a connection timeout, a service flag), the form of the
//! event source the filter names (a partner event source, Amazon Connect Cases), and whether the
//! template names the resource itself or leaves CloudFormation to name it.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds —
//! the CloudFormation calls over its awsQuery wire, the AppIntegrations calls over their own
//! `restJson1` wire — so what is asserted is what a client that deploys the template and then
//! calls that service observes. Nothing here waits out a span: every stack is polled to its
//! terminal status.

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::patterned_properties::{
    pattern_failure_reason, PATTERNED_PROPERTIES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::{
    missing_property_reason, PROPERTY_VALIDATION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::appintegrations_data_integration_provisioning::appintegrations;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status,
    stack_event_reasons, xml_blocks, xml_text, REGION,
};
use crate::stack_lifecycle::{describe_stack, output_value};

/// The two resource types under test, as the "AWS resource and property types reference"
/// publishes them.
const APPLICATION: &str = "AWS::AppIntegrations::Application";
const EVENT_INTEGRATION: &str = "AWS::AppIntegrations::EventIntegration";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no assertion here may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The account this emulator serves, which every ARN it mints carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The logical id each template declares its resource under.
const DECLARED: &str = "Declared";

/// The output keys a template publishes the resource's handles under.
const HANDLE_OUTPUT: &str = "Handle";
const ARN_OUTPUT: &str = "Arn";
const ID_OUTPUT: &str = "Id";

/// The error code AppIntegrations answers for a resource it does not hold, and the status it
/// answers with (the modelled 404 of its reads).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The `EventType` a validation result is reported under, from the model's own `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`), and the two values the stage records for a
/// validation a declaration did not pass.
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// That service's own read of one application, by the ARN the stack published (a `@httpLabel`
/// carries one path segment, so the ARN's `:` and `/` travel percent-encoded).
async fn get_application(router: &MultiServiceRouter, identifier: &str) -> (u16, Value) {
    let encoded = identifier.replace(':', "%3A").replace('/', "%2F");
    appintegrations(router, "GET", &format!("/applications/{encoded}"), None).await
}

/// That service's own read of one event integration, by the name the stack published.
async fn get_event_integration(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    let encoded = name.replace(':', "%3A").replace('/', "%2F");
    appintegrations(router, "GET", &format!("/eventIntegrations/{encoded}"), None).await
}

/// The ARN of every application that service holds, which is what says whether the deployment
/// really created one and under which identity.
async fn listed_applications(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = appintegrations(router, "GET", "/applications", None).await;
    assert_eq!(
        status, 200,
        "ListApplications: expected HTTP 200, got {status} with {body}"
    );
    body.get("Applications")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .map(|summary| {
                    summary
                        .get("Arn")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The name of every event integration that service holds.
async fn listed_event_integrations(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = appintegrations(router, "GET", "/eventIntegrations", None).await;
    assert_eq!(
        status, 200,
        "ListEventIntegrations: expected HTTP 200, got {status} with {body}"
    );
    body.get("EventIntegrations")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .map(|record| {
                    record
                        .get("Name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tags that service holds on the resource `arn` names.
async fn listed_tags(router: &MultiServiceRouter, arn: &str) -> Value {
    let encoded = arn.replace(':', "%3A").replace('/', "%2F");
    let (status, body) = appintegrations(router, "GET", &format!("/tags/{encoded}"), None).await;
    assert_eq!(
        status, 200,
        "ListTagsForResource {arn:?}: expected HTTP 200, got {status} with {body}"
    );
    body.get("tags").cloned().unwrap_or(Value::Null)
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the completed stack,
/// quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: both AppIntegrations types are ones CloudFormation publishes, so the \
         template-format refusal is never the answer; got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (status, described) = describe_stack(router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
    );
    described
}

/// Which of the two types a row declares, and what its deployment must then report.
enum Resource {
    /// An application: the stack publishes the ARN that service minted and the id inside it.
    Application,
    /// An event integration: the stack publishes the integration's own name and the ARN that
    /// service minted around it. The row carries the `EventFilter.Source` the declaration states.
    EventIntegration { source: &'static str },
}

/// One row of [`a_declared_appintegrations_resource_is_created_in_appintegrations`].
struct Row {
    case: &'static str,
    stack_name: &'static str,
    resource: Resource,
    /// The properties the declaration states, beside the name below.
    properties: Value,
    /// The `Name` the declaration states: both types publish it as required, so every row has
    /// one.
    name: &'static str,
    /// The tags the declaration states, as the list of pairs the type publishes.
    tags: Vec<(&'static str, &'static str)>,
}

impl Row {
    fn resource_type(&self) -> &'static str {
        match self.resource {
            Resource::Application => APPLICATION,
            Resource::EventIntegration { .. } => EVENT_INTEGRATION,
        }
    }

    /// The attribute the type publishes its ARN under.
    fn arn_attribute(&self) -> &'static str {
        match self.resource {
            Resource::Application => "ApplicationArn",
            Resource::EventIntegration { .. } => "EventIntegrationArn",
        }
    }

    /// The template this row deploys: the resource itself and the handles the type publishes as
    /// outputs.
    fn template(&self) -> String {
        let mut properties = self.properties.clone();
        properties["Name"] = json!(self.name);
        // An event integration's filter is the source it selects events from, which is the axis
        // the event-integration rows differ along.
        if let Resource::EventIntegration { source } = self.resource {
            properties["EventFilter"] = json!({"Source": source});
        }
        if !self.tags.is_empty() {
            properties["Tags"] = Value::Array(
                self.tags
                    .iter()
                    .map(|(key, value)| json!({"Key": key, "Value": value}))
                    .collect(),
            );
        }
        let mut outputs = json!({
            HANDLE_OUTPUT: {"Value": {"Ref": DECLARED}},
            ARN_OUTPUT: {"Value": {"Fn::GetAtt": [DECLARED, self.arn_attribute()]}},
        });
        if matches!(self.resource, Resource::Application) {
            outputs[ID_OUTPUT] = json!({"Value": {"Fn::GetAtt": [DECLARED, "Id"]}});
        }
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                DECLARED: {"Type": self.resource_type(), "Properties": properties},
            },
            "Outputs": outputs,
        })
        .to_string()
    }
}

fn rows() -> Vec<Row> {
    vec![
        // The recorded shape of an application: a named application in its own namespace, loaded
        // from an external URL, with a description, permissions and tags.
        Row {
            case: "an application with a description, permissions and tags",
            stack_name: "appintegrations-application",
            resource: Resource::Application,
            properties: json!({
                "Namespace": "cfn-appint-namespace",
                "Description": "the agent workspace application this stack deploys",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": {
                        "AccessUrl": "https://example.com/app",
                        "ApprovedOrigins": ["https://a.example.com"],
                    }
                },
                "Permissions": ["User.Details.View", "Contact.Details.View"],
            }),
            name: "cfn-appint-application",
            tags: vec![("team", "crm"), ("tier", "gold")],
        },
        // The same type with the scalars a template may spell as TEXT, no description and no tag
        // at all: the rule is about the type, not about one declaration's shape.
        Row {
            case: "an application with a timeout, a service flag and an iframe configuration",
            stack_name: "appintegrations-application-scalars",
            resource: Resource::Application,
            properties: json!({
                "Namespace": "cfn-appint-service-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/service" }
                },
                // Spelled the way a JSON template writes a number and a flag through a
                // parameter: the owning API takes an integer and a boolean.
                "InitializationTimeout": "30000",
                "IsService": "true",
                "IframeConfig": {"Allow": ["microphone"], "Sandbox": ["allow-forms"]},
            }),
            name: "cfn-appint-service-app",
            tags: Vec::new(),
        },
        // An application the template does NOT name is not a case of this rule: `Name` is a
        // property both types publish as required ([`a_declaration_missing_a_required_property_
        // fails_property_validation`] is what such a declaration earns), so every row here
        // names its resource.
        // The recorded shape of an event integration: a partner event source on a bus of this
        // account, with a description and tags.
        Row {
            case: "an event integration on a partner event source, with tags",
            stack_name: "appintegrations-event-integration",
            resource: Resource::EventIntegration {
                source: "aws.partner/example.com/1234",
            },
            properties: json!({
                "EventBridgeBus": "cfn-appint-bus",
                "Description": "the partner events this stack subscribes to",
            }),
            name: "cfn-appint-event-integration",
            tags: vec![("team", "crm")],
        },
        // The other source form the type's schema admits, no description and no tag.
        Row {
            case: "an event integration on the Amazon Connect Cases source",
            stack_name: "appintegrations-event-integration-cases",
            resource: Resource::EventIntegration {
                source: "aws.cases",
            },
            properties: json!({"EventBridgeBus": "default"}),
            name: "cfn-appint-cases-events",
            tags: Vec::new(),
        },
        // The event integration carrying every optional property, so the row set is not only
        // about the application's optional members.
        Row {
            case: "an event integration with a description and a tag of its own",
            stack_name: "appintegrations-event-integration-described",
            resource: Resource::EventIntegration {
                source: "aws.partner/example.com/5678",
            },
            properties: json!({
                "EventBridgeBus": "cfn-appint-other-bus",
                "Description": "the second partner feed this stack subscribes to",
            }),
            name: "cfn-appint-other-events",
            tags: vec![("owner", "platform")],
        },
    ]
}

/// A declared `AWS::AppIntegrations::Application` or `AWS::AppIntegrations::EventIntegration` is
/// CREATED in Amazon AppIntegrations itself, under the identity the stack published, carrying
/// what the declaration asked for — and deleting the stack takes it away there.
#[tokio::test]
async fn a_declared_appintegrations_resource_is_created_in_appintegrations() {
    for row in rows() {
        // BOXED: the per-row deployment's own future is large (a whole stack lifecycle over the
        // assembled emulator), so it is built on the heap rather than inside this test's future.
        Box::pin(deployed_and_torn_down(&row)).await;
    }
}

/// Deploy `row`'s stack, assert everything the rule says about it, and tear it down again — one
/// row of the table above, each on a router of its own so the rows cannot see each other's
/// resources in that service's own listings.
async fn deployed_and_torn_down(row: &Row) {
    let router = router();
    let case = row.case;
    let described = deployed(&router, case, row.stack_name, &row.template()).await;

    let handle = output_value(&described, HANDLE_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {HANDLE_OUTPUT} output in {described}"));
    let arn = output_value(&described, ARN_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {ARN_OUTPUT} output in {described}"));

    // The handle the stack publishes is the identity the stack reports for the resource itself,
    // which is what a client that reads the stack's resources — rather than its outputs —
    // addresses the resource by.
    assert_eq!(
        physical_resource_id(&router, case, row.stack_name, DECLARED).await,
        handle,
        "case {case:?}: expected the stack to report the published handle as the resource's \
         physical id"
    );

    match row.resource {
        Resource::Application => {
            let id = output_value(&described, ID_OUTPUT)
                .unwrap_or_else(|| panic!("case {case:?}: no {ID_OUTPUT} output in {described}"));
            // "Ref returns the Application ARN", which is the type's primary identifier and the
            // `Arn` every later call on the application takes, and the published `Id` is the uuid
            // that ARN is built around.
            assert_eq!(
                handle, arn,
                "case {case:?}: expected Ref to publish the ARN the type's primary identifier \
                 is, got {handle:?} beside {arn:?}"
            );
            assert_eq!(
                arn,
                format!("arn:aws:app-integrations:{REGION}:{ACCOUNT}:application/{id}"),
                "case {case:?}: expected the published ARN to be the one built around the \
                 published id {id:?}, got {arn:?}"
            );
            assert_eq!(
                listed_applications(&router).await,
                vec![arn.clone()],
                "case {case:?}: expected the application the stack created to be the one \
                 AppIntegrations lists, under {arn:?}"
            );

            // It READS BACK through that service's own read, by the handle the stack published,
            // carrying every value the declaration asked for.
            let (status, reported) = get_application(&router, &handle).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the published handle to resolve in AppIntegrations, got \
                 {status} with {reported}"
            );
            let declared = row.properties.as_object().expect("the row's properties");
            for member in ["Namespace", "Description", "ApplicationSourceConfig"] {
                if let Some(expected) = declared.get(member) {
                    assert_eq!(
                        reported.get(member),
                        Some(expected),
                        "case {case:?}: expected {member} to reach the application as {expected}, \
                         got {reported}"
                    );
                }
            }
            assert_eq!(
                reported.get("Name").and_then(Value::as_str),
                Some(row.name),
                "case {case:?}: expected the declared name to reach the application, got \
                 {reported}"
            );
            if let Some(permissions) = declared.get("Permissions") {
                assert_eq!(
                    reported.get("Permissions"),
                    Some(permissions),
                    "case {case:?}: expected the declared permissions to reach the application, \
                     got {reported}"
                );
            }
            // The two scalars a template may spell as text reach the owning API as the NUMBER and
            // the BOOLEAN its members are.
            if declared.contains_key("InitializationTimeout") {
                assert_eq!(
                    reported.get("InitializationTimeout").and_then(Value::as_i64),
                    Some(30_000),
                    "case {case:?}: expected the declared timeout to reach the application as a \
                     number, got {reported}"
                );
                assert_eq!(
                    reported.get("IsService").and_then(Value::as_bool),
                    Some(true),
                    "case {case:?}: expected the declared service flag to reach the application \
                     as a boolean, got {reported}"
                );
            }
        }
        Resource::EventIntegration { source } => {
            // "Ref returns the name of the event integration", which is the handle every call of
            // that service on one takes, and `Fn::GetAtt EventIntegrationArn` reads the ARN that
            // service minted around that name.
            assert_eq!(
                handle, row.name,
                "case {case:?}: expected Ref to publish the declared name, got {handle:?}"
            );
            assert_eq!(
                arn,
                format!("arn:aws:app-integrations:{REGION}:{ACCOUNT}:event-integration/{handle}"),
                "case {case:?}: expected the published ARN to be the one built around the \
                 published handle {handle:?}, got {arn:?}"
            );
            assert_eq!(
                listed_event_integrations(&router).await,
                vec![handle.clone()],
                "case {case:?}: expected the integration the stack created to be the one \
                 AppIntegrations lists, under {handle:?}"
            );

            let (status, reported) = get_event_integration(&router, &handle).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the published handle to resolve in AppIntegrations, got \
                 {status} with {reported}"
            );
            assert_eq!(
                (
                    reported.get("Name").and_then(Value::as_str),
                    reported.get("EventIntegrationArn").and_then(Value::as_str),
                    reported
                        .get("EventFilter")
                        .and_then(|filter| filter.get("Source"))
                        .and_then(Value::as_str),
                ),
                (Some(handle.as_str()), Some(arn.as_str()), Some(source)),
                "case {case:?}: expected the integration to report the name, ARN and source the \
                 stack published, got {reported}"
            );
            let declared = row.properties.as_object().expect("the row's properties");
            for member in ["EventBridgeBus", "Description"] {
                if let Some(expected) = declared.get(member) {
                    assert_eq!(
                        reported.get(member),
                        Some(expected),
                        "case {case:?}: expected {member} to reach the integration as {expected}, \
                         got {reported}"
                    );
                }
            }
        }
    }

    // Every tag the declaration asked for is one that service holds on the resource, beside the
    // ones CloudFormation records on a resource it provisions.
    let held = listed_tags(&router, &arn).await;
    for (key, value) in &row.tags {
        assert_eq!(
            held.get(*key).and_then(Value::as_str),
            Some(*value),
            "case {case:?}: expected the declared tag {key:?} on the resource, got {held}"
        );
    }
    assert_eq!(
        held.get("aws:cloudformation:logical-id")
            .and_then(Value::as_str),
        Some(DECLARED),
        "case {case:?}: expected the tags CloudFormation records on a resource it provisions, \
         got {held}"
    );

    // Deleting the stack takes the resource away in the service that owns it, which is what makes
    // a stack's resources the stack's own rather than leftovers.
    let (status, deleted) = call(&router, "DeleteStack", &[member("StackName", row.stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    settle_the_deletion(&router, row, case, &handle).await;
    let (status, gone) = match row.resource {
        Resource::Application => get_application(&router, &handle).await,
        Resource::EventIntegration { .. } => get_event_integration(&router, &handle).await,
    };
    assert_eq!(
        (status, gone.get("__type").and_then(Value::as_str)),
        (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
        "case {case:?}: expected the resource to be gone with the stack, got {status} with {gone}"
    );
    assert!(
        listed_applications(&router).await.is_empty()
            && listed_event_integrations(&router).await.is_empty(),
        "case {case:?}: expected AppIntegrations to list nothing once the stack is gone"
    );
}

/// Wait until the resource the stack published is gone from the owning service.
///
/// Waits for the CONDITION rather than for a span, under the harness's own generous deadline, so
/// a loaded host cannot decide the outcome.
async fn settle_the_deletion(
    router: &MultiServiceRouter,
    row: &Row,
    case: &str,
    identifier: &str,
) {
    let deadline = std::time::Instant::now() + crate::harness::SETTLE_DEADLINE;
    loop {
        let (status, body) = match row.resource {
            Resource::Application => get_application(router, identifier).await,
            Resource::EventIntegration { .. } => get_event_integration(router, identifier).await,
        };
        if status != 200 {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {identifier} to be gone from AppIntegrations, still got \
             {status} with {body}"
        );
        tokio::time::sleep(crate::harness::SETTLE_POLL_INTERVAL).await;
    }
}

/// A changed declaration of the members the owning service's updates carry reaches the resource
/// the stack already has, under the SAME identity: `UpdateApplication` takes everything about an
/// application but its namespace by the ARN that service minted, and `UpdateEventIntegration`
/// takes a new description by the integration's own name — so the resource is modified rather
/// than replaced.
#[tokio::test]
async fn a_changed_declaration_reaches_the_resource_the_stack_has() {
    let router = router();
    let case = "an application and an event integration re-described";
    let stack_name = "appintegrations-updated";
    let template_of = |description: &str, application_name: &str| {
        json!({
            "Resources": {
                "App": {
                    "Type": APPLICATION,
                    "Properties": {
                        "Name": application_name,
                        "Namespace": "cfn-appint-updated-namespace",
                        "Description": description,
                        "ApplicationSourceConfig": {
                            "ExternalUrlConfig": { "AccessUrl": "https://example.com/updated" }
                        },
                    },
                },
                "Events": {
                    "Type": EVENT_INTEGRATION,
                    "Properties": {
                        "Name": "cfn-appint-updated-events",
                        "EventBridgeBus": "cfn-appint-updated-bus",
                        "EventFilter": {"Source": "aws.partner/example.com/9012"},
                        "Description": description,
                    },
                },
            },
            "Outputs": {
                "AppArn": {"Value": {"Fn::GetAtt": ["App", "ApplicationArn"]}},
                "EventsRef": {"Value": {"Ref": "Events"}},
            },
        })
        .to_string()
    };

    let (status, body) = create_stack(
        &router,
        stack_name,
        &template_of("the first description", "cfn-appint-before"),
        &[],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack_name).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack_name).await
    );
    let (_, described) = describe_stack(&router, stack_name).await;
    let application_arn = output_value(&described, "AppArn")
        .unwrap_or_else(|| panic!("case {case:?}: no AppArn output in {described}"));
    let integration_name = output_value(&described, "EventsRef")
        .unwrap_or_else(|| panic!("case {case:?}: no EventsRef output in {described}"));

    let (status, updated) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack_name),
            member(
                "TemplateBody",
                &template_of("the second description", "cfn-appint-after"),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {updated}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack_name).await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the update to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack_name).await
    );

    // The SAME application, renamed and re-described in place under the identity the first
    // deployment published.
    let (status, reported) = get_application(&router, &application_arn).await;
    assert_eq!(
        (
            status,
            reported.get("Name").and_then(Value::as_str),
            reported.get("Description").and_then(Value::as_str),
        ),
        (200, Some("cfn-appint-after"), Some("the second description")),
        "case {case:?}: expected the declared name and description to reach the application, got \
         {status} with {reported}"
    );
    assert_eq!(
        listed_applications(&router).await,
        vec![application_arn.clone()],
        "case {case:?}: expected the update to leave one application, under {application_arn:?}"
    );

    // ...and the SAME event integration, re-described under the name it was created with.
    let (status, reported) = get_event_integration(&router, &integration_name).await;
    assert_eq!(
        (
            status,
            reported.get("Description").and_then(Value::as_str),
        ),
        (200, Some("the second description")),
        "case {case:?}: expected the declared description to reach the integration, got {status} \
         with {reported}"
    );
    assert_eq!(
        listed_event_integrations(&router).await,
        vec![integration_name.clone()],
        "case {case:?}: expected the update to leave one integration, under {integration_name:?}"
    );
}

/// The validation RESULTS the operation's own events report for `stack`: one tuple per event
/// carrying a validation, in the order they are reported.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// The pattern the catalogue the stage judges against holds for one property of one type, read
/// from that catalogue rather than restated here, so the suite and the rule cannot drift apart.
fn pattern_of(resource_type: &str, property: &[&str]) -> &'static str {
    PATTERNED_PROPERTIES
        .iter()
        .find(|row| row.resource_type == resource_type && row.property == property)
        .map(|row| row.pattern)
        .unwrap_or_else(|| panic!("the pattern of {resource_type} {property:?} is catalogued"))
}

/// One row of [`a_value_outside_its_published_pattern_fails_property_validation`]: the properties
/// a template declares, and the property whose value the stage must refuse — `None` for a
/// document every value of which its pattern admits.
struct PatternRow {
    case: &'static str,
    stack_name: &'static str,
    resource_type: &'static str,
    properties: Value,
    /// The member CHAIN the stage must report, and the value it judged there.
    refused: Option<(&'static [&'static str], &'static str)>,
}

/// The rows differ along what the rule generalises over: which of the two types declares the
/// judged property, the DEPTH it sits at (a property of the resource, a member inside a
/// structured property), the form of the rejected value (text that names no source at all, a
/// prefix of an admitted form, a character outside an alphabet), and both of the forms the
/// source's own pattern admits.
fn pattern_rows() -> Vec<PatternRow> {
    vec![
        // The recorded case: an event source that is no published source at all.
        PatternRow {
            case: "an event source that names no published source at all",
            stack_name: "appintegrations-source-invalid",
            resource_type: EVENT_INTEGRATION,
            properties: json!({
                "Name": "cfn-appint-invalid-source",
                "EventBridgeBus": "cfn-appint-bus",
                "EventFilter": {"Source": "not-a-valid-source"},
            }),
            refused: Some((&["EventFilter", "Source"], "not-a-valid-source")),
        },
        // A value that opens like an admitted one and stops short of it: the partner form takes
        // the partner's own path after the slash.
        PatternRow {
            case: "an event source that is the partner prefix without a partner path",
            stack_name: "appintegrations-source-prefix",
            resource_type: EVENT_INTEGRATION,
            properties: json!({
                "Name": "cfn-appint-prefix-source",
                "EventBridgeBus": "cfn-appint-bus",
                "EventFilter": {"Source": "aws.partner"},
            }),
            refused: Some((&["EventFilter", "Source"], "aws.partner")),
        },
        // ...and both forms the pattern admits, which the stage lets through.
        PatternRow {
            case: "an event source naming a partner event source",
            stack_name: "appintegrations-source-partner",
            resource_type: EVENT_INTEGRATION,
            properties: json!({
                "Name": "cfn-appint-partner-source",
                "EventBridgeBus": "cfn-appint-bus",
                "EventFilter": {"Source": "aws.partner/example.com/3456"},
            }),
            refused: None,
        },
        PatternRow {
            case: "an event source naming Amazon Connect Cases",
            stack_name: "appintegrations-source-cases",
            resource_type: EVENT_INTEGRATION,
            properties: json!({
                "Name": "cfn-appint-cases-source",
                "EventBridgeBus": "cfn-appint-bus",
                "EventFilter": {"Source": "aws.cases"},
            }),
            refused: None,
        },
        // A property of the resource itself rather than one nested inside a structure: the
        // integration's own name, over the alphabet its published form states.
        PatternRow {
            case: "an event integration name carrying a space, which its alphabet does not admit",
            stack_name: "appintegrations-integration-name-spaced",
            resource_type: EVENT_INTEGRATION,
            properties: json!({
                "Name": "cfn appint spaced",
                "EventBridgeBus": "cfn-appint-bus",
                "EventFilter": {"Source": "aws.cases"},
            }),
            refused: Some((&["Name"], "cfn appint spaced")),
        },
        // The other TYPE of the same owning service, so the rule is not about one type: an
        // application namespace carrying a character its alphabet does not admit.
        PatternRow {
            case: "an application namespace carrying a space",
            stack_name: "appintegrations-namespace-spaced",
            resource_type: APPLICATION,
            properties: json!({
                "Name": "cfn-appint-namespace-case",
                "Namespace": "cfn appint spaced",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                },
            }),
            refused: Some((&["Namespace"], "cfn appint spaced")),
        },
        // ...and an application NAME carrying the space its own alphabet does admit, which the
        // same stage lets through: the two properties of one type are held to different forms.
        PatternRow {
            case: "an application name carrying the space its alphabet admits",
            stack_name: "appintegrations-name-spaced",
            resource_type: APPLICATION,
            properties: json!({
                "Name": "cfn appint named",
                "Namespace": "cfn-appint-named-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                },
            }),
            refused: None,
        },
    ]
}

/// RULE: a declared property value outside the pattern its resource type's schema publishes for
/// that property fails the stage that runs before any provider is invoked — one
/// `VALIDATION_ERROR` operation event for the resource that declared it, quoting the value and
/// the pattern at the property's own pointer in the submitted template — and the stack rolls back
/// having created nothing in the owning service; a value the pattern admits passes the stage.
#[tokio::test]
async fn a_value_outside_its_published_pattern_fails_property_validation() {
    for row in pattern_rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let template = json!({
            "Resources": {
                DECLARED: {"Type": row.resource_type, "Properties": row.properties}
            }
        })
        .to_string();

        let (code, created) = create_stack(&router, row.stack_name, &template, &[]).await;
        assert!(
            !created.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: both AppIntegrations types are ones CloudFormation publishes, so the \
             template-format refusal is never the answer; got {created}"
        );
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares a type AWS publishes \
             — got {code} {created}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack_name).await;
        let results = validation_results(&router, case, row.stack_name).await;
        let Some((property, judged)) = row.refused else {
            assert!(
                results.is_empty(),
                "case {case:?}: expected a value its pattern admits to pass the stage, got \
                 {results:?}"
            );
            assert_eq!(
                settled, "CREATE_COMPLETE",
                "case {case:?}: expected the stack to complete, got {settled:?} with failure \
                 reasons {:?}",
                stack_event_reasons(&router, REGION, row.stack_name).await
            );
            continue;
        };
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected a value outside its pattern to roll the stack back, got \
             {settled:?}"
        );
        assert_eq!(
            results,
            vec![(
                DECLARED.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                pattern_failure_reason(judged, pattern_of(row.resource_type, property)),
                format!("/Resources/{DECLARED}/Properties/{}", property.join("/")),
            )],
            "case {case:?}: expected the one validation result the refused value owes, got \
             {results:?}"
        );
        // Nothing was created in the owning service: the operation failed before any provider was
        // invoked, so no client can read a resource the stack never deployed.
        assert!(
            listed_applications(&router).await.is_empty()
                && listed_event_integrations(&router).await.is_empty(),
            "case {case:?}: expected AppIntegrations to hold nothing for a refused declaration"
        );
    }
}

/// RULE: a property a resource type's schema publishes as REQUIRED that the declaration does not
/// carry fails the same pre-deployment stage, reported as `Required property [<member>] not
/// found` at the resource's own property document — so no call of the owning service is made for
/// a declaration that describes no resource it could create.
///
/// The rows span both types and the kinds of required property each publishes: the NAME either
/// type is created under, the namespace an application lives in and the filter an event
/// integration selects its events with.
#[tokio::test]
async fn a_declaration_missing_a_required_property_fails_property_validation() {
    let rows: &[(&str, &str, &str, &str, Value)] = &[
        (
            "an application stating no Name",
            "appintegrations-application-unnamed",
            APPLICATION,
            "Name",
            json!({
                "Namespace": "cfn-appint-unnamed-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/unnamed" }
                },
            }),
        ),
        (
            "an application stating no Namespace",
            "appintegrations-application-no-namespace",
            APPLICATION,
            "Namespace",
            json!({
                "Name": "cfn-appint-no-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                },
            }),
        ),
        (
            "an event integration stating no Name",
            "appintegrations-event-integration-unnamed",
            EVENT_INTEGRATION,
            "Name",
            json!({
                "EventBridgeBus": "cfn-appint-unnamed-bus",
                "EventFilter": {"Source": "aws.cases"},
            }),
        ),
        (
            "an event integration stating no EventFilter",
            "appintegrations-event-integration-no-filter",
            EVENT_INTEGRATION,
            "EventFilter",
            json!({
                "Name": "cfn-appint-no-filter",
                "EventBridgeBus": "cfn-appint-bus",
            }),
        ),
    ];
    for (case, stack_name, resource_type, missing, properties) in rows {
        // A router of its own per row, for the reason the table above states.
        let router = router();
        let template = json!({
            "Resources": {
                DECLARED: {"Type": resource_type, "Properties": properties}
            }
        })
        .to_string();

        let (code, created) = create_stack(&router, stack_name, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares a type AWS publishes \
             — got {code} {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack_name).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected a declaration missing a required property to roll the stack \
             back, got {settled:?}"
        );
        assert_eq!(
            validation_results(&router, case, stack_name).await,
            vec![(
                DECLARED.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                missing_property_reason(missing),
                format!("/Resources/{DECLARED}/Properties"),
            )],
            "case {case:?}: expected the one validation result the missing property owes"
        );
        assert!(
            listed_applications(&router).await.is_empty()
                && listed_event_integrations(&router).await.is_empty(),
            "case {case:?}: expected AppIntegrations to hold nothing for a refused declaration"
        );
    }
}
