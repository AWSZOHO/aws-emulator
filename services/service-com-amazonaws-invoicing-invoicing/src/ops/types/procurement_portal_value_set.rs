// SPDX-License-Identifier: CC0-1.0

//! The one request that NAMES a procurement portal, as the request boundary reads it:
//! the modelled shape, declared from the overlay model beside the snapshot so the
//! `ProcurementPortalName` member admits every portal this service serves.
//!
//! WHY this declaration exists. The model snapshot in `smithy-model/` is kept exactly as
//! shipped and declares a DIFFERENT `ProcurementPortalName` value set than the service
//! serves — it omits a portal the service onboards and lists one it refuses
//! (`smithy-model/LOCAL-ADDITIONS.md` states which and on what evidence) — and the
//! constraint walk in front of a handler refuses a value outside the set the request's own
//! schema carries. So this request is declared from the overlay model
//! (`smithy-model/local-additions.json`), which restates the snapshot's own member list,
//! `@required` markings, string bounds and patterns, list lengths and `@idempotencyToken`
//! and carries the SERVED value set on the one enum. Nothing about the wire is
//! hand-written: the shape id, the member names and every constraint come from that file,
//! and the value set a refusal advertises is the order the overlay declares it in.
//!
//! WHY it is declared HERE rather than beside the rendered copy of the shape. Every file
//! under `types/` that carries `@generated` is rewritten from the snapshot by a model
//! update, which takes the overlay declaration back off; this module is hand-written, so
//! an update neither overwrites nor deletes it. Its `mod` line lives in
//! `src/ops/types_local/mod.rs`, which is the module the generated `types/mod.rs` loads
//! the crate's hand-written types from.
//!
//! The request converts into the modelled input every other layer of this crate speaks
//! ([`BoundaryCreateProcurementPortalPreferenceInput::into_modelled`]), so the handler
//! holds the modelled shape from its first line on.
#![allow(unused_imports)]

// The shapes this request's members target are the MODELLED ones, rendered from the
// snapshot beside the other generated types, so they read and write exactly the types
// every other shape of this crate does. Reached by their absolute path rather than
// through `super`, because this module is loaded through `src/ops/types_local/mod.rs` —
// the module a model update does not rewrite — rather than as a child of the generated
// `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// `CreateProcurementPortalPreferenceRequest` as the boundary reads it: the modelled
/// request with the whole `ProcurementPortalName` value set on its portal member.
#[smithy_macros::smithy(
    shape = "com.amazonaws.invoicing#CreateProcurementPortalPreferenceRequest",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct BoundaryCreateProcurementPortalPreferenceInput {
    pub procurement_portal_name: String,
    pub buyer_domain: String,
    pub buyer_identifier: String,
    pub einvoice_delivery_email: Option<String>,
    pub supplier_domain: String,
    pub supplier_identifier: String,
    pub selector: Option<ProcurementPortalPreferenceSelector>,
    pub procurement_portal_shared_secret: Option<String>,
    pub procurement_portal_instance_endpoint: Option<String>,
    pub test_env_preference: Option<TestEnvPreferenceInput>,
    pub einvoice_delivery_enabled: bool,
    pub einvoice_delivery_preference: Option<EinvoiceDeliveryPreference>,
    pub purchase_order_retrieval_enabled: bool,
    pub marketplace_punch_out_enabled: Option<bool>,
    pub marketplace_punch_out_preference: Option<MarketplacePunchOutPreference>,
    pub contacts: Option<Vec<Contact>>,
    pub resource_tags: Option<Vec<ResourceTag>>,
    pub client_token: Option<String>,
}

impl BoundaryCreateProcurementPortalPreferenceInput {
    /// This request as the modelled input the handler serves.
    pub fn into_modelled(self) -> CreateProcurementPortalPreferenceInput {
        CreateProcurementPortalPreferenceInput {
            procurement_portal_name: self.procurement_portal_name,
            buyer_domain: self.buyer_domain,
            buyer_identifier: self.buyer_identifier,
            einvoice_delivery_email: self.einvoice_delivery_email,
            supplier_domain: self.supplier_domain,
            supplier_identifier: self.supplier_identifier,
            selector: self.selector,
            procurement_portal_shared_secret: self.procurement_portal_shared_secret,
            procurement_portal_instance_endpoint: self.procurement_portal_instance_endpoint,
            test_env_preference: self.test_env_preference,
            einvoice_delivery_enabled: self.einvoice_delivery_enabled,
            einvoice_delivery_preference: self.einvoice_delivery_preference,
            purchase_order_retrieval_enabled: self.purchase_order_retrieval_enabled,
            marketplace_punch_out_enabled: self.marketplace_punch_out_enabled,
            marketplace_punch_out_preference: self.marketplace_punch_out_preference,
            contacts: self.contacts,
            resource_tags: self.resource_tags,
            client_token: self.client_token,
        }
    }
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema_server::constraints::{validate, ViolationKind};

