// SPDX-License-Identifier: CC0-1.0

//! The `AWS::NetworkManager::*` resource types a template may DECLARE: every operation that
//! submits a template admits a body declaring one, and the catalogue entries behind that say
//! how a resource of each type is identified.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted and the type
//! is identified by its published primary identifier** — the half of the rule this crate owns
//! on its own. It is the mirror of `unrecognized_resource_types.rs`, which pins the other
//! direction: a type CloudFormation does NOT know is refused `Template format error:
//! Unrecognized resource types: [<types>]`, and that refusal must never be the answer for a
//! type AWS publishes.
//!
//! What the stack then DOES with each declaration — the call to AWS Network Manager's own
//! `CreateGlobalNetwork`, `CreateSite`, `CreateDevice`, `CreateLink`, `CreateConnection`,
//! `AssociateLink`, `RegisterTransitGateway` and `AssociateCustomerGateway`, the objects that
//! service holds afterwards, and their removal with the stack — needs that service mounted
//! beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cfn_networkmanager_global_network_estate.rs`). This suite asserts
//! admission and identity alone, which is what a client sees before any resource is attempted.
//!
//! The rows span the whole namespace this catalogue publishes rather than one type, and they
//! differ along what the rule generalises over: the GLOBAL NETWORK, identified by the id that
//! service mints; the four OBJECTS inside one, each identified by that network together with
//! an id it mints; and the three BINDINGS over them, each identified by exactly what its own
//! declaration states — a pair keyed by another service's ARN, or a triple. The template
//! spellings (JSON and YAML), the number of declarations in one body and standing beside a
//! resource of another type are varied too.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which
/// no row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The transit gateway and customer gateway the two ARN-keyed bindings name: Amazon EC2 ARNs of
/// the forms `TransitGatewayArn` and `CustomerGatewayArn` take.
const TRANSIT_GATEWAY_ARN: &str = "arn:aws:ec2:us-east-1:000000000000:transit-gateway/tgw-0123456789abcdef0";
const CUSTOMER_GATEWAY_ARN: &str =
    "arn:aws:ec2:us-east-1:000000000000:customer-gateway/cgw-0123456789abcdef0";

