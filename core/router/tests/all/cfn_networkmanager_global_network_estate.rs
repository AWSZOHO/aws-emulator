// SPDX-License-Identifier: CC0-1.0

//! The AWS Network Manager global-network estate deployed as infrastructure-as-code, which is
//! the normal way these resources are created.
//!
//! The rule under test: **a resource type CloudFormation's registry publishes is accepted by
//! template validation and PROVISIONED by the owning service's own create — so the stack
//! reaches `CREATE_COMPLETE`, the handle it publishes for each resource is the identity that
//! type's primary identifier names, the resource is one the owning service's own read returns,
//! and `DeleteStack` takes it away again. `Template format error: Unrecognized resource types:
//! [<types>]` is reserved for a type the registry does NOT publish, and nothing is created for
//! such a template.**
//!
//! The rows span the class the rule generalises over rather than one resource: a global network,
//! whose id AWS Network Manager mints and whose `Ref` returns it; the site, the two devices, the
//! link and the device-to-device connection inside one, each identified by that global network
//! TOGETHER WITH the id that service mints for it; and the three BINDINGS a template declares
//! over them — a device wired to a link (a triple), a transit gateway registered with the
//! network and a customer gateway associated with a device (each a pair keyed by an ARN) — which
//! that service mints nothing for. So the rows differ in the SHAPE of the identity the stack
//! publishes, in how the owning service reads the object back, and in whether the type is an
//! object of that service or a binding between other resources.
//!
//! The negative half is a second test: one type name of the same namespace that the registry
//! does not publish, which must still be the refusal above, with the stack never minted.
//!
//! Nothing here is asserted about how fast the host ran: the deployment and the teardown are
//! each waited for by polling for the stack's TERMINAL status under a generous deadline.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The wire helpers this test crate keeps in one place: the awsQuery request builder every
// CloudFormation suite calls, the raw request sender a REST service is reached through, and the
// Region they are signed for.
use crate::cloudformation_metric_stream_exports_to_s3::{cloudformation, send, REGION};
use crate::query_wire::{element, elements, form_encode, pairs_of, physical_ids_of};

/// AWS Network Manager's signing name, from its model (`sigv4Name: networkmanager`) — the
/// routing key the assembled emulator claims its requests by.
const NETWORKMANAGER: &str = "networkmanager";

/// The separator CloudFormation joins the parts of a COMPOSITE physical resource id with, which
/// is what a type whose primary identifier names several properties publishes through `Ref`.
const IDENTITY_SEPARATOR: &str = "|";

/// The stack this suite deploys, and the terminal statuses it is waited for.
const STACK: &str = "networkmanager-global-network-estate";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// How long a deployment or a teardown is waited for, and how often the stack is re-read while
/// waiting: the condition is the stack's own terminal status, so the budget is generous enough
/// that a loaded host does not fail a row the clock would have served.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row: the resource the template declares, how many parts the identity the stack publishes
/// for it carries, and how AWS Network Manager's own read finds it again.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What this row is, for every assertion's message.
    case: &'static str,
    /// The logical id the template declares it under.
    logical: &'static str,
    /// The type the template declares.
    resource_type: &'static str,
    /// The segment of `/global-networks/{GlobalNetworkId}/…` the read lists; EMPTY for the
    /// global network itself, which is listed under no parent.
    collection: &'static str,
    /// The query parameters the read narrows that listing by, one for each identity part after
    /// the global network — the `@httpQuery` bindings of that read's own operation.
    queries: &'static [&'static str],
    /// The member of the read's answer that carries the listing.
    listed: &'static str,
    /// The members of a listed record that report those same identity parts, from that
    /// service's own shape for the object.
    reported: &'static [&'static str],
}

