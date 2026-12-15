// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the five AWS Resilience Hub V2 types and what `Fn::GetAtt`
//! reads off it — one concern of [`super`], carried here so that family's rows live together
//! and that file stays inside the line bound this project holds a file to.
//!
//! A POLICY, a SERVICE and a SYSTEM each publish the ARN that control plane holds the resource
//! under, which is also what the type's `Ref` returns; a system publishes the `systemId` inside
//! that ARN beside it. Every one of those identifiers is that service's to MINT — none of the
//! three creates takes an identifier for the resource, and each answers the ARN it drew — so
//! the values here are STAND-INS of the forms that service builds, which the deployment
//! re-points at what the create really answered
//! ([`crate::state::provisioner::resiliencehubv2`]).
//!
//! A SERVICE FUNCTION and a USER JOURNEY carry no ARN at all: each is addressed by the PARENT
//! the call binds beside it and the identifier that service minted, so the identity is the pair
//! ([`crate::state::template::composite_identity_pair`]) — the parent as the declaration states
//! it, which a `Ref` to a service or a system of the same stack has already resolved to that
//! resource's own ARN — and the published attribute is the child's own identifier.

use super::*;

use crate::state::provisioner::resiliencehubv2 as rh;

/// How many characters the SHORT identifier that service mints carries, and the alphabet it is
/// drawn from: six lower-case alphanumerics, which is the form a `systemId` and the minted
/// field of a named resource's identifier both wear
/// (`crate::state::provisioner::resiliencehubv2`).
const RESILIENCEHUBV2_SHORT_ID_CHARS: usize = 6;
const RESILIENCEHUBV2_SHORT_ID_ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn resiliencehubv2_return_values(
    resource_type: &str,
    properties: &Value,
    region: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    match resource_type {
        // A policy's ARN is `policy/<uuid>`: that service mints a uuid for one, so no part of
        // the identity comes from what the policy is called.
        rh::RESILIENCEHUBV2_POLICY => {
            let arn = resiliencehubv2_arn(
                region,
                rh::RESILIENCEHUBV2_POLICY_PATH,
                &generated_uuid(resource_type, name),
            );
            attributes.insert(
                rh::RESILIENCEHUBV2_POLICY_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // A service's ARN is `service/<name>:<minted id>` — the name the declaration created it
        // under, then the short id that service appended, so the name a client reads back out
        // of the ARN is the one it asked for.
        rh::RESILIENCEHUBV2_SERVICE => {
            let declared = declared_or(properties, "Name", name, scope, budget);
            let arn = resiliencehubv2_arn(
                region,
                rh::RESILIENCEHUBV2_SERVICE_PATH,
                &format!("{declared}:{}", short_id(resource_type, name)),
            );
            attributes.insert(
                rh::RESILIENCEHUBV2_SERVICE_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // A system's ARN is `system/<minted id>`, and that id is the `systemId` the type
        // publishes beside it — "System ID for cross-account use without exposing account
        // structure", which is why nothing of it comes from the account, the Region or the name.
        rh::RESILIENCEHUBV2_SYSTEM => {
            let system_id = short_id(resource_type, name);
            let arn =
                resiliencehubv2_arn(region, rh::RESILIENCEHUBV2_SYSTEM_PATH, &system_id);
            attributes.insert(
                rh::RESILIENCEHUBV2_SYSTEM_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            attributes.insert(rh::RESILIENCEHUBV2_SYSTEM_ID_ATTRIBUTE.to_string(), system_id);
            (arn, attributes)
        }
        // The two CHILDREN: each is addressed by its parent and the identifier that service
        // minted for it, both of which are uuids of that service's own minting.
        rh::RESILIENCEHUBV2_SERVICE_FUNCTION | rh::RESILIENCEHUBV2_USER_JOURNEY => {
            let (parent_property, id_attribute) =
                if resource_type == rh::RESILIENCEHUBV2_SERVICE_FUNCTION {
                    (
                        rh::RESILIENCEHUBV2_SERVICE_ARN_PROPERTY,
                        rh::RESILIENCEHUBV2_SERVICE_FUNCTION_ID_ATTRIBUTE,
                    )
                } else {
                    (
                        rh::RESILIENCEHUBV2_SYSTEM_IDENTIFIER_PROPERTY,
                        rh::RESILIENCEHUBV2_USER_JOURNEY_ID_ATTRIBUTE,
                    )
                };
            let child_id = generated_uuid(resource_type, name);
            let parent = declared_or(properties, parent_property, name, scope, budget);
            attributes.insert(id_attribute.to_string(), child_id.clone());
            (
                crate::state::template::composite_identity_pair(&parent, &child_id),
                attributes,
            )
        }
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets — so a type added under this namespace
        // later cannot quietly inherit a policy's ARN path.
        _ => (name.to_string(), attributes),
    }
}

/// One ARN of that service: its own namespace, the resource path the type's ARNs carry and the
/// identity under it.
fn resiliencehubv2_arn(region: &str, path: &str, resource: &str) -> String {
    ::emulator_server::emulator_arn(
        rh::RESILIENCEHUBV2_ARN_NAMESPACE,
        region,
        &format!("{path}/{resource}"),
    )
}

/// A stand-in for the SHORT identifier that service mints, in the alphabet and the width its
/// own minting uses — derived from the resource's own name, so it is stable across reads and
/// no two resources of one stack collide.
fn short_id(salt: &str, name: &str) -> String {
    derived_over(
        salt,
        name,
        RESILIENCEHUBV2_SHORT_ID_CHARS,
        RESILIENCEHUBV2_SHORT_ID_ALPHABET,
    )
}