    use super::*;

    /// Every portal this service serves, in the order this declaration states them: the
    /// declaration order of the `ProcurementPortalName` enum this request is declared from
    /// (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`). Which
    /// SET that is, is checked below against the crate's own
    /// [`PROCUREMENT_PORTAL_NAME_VALUES`], so the two cannot drift; the order is this
    /// list's own, because a value set carries no order.
    const SERVED_PORTALS: &[&str] = &["ZIP", "SAP_BUSINESS_NETWORK", "JAGGAER", "COUPA"];

    /// The path the constraint walk states this request's portal member at: the
    /// lowerCamelCase form of the modelled member name.
    const WIRE_MEMBER: &str = "procurementPortalName";

    /// This request naming `portal`, with every other member well formed, so what a row
    /// turns on is the portal alone.
    fn request(portal: &str) -> BoundaryCreateProcurementPortalPreferenceInput {
        BoundaryCreateProcurementPortalPreferenceInput {
            procurement_portal_name: portal.to_string(),
            buyer_domain: "NetworkID".to_string(),
            buyer_identifier: "AN01234567890".to_string(),
            supplier_domain: "NetworkID".to_string(),
            supplier_identifier: "AN09876543210".to_string(),
            einvoice_delivery_enabled: false,
            purchase_order_retrieval_enabled: true,
            ..Default::default()
        }
    }

    /// The value set the walk advertises as a violation's own requirement.
    fn served_value_set() -> ViolationKind {
        ViolationKind::EnumValue(
            SERVED_PORTALS
                .iter()
                .map(|portal| (*portal).to_string())
                .collect(),
        )
    }

    /// The value set the boundary request ADMITS is the served set and nothing besides:
    /// every served portal passes the walk this declaration's schema drives, and a value
    /// outside the set is one violation on the portal member whose requirement carries that
    /// same set in the order declared here. The rows span the FORM a value outside the set
    /// takes: one the model SNAPSHOT declares and this service does not serve, a portal
    /// product no model declares, a served value in another case, a served value with a
    /// suffix, and the empty string.
    ///
    /// This is the request SCHEMA's own walk — the one
    /// `CreateProcurementPortalPreference::INPUT_SCHEMA` points at — so what it pins is
    /// which value set this declaration carries and which member a refusal names. How that
    /// violation is then WORDED, and that the same set governs the portal catalog and the
    /// `PortalIdentifier` resolution, is driven over the wire by
    /// `tests/all/portal_value_set_advertised.rs`,
    /// `tests/all/aws_supported_procurement_portals.rs` and
    /// `tests/all/portal_set_governs_every_portal_surface.rs`.
    #[test]
    fn the_boundary_request_admits_exactly_the_served_portals() {
        // The set this list states is the set the crate serves everywhere else, whatever
        // order each holds it in.
        let mut stated: Vec<&str> = SERVED_PORTALS.to_vec();
        stated.sort_unstable();
        let mut served: Vec<&str> = PROCUREMENT_PORTAL_NAME_VALUES.to_vec();
        served.sort_unstable();
        assert_eq!(
            stated, served,
            "expected the rows below to span the served set, got {stated:?}"
        );

        for portal in SERVED_PORTALS {
            let violations = validate(
                &request(portal),
                BOUNDARY_CREATE_PROCUREMENT_PORTAL_PREFERENCE_INPUT_SCHEMA,
            );
            assert!(
                violations.is_empty(),
                "case {portal:?}: expected a served portal to pass the request walk, got \
                 {violations:?}"
            );
        }

        for rejected in ["CUSTOM", "ARIBA", "coupa", "ZIP_SANDBOX", ""] {
            let violations = validate(
                &request(rejected),
                BOUNDARY_CREATE_PROCUREMENT_PORTAL_PREFERENCE_INPUT_SCHEMA,
            );
            assert_eq!(
                violations.len(),
                1,
                "case {rejected:?}: expected the portal member to be the one member \
                 refused, got {violations:?}"
            );
            assert_eq!(
                violations[0].path, WIRE_MEMBER,
                "case {rejected:?}: expected the violation at {WIRE_MEMBER}, got \
                 {violations:?}"
            );
            assert_eq!(
                violations[0].kind,
                served_value_set(),
                "case {rejected:?}: expected the served value set as the requirement, got \
                 {:?}",
                violations[0].kind
            );
        }
    }
}