/// The rows, one per `AWS::NetworkManager::*` type the template below declares.
///
/// The collections, query parameters, listing members and record members are each read off that
/// service's own model — `smithy_query(query="operation",operation="DescribeGlobalNetworks,\
/// GetSites,GetDevices,GetLinks,GetConnections,GetLinkAssociations,\
/// GetTransitGatewayRegistrations,GetCustomerGatewayAssociations")` for the bindings, and
/// `smithy_query(query="shape",shape="GlobalNetwork,Site,Device,Link,Connection,LinkAssociation,\
/// TransitGatewayRegistration,CustomerGatewayAssociation")` for the members each record carries.
const ROWS: &[Row] = &[
    Row {
        case: "the global network, whose id that service mints",
        logical: "GlobalNetwork",
        resource_type: "AWS::NetworkManager::GlobalNetwork",
        collection: "",
        queries: &["globalNetworkIds"],
        listed: "GlobalNetworks",
        reported: &["GlobalNetworkId"],
    },
    Row {
        case: "the site inside it",
        logical: "Site",
        resource_type: "AWS::NetworkManager::Site",
        collection: "sites",
        queries: &["siteIds"],
        listed: "Sites",
        reported: &["SiteId"],
    },
    Row {
        case: "the first device at that site",
        logical: "DeviceA",
        resource_type: "AWS::NetworkManager::Device",
        collection: "devices",
        queries: &["deviceIds"],
        listed: "Devices",
        reported: &["DeviceId"],
    },
    Row {
        case: "the second device at that site",
        logical: "DeviceB",
        resource_type: "AWS::NetworkManager::Device",
        collection: "devices",
        queries: &["deviceIds"],
        listed: "Devices",
        reported: &["DeviceId"],
    },
    Row {
        case: "the link at that site",
        logical: "Link",
        resource_type: "AWS::NetworkManager::Link",
        collection: "links",
        queries: &["linkIds"],
        listed: "Links",
        reported: &["LinkId"],
    },
    Row {
        case: "the connection between the two devices",
        logical: "Connection",
        resource_type: "AWS::NetworkManager::Connection",
        collection: "connections",
        queries: &["connectionIds"],
        listed: "Connections",
        reported: &["ConnectionId"],
    },
    Row {
        case: "the association of the first device with the link",
        logical: "LinkAssociation",
        resource_type: "AWS::NetworkManager::LinkAssociation",
        collection: "link-associations",
        queries: &["deviceId", "linkId"],
        listed: "LinkAssociations",
        reported: &["DeviceId", "LinkId"],
    },
    Row {
        case: "the transit gateway registered with the global network",
        logical: "Registration",
        resource_type: "AWS::NetworkManager::TransitGatewayRegistration",
        collection: "transit-gateway-registrations",
        queries: &["transitGatewayArns"],
        listed: "TransitGatewayRegistrations",
        reported: &["TransitGatewayArn"],
    },
    Row {
        case: "the customer gateway associated with the first device",
        logical: "CgwAssociation",
        resource_type: "AWS::NetworkManager::CustomerGatewayAssociation",
        collection: "customer-gateway-associations",
        queries: &["customerGatewayArns"],
        listed: "CustomerGatewayAssociations",
        reported: &["CustomerGatewayArn"],
    },
];

/// The transit gateway the registration names: an Amazon EC2 ARN of the form that service's own
/// `TransitGatewayArn` fixes, in this suite's Region and owned by the account the emulator
/// signs for — which is what `RegisterTransitGateway` holds a registration to.
fn transit_gateway_arn() -> String {
    format!(
        "arn:aws:ec2:{REGION}:{}:transit-gateway/tgw-0123456789abcdef0",
        ::engine::emulator_account_id()
    )
}

/// The customer gateway the association names, of the form `CustomerGatewayArn` fixes, in the
/// same Region — which is where the registration above puts a transit gateway the gateway can
/// reach a VPN attachment on.
fn customer_gateway_arn() -> String {
    format!(
        "arn:aws:ec2:{REGION}:{}:customer-gateway/cgw-0123456789abcdef0",
        ::engine::emulator_account_id()
    )
}

