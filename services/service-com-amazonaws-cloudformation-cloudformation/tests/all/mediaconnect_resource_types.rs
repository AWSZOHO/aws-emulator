// SPDX-License-Identifier: CC0-1.0

//! The `AWS::MediaConnect::` group of this emulator's CloudFormation resource-type catalogue.
//!
//! RULE: the catalogue publishes the resource types the CloudFormation resource and property
//! type reference lists, so each of AWS Elemental MediaConnect's own types is one a template
//! may declare — `is_published` and `is_recognized` answer `true` for it — and a name the
//! reference does not list stays unrecognised however close it is to one it does. The
//! catalogue is what every API that resolves a `TypeName` reads, so a type it publishes is
//! also a type Cloud Control API's `ListResources` answers for rather than refusing with
//! `TypeNotFoundException`: an account holding none of that type has an empty inventory of it,
//! which is a different fact from a type nothing publishes.
//!
//! The rows span the whole namespace group — the flow, the four resources of a flow
//! (entitlement, output, source, VPC interface) and the three of a hybrid deployment (bridge,
//! bridge output, bridge source, gateway) — rather than the one type the recorded call named,
//! and the misspellings span the ways a name can be close to a published one: a pluralised
//! resource, a resource of another service's namespace and a resource the reference does not
//! list.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};

/// Every type the CloudFormation resource and property type reference lists under
/// `AWS::MediaConnect::`, written out here rather than read back out of the catalogue so a
/// change to either side is a failure rather than a tautology.
const MEDIACONNECT_TYPES: &[&str] = &[
    "AWS::MediaConnect::Bridge",
    "AWS::MediaConnect::BridgeOutput",
    "AWS::MediaConnect::BridgeSource",
    "AWS::MediaConnect::Flow",
    "AWS::MediaConnect::FlowEntitlement",
    "AWS::MediaConnect::FlowOutput",
    "AWS::MediaConnect::FlowSource",
    "AWS::MediaConnect::FlowVpcInterface",
    "AWS::MediaConnect::Gateway",
];

/// Names that are NOT types of this namespace: a pluralised resource, a resource name the
/// reference does not list, and one spelled under another service's namespace.
const NOT_TYPES: &[&str] = &[
    "AWS::MediaConnect::Flows",
    "AWS::MediaConnect::FlowReservation",
    "AWS::MediaConvert::Flow",
    "AWS::MediaConnect::flow",
];

#[test]
fn every_mediaconnect_type_the_reference_lists_is_one_a_template_may_declare() {
    for resource_type in MEDIACONNECT_TYPES {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "case {resource_type:?}: expected the catalogue to carry it, it does not"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
    }

    // The catalogue is a list of names, not a shape test.
    for misspelled in NOT_TYPES {
        assert!(
            !is_published(misspelled) && !is_recognized(misspelled),
            "case {misspelled:?}: expected the name to stay unrecognised, it is recognised"
        );
    }
}
