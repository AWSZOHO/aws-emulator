// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the four Clean Rooms COLLABORATION-CONTENT types and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and the table they came out of stays inside the line bound this project holds a file
//! to.
//!
//! Source for each row: the AWS CloudFormation resource and property type reference's own
//! "Return values" section for the type, read against Clean Rooms' model for the FORM of each
//! identifier and ARN. Every value here is a STAND-IN: that service MINTS the `id` of all four —
//! no create takes one, and each answers the uuid it assigned (`UUID`:
//! `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`, which no name
//! CloudFormation decides is) with the ARN built around it — so what a reference is resolved
//! against until the create has answered is computed here, and the deployment re-points it at
//! what the create really answered
//! ([`crate::state::provisioner::Provisioner::CleanRoomsConfiguredTable`] and its three
//! siblings).
//!
//! A configured table is addressed by that uuid alone, so that uuid is what its `Ref` returns.
//! The other three are sub-resources of ONE membership, which every call on one binds beside the
//! resource's own uuid, so each of those types' primary identifier is the PAIR and what its
//! `Ref` returns is the two joined ([`membership_scoped_identity`]). The membership half is the
//! declaration's own, resolved through the template's intrinsics, so a `Ref` to a membership of
//! the same stack carries the uuid Clean Rooms minted for it by the time the create is made —
//! and an ARN that carries the membership stands in under the `membership/<uuid>/…` layout that
//! service really renders one in
//! (`crate::state::provisioner::cleanrooms_tables` records which patterns say so).

use super::*;

// The four type names, their published attributes and their ARN paths, which live beside the
// arms that provision those types. Imported by ITEM rather than reached through the module's
// own name, which inside this file would name this file.
use crate::state::provisioner::cleanrooms_tables::{
    membership_scoped_identity, ANALYSIS_TEMPLATE_PATH, CLEANROOMS_ANALYSIS_TEMPLATE,
    CLEANROOMS_CONFIGURED_TABLE, CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION,
    CLEANROOMS_PRIVACY_BUDGET_TEMPLATE, CONFIGURED_TABLE_ASSOCIATION_PATH, CONFIGURED_TABLE_PATH,
    MEMBERSHIP_ARN_ATTRIBUTE, MEMBERSHIP_IDENTIFIER_PROPERTY, PRIVACY_BUDGET_TEMPLATE_PATH,
};

/// How each of these types spells the attribute carrying the resource's OWN uuid
/// (`ConfiguredTableIdentifier`, `ConfiguredTableAssociationIdentifier`,
/// `AnalysisTemplateIdentifier`, `PrivacyBudgetTemplateIdentifier`) — the one published value of
/// the four that is the uuid Clean Rooms minted for the resource itself rather than for the
/// collaboration it resolved from the membership.
const IDENTIFIER_ATTRIBUTE_SUFFIX: &str = "Identifier";

/// What `Ref` returns for a resource of one of these four types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one map
/// every row of the table adds to.
pub(super) fn cleanrooms_content_return_values(
    declared: &DeclaredResource,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let region = scope.stack.region;
    let resource_type = declared.resource_type.as_str();
    let id = generated_uuid(resource_type, name);
    // The membership the three membership-scoped types belong to is the declaration's own.
    let membership = declared
        .properties
        .get(MEMBERSHIP_IDENTIFIER_PROPERTY)
        .and_then(|value| text(value, scope, 0, budget))
        .unwrap_or_default();
    let (identity, resource_path) = match resource_type {
        CLEANROOMS_CONFIGURED_TABLE => (id.clone(), format!("{CONFIGURED_TABLE_PATH}/{id}")),
        CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION => (
            membership_scoped_identity(&id, &membership),
            format!(
                "{}/{membership}/{CONFIGURED_TABLE_ASSOCIATION_PATH}/{id}",
                cleanrooms_estate::CLEANROOMS_MEMBERSHIP_PATH
            ),
        ),
        CLEANROOMS_ANALYSIS_TEMPLATE => (
            membership_scoped_identity(&id, &membership),
            format!(
                "{}/{membership}/{ANALYSIS_TEMPLATE_PATH}/{id}",
                cleanrooms_estate::CLEANROOMS_MEMBERSHIP_PATH
            ),
        ),
        CLEANROOMS_PRIVACY_BUDGET_TEMPLATE => (
            membership_scoped_identity(&id, &membership),
            format!("{PRIVACY_BUDGET_TEMPLATE_PATH}/{id}"),
        ),
        // A type this family holds no row for is named by the declaration, which is what every
        // type with no entry in the table gets: a type added under this namespace later cannot
        // quietly inherit another's ARN path.
        _ => return (name.to_string(), attributes),
    };
    attributes.insert(
        cleanrooms_estate::ARN_ATTRIBUTE.to_string(),
        ::emulator_server::emulator_arn(
            cleanrooms_estate::CLEANROOMS_ARN_NAMESPACE,
            region,
            &resource_path,
        ),
    );
    // Every published value that is NOT the resource's own uuid or ARN is one only Clean Rooms
    // can resolve from the membership — the collaboration's — so it stands in until the create
    // has reported it; the MEMBERSHIP's own ARN is the one exception, the declaration naming the
    // membership itself.
    for attribute in published_attribute_names(resource_type) {
        if *attribute == cleanrooms_estate::ARN_ATTRIBUTE {
            continue;
        }
        let published = if *attribute == MEMBERSHIP_ARN_ATTRIBUTE {
            ::emulator_server::emulator_arn(
                cleanrooms_estate::CLEANROOMS_ARN_NAMESPACE,
                region,
                &format!(
                    "{}/{membership}",
                    cleanrooms_estate::CLEANROOMS_MEMBERSHIP_PATH
                ),
            )
        } else if attribute.ends_with(IDENTIFIER_ATTRIBUTE_SUFFIX)
            && *attribute != cleanrooms_estate::COLLABORATION_IDENTIFIER_ATTRIBUTE
        {
            id.clone()
        } else {
            service_assigned_document(name, attribute)
        };
        attributes.insert((*attribute).to_string(), published);
    }
    (identity, attributes)
}