/// The estate, as a client declares it: the global network, the site, two devices and a link in
/// it, the connection between the devices, and the three bindings over them. Every reference is
/// an intrinsic over the resource it names — `Ref` for the global network, whose `Ref` returns
/// the minted id, and `Fn::GetAtt` for the ids the other objects publish.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a NetworkManager global-network estate deployed by template",
        "Resources": {
            "GlobalNetwork": {
                "Type": "AWS::NetworkManager::GlobalNetwork",
                "Properties": { "Description": "the estate this suite deploys" }
            },
            "Site": {
                "Type": "AWS::NetworkManager::Site",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "Description": "the one site of the estate",
                    "Location": {
                        "Address": "1 Example Way",
                        "Latitude": "47.6062",
                        "Longitude": "-122.3321"
                    }
                }
            },
            "DeviceA": {
                "Type": "AWS::NetworkManager::Device",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "SiteId": { "Fn::GetAtt": ["Site", "SiteId"] },
                    "Description": "the first device",
                    "Type": "router",
                    "Vendor": "example",
                    "Model": "edge-a"
                }
            },
            "DeviceB": {
                "Type": "AWS::NetworkManager::Device",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "SiteId": { "Fn::GetAtt": ["Site", "SiteId"] },
                    "Description": "the second device",
                    "Type": "router",
                    "Vendor": "example",
                    "Model": "edge-b"
                }
            },
            "Link": {
                "Type": "AWS::NetworkManager::Link",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "SiteId": { "Fn::GetAtt": ["Site", "SiteId"] },
                    "Bandwidth": { "UploadSpeed": 10, "DownloadSpeed": 50 },
                    "Provider": "example-carrier",
                    "Type": "broadband"
                }
            },
            "LinkAssociation": {
                "Type": "AWS::NetworkManager::LinkAssociation",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "DeviceId": { "Fn::GetAtt": ["DeviceA", "DeviceId"] },
                    "LinkId": { "Fn::GetAtt": ["Link", "LinkId"] }
                }
            },
            "Connection": {
                "Type": "AWS::NetworkManager::Connection",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "DeviceId": { "Fn::GetAtt": ["DeviceA", "DeviceId"] },
                    "ConnectedDeviceId": { "Fn::GetAtt": ["DeviceB", "DeviceId"] },
                    "Description": "the device-to-device connection"
                }
            },
            "Registration": {
                "Type": "AWS::NetworkManager::TransitGatewayRegistration",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "TransitGatewayArn": transit_gateway_arn()
                }
            },
            "CgwAssociation": {
                "Type": "AWS::NetworkManager::CustomerGatewayAssociation",
                // The gateway can only be associated once the global network holds a transit
                // gateway registered in the gateway's Region, and a link stated here must
                // already be associated with the device — both of which this stack declares, so
                // the order is stated rather than left to chance.
                "DependsOn": ["Registration", "LinkAssociation"],
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "CustomerGatewayArn": customer_gateway_arn(),
                    "DeviceId": { "Fn::GetAtt": ["DeviceA", "DeviceId"] },
                    "LinkId": { "Fn::GetAtt": ["Link", "LinkId"] }
                }
            }
        },
        "Outputs": {
            "GlobalNetworkId": { "Value": { "Ref": "GlobalNetwork" } }
        }
    })
    .to_string()
}

/// The two services this estate spans, on ONE engine: the stack is deployed through
/// CloudFormation and every resource it reports created is read back through the service that
/// owns it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's concern, not either of these services'.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_networkmanager_networkmanager::EmulatedService::new(engine),
    );
    router
}