/// One row: the type under test, the properties its published primary identifier names, and a
/// template body declaring it.
struct Row {
    case: &'static str,
    resource_type: &'static str,
    /// The properties a client names an existing resource of the type by, in the order a
    /// summary reports them — the type's `primaryIdentifier`.
    identity: &'static [&'static str],
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The GLOBAL NETWORK, whose id AWS Network Manager mints: the declaration states only
        // a description, and `Ref` returns that id.
        Row {
            case: "a global network, with Ref read back",
            resource_type: "AWS::NetworkManager::GlobalNetwork",
            identity: &["Id"],
            stack_name: "networkmanager-global-network",
            template: r#"{"AWSTemplateFormatVersion": "2010-09-09",
                 "Resources": {"GlobalNetwork": {"Type": "AWS::NetworkManager::GlobalNetwork",
                   "Properties": {"Description": "a declared global network"}}},
                 "Outputs": {"Id": {"Value": {"Ref": "GlobalNetwork"}}}}"#
                .to_string(),
        },
        // A SITE of such a network, in the YAML spelling and carrying the type's own `Tags`.
        Row {
            case: "a site of a global network, in the YAML spelling",
            resource_type: "AWS::NetworkManager::Site",
            identity: &["GlobalNetworkId", "SiteId"],
            stack_name: "networkmanager-site",
            template: "\
Resources:
  Site:
    Type: AWS::NetworkManager::Site
    Properties:
      GlobalNetworkId: global-network-0123456789abcdef0
      Description: a declared site
      Location:
        Address: 1 Example Way
        Latitude: \"47.6062\"
        Longitude: \"-122.3321\"
      Tags:
        - Key: team
          Value: networking
Outputs:
  SiteId:
    Value: !GetAtt Site.SiteId
"
            .to_string(),
        },
        // Two DEVICES in one body, beside a resource of another type: the catalogue admits
        // every type a body declares or none of them.
        Row {
            case: "two devices beside a resource of another type",
            resource_type: "AWS::NetworkManager::Device",
            identity: &["GlobalNetworkId", "DeviceId"],
            stack_name: "networkmanager-devices",
            template: r#"{"Resources": {
                 "DeviceA": {"Type": "AWS::NetworkManager::Device",
                   "Properties": {"GlobalNetworkId": "global-network-0123456789abcdef0",
                     "SiteId": "site-0123456789abcdef0", "Type": "router",
                     "Vendor": "example", "Model": "edge-a"}},
                 "DeviceB": {"Type": "AWS::NetworkManager::Device",
                   "Properties": {"GlobalNetworkId": "global-network-0123456789abcdef0",
                     "SiteId": "site-0123456789abcdef0"}},
                 "Topic": {"Type": "AWS::SNS::Topic",
                   "Properties": {"TopicName": "networkmanager-devices-topic"}}}}"#
                .to_string(),
        },
        // A LINK, whose bandwidth is a structured property rather than a scalar.
        Row {
            case: "a link with a structured bandwidth",
            resource_type: "AWS::NetworkManager::Link",
            identity: &["GlobalNetworkId", "LinkId"],
            stack_name: "networkmanager-link",
            template: r#"{"Resources": {"Link": {"Type": "AWS::NetworkManager::Link",
                 "Properties": {"GlobalNetworkId": "global-network-0123456789abcdef0",
                   "SiteId": "site-0123456789abcdef0",
                   "Bandwidth": {"UploadSpeed": 10, "DownloadSpeed": 50},
                   "Provider": "example-carrier", "Type": "broadband"}}},
                 "Outputs": {"LinkId": {"Value": {"Fn::GetAtt": ["Link", "LinkId"]}}}}"#
                .to_string(),
        },
        // A CONNECTION between two devices, whose id that service mints.
        Row {
            case: "a connection between two devices",
            resource_type: "AWS::NetworkManager::Connection",
            identity: &["GlobalNetworkId", "ConnectionId"],
            stack_name: "networkmanager-connection",
            template: r#"{"Resources": {"Connection": {"Type": "AWS::NetworkManager::Connection",
                 "Properties": {"GlobalNetworkId": "global-network-0123456789abcdef0",
                   "DeviceId": "device-0123456789abcdef0",
                   "ConnectedDeviceId": "device-1123456789abcdef0",
                   "Description": "a declared connection"}}}}"#
                .to_string(),
        },
        // The LINK ASSOCIATION, a binding identified by the three values it names.
        Row {
            case: "a link association, a binding named by three values",
            resource_type: "AWS::NetworkManager::LinkAssociation",
            identity: &["GlobalNetworkId", "DeviceId", "LinkId"],
            stack_name: "networkmanager-link-association",
            template: r#"{"Resources": {"Association": {
                 "Type": "AWS::NetworkManager::LinkAssociation",
                 "Properties": {"GlobalNetworkId": "global-network-0123456789abcdef0",
                   "DeviceId": "device-0123456789abcdef0",
                   "LinkId": "link-0123456789abcdef0"}}},
                 "Outputs": {"Association": {"Value": {"Ref": "Association"}}}}"#
                .to_string(),
        },
        // The TRANSIT GATEWAY REGISTRATION, a binding keyed by another service's ARN.
        Row {
            case: "a transit gateway registration, keyed by an Amazon EC2 ARN",
            resource_type: "AWS::NetworkManager::TransitGatewayRegistration",
            identity: &["GlobalNetworkId", "TransitGatewayArn"],
            stack_name: "networkmanager-transit-gateway-registration",
            template: format!(
                r#"{{"Resources": {{"Registration": {{
                     "Type": "AWS::NetworkManager::TransitGatewayRegistration",
                     "Properties": {{"GlobalNetworkId": "global-network-0123456789abcdef0",
                       "TransitGatewayArn": "{TRANSIT_GATEWAY_ARN}"}}}}}}}}"#
            ),
        },
        // The CUSTOMER GATEWAY ASSOCIATION, keyed by an ARN the same way, with the optional
        // link it may also name.
        Row {
            case: "a customer gateway association naming a device and a link",
            resource_type: "AWS::NetworkManager::CustomerGatewayAssociation",
            identity: &["GlobalNetworkId", "CustomerGatewayArn"],
            stack_name: "networkmanager-customer-gateway-association",
            template: format!(
                r#"{{"Resources": {{"Association": {{
                     "Type": "AWS::NetworkManager::CustomerGatewayAssociation",
                     "Properties": {{"GlobalNetworkId": "global-network-0123456789abcdef0",
                       "CustomerGatewayArn": "{CUSTOMER_GATEWAY_ARN}",
                       "DeviceId": "device-0123456789abcdef0",
                       "LinkId": "link-0123456789abcdef0"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring one of these
/// types, and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_networkmanager_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: each type is published and recognised, and each is
/// identified by its own published primary identifier.
#[test]
fn the_catalogue_publishes_every_networkmanager_type_and_how_each_is_identified() {
    for row in rows() {
        let declared = row.resource_type;
        assert!(
            AWS_RESOURCE_TYPES.contains(&declared),
            "case {:?}: expected {declared:?} in the published catalogue, it is absent",
            row.case
        );
        assert!(
            is_published(declared) && is_recognized(declared),
            "case {:?}: expected {declared:?} to be a type a template may declare, it is not",
            row.case
        );
        let expected: Vec<String> = row.identity.iter().map(|part| part.to_string()).collect();
        assert_eq!(
            primary_identifier::properties(declared),
            expected,
            "case {:?}: expected {declared:?} to be identified by {expected:?}, got {:?}",
            row.case,
            primary_identifier::properties(declared)
        );
    }
}

/// ...and the catalogue is a list of NAMES rather than a shape test, so a spelling of this
/// namespace it does not carry stays unrecognised however close it is to one it does — which is
/// what the `Unrecognized resource types` refusal is reserved for.
#[test]
fn a_networkmanager_spelling_the_catalogue_does_not_carry_stays_unrecognised() {
    // Each is a spelling the resource reference does NOT publish: a plural of a published
    // type, a dropped word, a transposition, and a resource name that is no type at all.
    for misspelled in [
        "AWS::NetworkManager::Connections",
        "AWS::NetworkManager::GatewayAssociation",
        "AWS::NetworkManager::TransitGatewayRegistrations",
        "AWS::NetworkManager::NotAThing",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