#[tokio::test]
async fn a_declared_networkmanager_estate_deploys_and_every_object_reads_back() {
    let router = emulator();
    let body = template();

    // ---- The template a client submits is ACCEPTED and mints a stack id. ----
    let (status, created) = cloudformation(
        &router,
        "CreateStack",
        &[("StackName", STACK), ("TemplateBody", &body)],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {created}"
    );
    assert!(
        created.contains("<StackId>"),
        "expected CreateStack to report a StackId, got {created}"
    );
    let stack_id = element(&created, "StackId");

    // ---- ...and the stack provisions every declared resource. ----
    let described = await_settled(&router, STACK, CREATE_COMPLETE).await;
    let reported = element(&described, "StackStatus");
    if reported != CREATE_COMPLETE {
        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", STACK)]).await;
        let failures: Vec<String> = elements(&events, "ResourceStatusReason");
        panic!(
            "expected the stack to reach {CREATE_COMPLETE}, got {reported} with resource \
             failures {failures:?}"
        );
    }

    let published = stack_resources(&router).await;
    let recorded_types = stack_resource_types(&router).await;
    let global_network = published
        .get("GlobalNetwork")
        .unwrap_or_else(|| panic!("the stack publishes a handle for GlobalNetwork, got {published:?}"))
        .clone();

    for row in ROWS {
        let identity = published.get(row.logical).unwrap_or_else(|| {
            panic!(
                "case {:?}: the stack publishes a handle for {}, got {published:?}",
                row.case, row.logical
            )
        });
        let parts: Vec<&str> = identity.split(IDENTITY_SEPARATOR).collect();

        // The stack records the resource under the type the template declared, which is the
        // registry type validation accepted.
        assert_eq!(
            recorded_types.get(row.logical).map(String::as_str),
            Some(row.resource_type),
            "case {:?}: expected the stack to record {} as {}, got {recorded_types:?}",
            row.case,
            row.logical,
            row.resource_type
        );

        // The identity is the type's own primary identifier: one part for the global network,
        // whose id that service mints, and the global network plus what each other type is
        // named by for everything inside it.
        let expected_parts = row.reported.len() + usize::from(!row.collection.is_empty());
        assert_eq!(
            parts.len(),
            expected_parts,
            "case {:?}: expected the published identity to carry {expected_parts} part(s), got \
             {identity:?}",
            row.case
        );
        if !row.collection.is_empty() {
            assert_eq!(
                parts[0], global_network,
                "case {:?}: expected the identity to name the global network {global_network:?}, \
                 got {identity:?}",
                row.case
            );
        }

        // ...and the object is one AWS Network Manager's OWN read returns, under exactly those
        // values.
        let keys = &parts[usize::from(!row.collection.is_empty())..];
        let records = read_back(&router, row, &parts).await;
        assert_eq!(
            records.len(),
            1,
            "case {:?}: expected that service's own read to return exactly the object the stack \
             published {identity:?}, got {records:?}",
            row.case
        );
        let record = &records[0];
        for (member, expected) in row.reported.iter().zip(keys) {
            assert_eq!(
                record.get(*member).and_then(Value::as_str),
                Some(*expected),
                "case {:?}: expected the record's {member} to be {expected:?}, got {record:?}",
                row.case
            );
        }
        if !row.collection.is_empty() {
            assert_eq!(
                record.get("GlobalNetworkId").and_then(Value::as_str),
                Some(global_network.as_str()),
                "case {:?}: expected the record to report the global network \
                 {global_network:?}, got {record:?}",
                row.case
            );
        }
    }

    // ---- DeleteStack takes the whole estate away. The global network can only be deleted once
    // nothing of it is left, so a stack that reaches DELETE_COMPLETE with the network gone is
    // one whose children were removed before it. ----
    let (status, deleted) =
        cloudformation(&router, "DeleteStack", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let described = await_settled(&router, &stack_id, DELETE_COMPLETE).await;
    let reported = element(&described, "StackStatus");
    assert_eq!(
        reported, DELETE_COMPLETE,
        "expected the stack to reach {DELETE_COMPLETE}, got {described}"
    );
    let held = global_network_ids(&router).await;
    assert!(
        !held.contains(&global_network),
        "expected the deleted stack to leave no global network {global_network:?}, got {held:?}"
    );
}

#[tokio::test]
async fn a_type_the_registry_does_not_publish_is_still_a_template_format_error() {
    let router = emulator();
    // The same namespace, with a resource name CloudFormation's registry does not publish —
    // which is what the refusal is reserved for.
    let unpublished = "AWS::NetworkManager::NotAThing";
    let body = json!({
        "Resources": {
            "Unknown": { "Type": unpublished, "Properties": {} }
        }
    })
    .to_string();
    let stack = "networkmanager-unpublished-type";
    let (status, refused) = cloudformation(
        &router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &body)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {unpublished:?}: expected HTTP 400 from CreateStack, got {status} with {refused}"
    );
    assert_eq!(
        element(&refused, "Code"),
        "ValidationError",
        "case {unpublished:?}: expected a ValidationError, got {refused}"
    );
    assert_eq!(
        element(&refused, "Message"),
        format!("Template format error: Unrecognized resource types: [{unpublished}]"),
        "case {unpublished:?}: expected the unrecognized-types refusal, got {refused}"
    );
    // ...and nothing was minted for it.
    let (status, described) =
        cloudformation(&router, "DescribeStacks", &[("StackName", stack)]).await;
    assert_eq!(
        status, 400,
        "case {unpublished:?}: expected the refused stack not to exist, got {status} with \
         {described}"
    );
}

/// Re-read the stack `identifier` names until it reports `terminal`, or until the deadline
/// passes; answers the last `DescribeStacks` body either way, so the caller's assertion quotes
/// what the stack really reported.
///
/// A DELETED stack is only readable by its stack ID — `DescribeStacks` by NAME answers that no
/// such stack exists once it is gone — so the teardown is waited for by the id `CreateStack`
/// answered with.
async fn await_settled(router: &MultiServiceRouter, identifier: &str, terminal: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", identifier)]).await;
        if status == 200 {
            let reported = element(&described, "StackStatus");
            if reported == terminal || reported.ends_with("_FAILED") || reported.contains("ROLLBACK")
            {
                return described;
            }
        }
        if Instant::now() >= deadline {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The handle the stack published for each of its resources, keyed by logical id.
async fn stack_resources(router: &MultiServiceRouter) -> BTreeMap<String, String> {
    let (status, body) =
        cloudformation(router, "DescribeStackResources", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeStackResources, got {status} with {body}"
    );
    physical_ids_of(&body)
}

/// The type the stack records each of its resources under, keyed by logical id.
async fn stack_resource_types(router: &MultiServiceRouter) -> BTreeMap<String, String> {
    let (status, body) =
        cloudformation(router, "DescribeStackResources", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeStackResources, got {status} with {body}"
    );
    pairs_of(&body, "LogicalResourceId", "ResourceType")
}

/// The records AWS Network Manager's own read returns for the object the stack published, found
/// by the identity's own parts.
async fn read_back(router: &MultiServiceRouter, row: &Row, parts: &[&str]) -> Vec<Value> {
    let uri = if row.collection.is_empty() {
        format!("/global-networks?{}={}", row.queries[0], form_encode(parts[0]))
    } else {
        let mut uri = format!("/global-networks/{}/{}", parts[0], row.collection);
        for (index, query) in row.queries.iter().enumerate() {
            uri.push(if index == 0 { '?' } else { '&' });
            uri.push_str(&format!("{query}={}", form_encode(parts[index + 1])));
        }
        uri
    };
    let (status, body) = send(router, NETWORKMANAGER, "GET", &uri, &[], Vec::new()).await;
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from that service's own read of {uri}, got {status} with \
         {text}",
        row.case
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!(
            "case {:?}: expected a JSON answer from {uri}, got {text} ({error})",
            row.case
        )
    });
    answered
        .get(row.listed)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Every global network the account holds, read through that service's own unfiltered listing.
async fn global_network_ids(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = send(router, NETWORKMANAGER, "GET", "/global-networks", &[], Vec::new())
        .await;
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeGlobalNetworks, got {status} with {text}"
    );
    let answered: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("expected a JSON answer, got {text} ({error})"));
    answered
        .get("GlobalNetworks")
        .and_then(Value::as_array)
        .map(|held| {
            held.iter()
                .filter_map(|network| {
                    network
                        .get("GlobalNetworkId")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}
