// SPDX-License-Identifier: CC0-1.0

//! Delegations: the stored record, the detail shape a response carries, the capability
//! snapshot a customer sees before accepting, and the one transition the clock owes.

use super::*;
use crate::ops::types::{
    DelegationCapability, DelegationCapabilityParameter, DelegationDetail, DelegationTarget,
};

/// `DelegationStatus$REQUESTED` — "The delegation is offered, and the customer has not
/// accepted or rejected it." Every delegation starts here.
pub const DELEGATION_STATUS_REQUESTED: &str = "REQUESTED";

/// `DelegationStatus$CANCELLED` — "The service provider canceled the delegation before it
/// was accepted."
pub const DELEGATION_STATUS_CANCELLED: &str = "CANCELLED";

/// `DelegationStatus$REQUEST_EXPIRED` — "The customer did not accept or reject the
/// delegation within 7 days."
pub const DELEGATION_STATUS_REQUEST_EXPIRED: &str = "REQUEST_EXPIRED";

/// How long a `REQUESTED` delegation waits for the customer before it expires.
///
/// `CreateDelegation`: "The delegation starts in `REQUESTED` status. If the customer does
/// not accept or reject it within 7 days, it moves to `REQUEST_EXPIRED`." The duration is
/// the documented one, so it keeps its value here.
pub const DELEGATION_REQUEST_WINDOW_MILLIS: i64 = 7 * 24 * 60 * 60 * 1_000;

/// A delegation as stored: "A service provider's offer to provision one or more
/// capabilities in a customer account, or in an organization or organizational units
/// (OUs) in Organizations."
#[derive(Debug, Clone)]
pub struct Delegation {
    pub arn: String,
    pub package_arn: String,
    pub default_access_group_arn: String,
    pub target: DelegationTarget,
    pub target_account_id: String,
    pub target_name: Option<String>,
    pub status: String,
    pub status_reason: Option<String>,
    pub renewal_status: Option<String>,
    pub proposed_expires_at_millis: Option<i64>,
    pub description: Option<String>,
    pub message: Option<String>,
    pub expires_at_millis: i64,
    pub accepted_at_millis: Option<i64>,
    pub revoked_at_millis: Option<i64>,
    pub created_at_millis: i64,
    pub updated_at_millis: i64,
    /// The permissions each capability of the delegation provisions, as they were when
    /// the delegation was created (`DelegationCapability$CapabilityName`: "as it was when
    /// the delegation was created").
    pub capabilities: Vec<DelegationCapability>,
    pub role_tags: BTreeMap<String, String>,
    pub tags: BTreeMap<String, String>,
    pub acceptance_acknowledgments: Vec<String>,
}

impl Delegation {
    /// The stored delegation in the modelled `DelegationDetail` shape.
    pub fn detail(&self) -> DelegationDetail {
        DelegationDetail {
            delegation_arn: self.arn.clone(),
            package_arn: self.package_arn.clone(),
            target_account_id: self.target_account_id.clone(),
            status: self.status.clone(),
            status_reason: self.status_reason.clone(),
            description: self.description.clone(),
            expires_at: to_date_time(self.expires_at_millis),
            accepted_at: self.accepted_at_millis.map(to_date_time),
            revoked_at: self.revoked_at_millis.map(to_date_time),
            created_at: to_date_time(self.created_at_millis),
            updated_at: to_date_time(self.updated_at_millis),
            renewal_status: self.renewal_status.clone(),
            proposed_expires_at: self.proposed_expires_at_millis.map(to_date_time),
            default_access_group_arn: Some(self.default_access_group_arn.clone()),
            target: self.target.clone(),
            target_name: self.target_name.clone(),
            message: self.message.clone(),
            tags: tag_map(&self.tags),
            role_tags: tag_map(&self.role_tags),
            acceptance_acknowledgments: optional_list(&self.acceptance_acknowledgments),
        }
    }

    /// Whether the delegation is still waiting for the customer's answer.
    pub fn is_requested(&self) -> bool {
        self.status == DELEGATION_STATUS_REQUESTED
    }

    /// Materialise the transition the clock already owed at `now_millis`.
    ///
    /// The only one this slice can owe is the request window closing: a delegation the
    /// customer neither accepted nor rejected within the window is `REQUEST_EXPIRED`
    /// whether or not anybody called, so it is stamped at the instant it fell due rather
    /// than at the instant it was noticed. The statuses the other transitions start from
    /// (`ACCEPTED`, and the renewal statuses) are reached only by operations this slice
    /// does not serve.
    pub fn settle(&mut self, now_millis: i64) {
        if !self.is_requested() {
            return;
        }
        let due = self
            .created_at_millis
            .saturating_add(DELEGATION_REQUEST_WINDOW_MILLIS);
        if now_millis >= due {
            self.status = DELEGATION_STATUS_REQUEST_EXPIRED.to_string();
            self.updated_at_millis = due;
        }
    }
}

impl ComAmazonawsCodaCoda20261007State {
    /// The delegation `arn` names, with the transition the clock already owed at
    /// `now_millis` materialised first — so a reader and a writer see the same record.
    pub fn settled_delegation(
        &mut self,
        arn: &str,
        now_millis: i64,
    ) -> Option<&mut Delegation> {
        let delegation = self.delegations.get_mut(arn)?;
        delegation.settle(now_millis);
        Some(delegation)
    }

    /// How many delegations are still waiting for the customer's answer at `now_millis` —
    /// the population the "quota for pending delegations" `CreateDelegation` names applies
    /// to.
    ///
    /// The count is over the whole family, so every delegation's owed transition is
    /// materialised on the way: one whose request window has closed is not pending, and
    /// stops being pending at the instant it closed whether or not anybody called. The
    /// family itself is bounded (see [`Self::delegation_quota_exceeded`]), so this walk
    /// is bounded too.
    pub fn pending_delegations(&mut self, now_millis: i64) -> usize {
        let mut pending = 0;
        for delegation in self.delegations.values_mut() {
            delegation.settle(now_millis);
            if delegation.is_requested() {
                pending += 1;
            }
        }
        pending
    }

    /// Which delegation population another delegation would push past its ceiling, named
    /// for the refusal's message, or `None` when there is room for one more.
    ///
    /// Two ceilings, because they bound different things. `CreateDelegation`: "If the
    /// request would exceed your quota for pending delegations … the operation fails with
    /// `ServiceQuotaExceededException`" — that is the modelled quota, and leaving
    /// `REQUESTED` frees one of its slots. The store's own ceiling is on the WHOLE family:
    /// a delegation in a terminal status is still a record this emulator holds, and
    /// cancelling one does not release it, so without this second bound a caller could
    /// grow the store without limit by creating and cancelling in a loop. The other three
    /// families are capped the same way, on their total.
    pub fn delegation_quota_exceeded(&mut self, now_millis: i64) -> Option<&'static str> {
        if self.pending_delegations(now_millis) >= MAX_RESOURCES_PER_FAMILY {
            return Some("pending delegations");
        }
        if self.delegations.len() >= MAX_RESOURCES_PER_FAMILY {
            return Some("delegations");
        }
        None
    }
}

/// The account that a delegation is offered to and that accepts it.
///
/// `DelegationDetail$TargetAccountId`: "the target account, or the organization's
/// management account for an organization or organizational unit (OU) target."
pub fn target_account_id(target: &DelegationTarget) -> String {
    match target {
        DelegationTarget::Account(account_id) => account_id.clone(),
        DelegationTarget::Organization(organization) => organization.management_account_id.clone(),
        DelegationTarget::OrganizationalUnits(units) => units.management_account_id.clone(),
    }
}

/// The target's own members, in a fixed order, as the idempotency ledger compares them.
///
/// A retry repeats the whole target, so the fingerprint must distinguish every variant
/// and every member of it.
pub fn target_members(target: &DelegationTarget) -> ::serde_json::Value {
    match target {
        DelegationTarget::Account(account_id) => ::serde_json::json!(["Account", account_id]),
        DelegationTarget::Organization(organization) => ::serde_json::json!([
            "Organization",
            organization.management_account_id
        ]),
        DelegationTarget::OrganizationalUnits(units) => ::serde_json::json!([
            "OrganizationalUnits",
            units.management_account_id,
            units.organizational_unit_ids
        ]),
    }
}

/// The permissions one capability of a delegation provisions, as the customer sees them
/// before acceptance.
///
/// `parameters` is the delegation's `CapabilityParameters` entry for this capability, if
/// it has one: its `RoleName` "replaces the capability's `DefaultRoleName`", and its
/// `Parameters` are "the parameter values supplied for the capability on the delegation".
/// A role name is reported only for a capability that provisions a role
/// (`DelegationCapability$RoleName`: "present only when the capability provisions an IAM
/// role and a role name is set").
pub fn delegation_capability(
    capability: &Capability,
    parameters: Option<&DelegationCapabilityParameter>,
) -> DelegationCapability {
    let role_name = if capability.provisions_a_role() {
        parameters
            .and_then(|entry| entry.role_name.clone())
            .or_else(|| capability.default_role_name.clone())
    } else {
        None
    };
    let supplied = parameters
        .and_then(|entry| entry.parameters.as_deref())
        .unwrap_or_default();
    DelegationCapability {
        capability_arn: capability.arn.clone(),
        capability_name: Some(capability.name.clone()),
        description: capability.description.clone(),
        // `GrantType` and `CapabilityType` carry the same two values, and the grant a
        // capability provisions is of the capability's own type.
        grant_type: Some(capability.r#type.clone()),
        role_name,
        parameters: optional_list(supplied),
        managed_policy_arns: optional_list(&capability.managed_policy_arns),
        policy_document: capability.policy_document.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{OrganizationTarget, OrganizationalUnitsTarget, ParameterValue};

    /// One reported-role-name case: the capability type, its `DefaultRoleName`, the
    /// delegation's override, and the `RoleName` the snapshot must report.
    type RoleCase<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);

    fn capability(r#type: &str, default_role_name: Option<&str>) -> Capability {
        Capability {
            arn: capability_arn(7),
            owner_type: OWNER_TYPE_SERVICE_PROVIDER.to_string(),
            name: "read-only".to_string(),
            description: Some("read-only access".to_string()),
            r#type: r#type.to_string(),
            default_role_name: default_role_name.map(str::to_string),
            managed_policy_arns: Vec::new(),
            policy_document: None,
            parameter_definitions: Vec::new(),
            tags: BTreeMap::new(),
            created_at_millis: 1_700_000_000_000,
            updated_at_millis: 1_700_000_000_000,
        }
    }

    fn delegation(created_at_millis: i64) -> Delegation {
        Delegation {
            arn: delegation_arn(1),
            package_arn: package_arn(2),
            default_access_group_arn: access_group_arn(3),
            target: DelegationTarget::Account("111122223333".to_string()),
            target_account_id: "111122223333".to_string(),
            target_name: None,
            status: DELEGATION_STATUS_REQUESTED.to_string(),
            status_reason: None,
            renewal_status: None,
            proposed_expires_at_millis: None,
            description: None,
            message: None,
            expires_at_millis: created_at_millis + 30 * 24 * 60 * 60 * 1_000,
            accepted_at_millis: None,
            revoked_at_millis: None,
            created_at_millis,
            updated_at_millis: created_at_millis,
            capabilities: Vec::new(),
            role_tags: BTreeMap::new(),
            tags: BTreeMap::new(),
            acceptance_acknowledgments: Vec::new(),
        }
    }

    /// `TargetAccountId` is the target account for an account target and the management
    /// account for both organization-shaped targets.
    #[test]
    fn target_account_id_is_derived_from_every_target_form() {
        let cases = [
            (
                DelegationTarget::Account("111122223333".to_string()),
                "111122223333",
            ),
            (
                DelegationTarget::Organization(OrganizationTarget {
                    management_account_id: "444455556666".to_string(),
                }),
                "444455556666",
            ),
            (
                DelegationTarget::OrganizationalUnits(OrganizationalUnitsTarget {
                    management_account_id: "777788889999".to_string(),
                    organizational_unit_ids: vec!["ou-abcd-11111111".to_string()],
                }),
                "777788889999",
            ),
        ];
        for (target, expected) in cases {
            let actual = target_account_id(&target);
            assert_eq!(
                actual, expected,
                "case {target:?}: expected TargetAccountId {expected}, got {actual}"
            );
        }
    }

    /// The request window closes exactly at the documented instant, and the stamp is the
    /// instant it fell due rather than the instant it was observed.
    #[test]
    fn the_request_window_closes_at_the_documented_instant() {
        let created = 1_700_000_000_000_i64;
        let due = created + DELEGATION_REQUEST_WINDOW_MILLIS;
        // One millisecond before the window closes, exactly at it, and long after.
        for (observed_at, expected_status) in [
            (created, DELEGATION_STATUS_REQUESTED),
            (due - 1, DELEGATION_STATUS_REQUESTED),
            (due, DELEGATION_STATUS_REQUEST_EXPIRED),
            (due + 86_400_000, DELEGATION_STATUS_REQUEST_EXPIRED),
        ] {
            let mut record = delegation(created);
            record.settle(observed_at);
            assert_eq!(
                record.status, expected_status,
                "case observed at {observed_at}: expected {expected_status}, got {}",
                record.status
            );
            if record.status == DELEGATION_STATUS_REQUEST_EXPIRED {
                assert_eq!(
                    record.updated_at_millis, due,
                    "case observed at {observed_at}: UpdatedAt must be the instant the \
                     window closed ({due}), got {}",
                    record.updated_at_millis
                );
            }
        }
    }

    /// Both delegation ceilings hold: the modelled quota on the pending subset, and the
    /// store's own ceiling on the whole family, which a create-then-cancel loop would
    /// otherwise walk straight past.
    #[test]
    fn the_delegation_store_is_bounded_on_its_pending_subset_and_on_its_total() {
        let created = 1_700_000_000_000_i64;
        let mut store = ComAmazonawsCodaCoda20261007State::default();

        // One short of the ceiling: there is room for one more.
        for index in 0..MAX_RESOURCES_PER_FAMILY - 1 {
            let mut record = delegation(created);
            record.arn = delegation_arn(index as u64);
            store.delegations.insert(record.arn.clone(), record);
        }
        assert_eq!(
            store.delegation_quota_exceeded(created),
            None,
            "case one short of the ceiling: expected room for one more delegation"
        );

        // At the ceiling, with every record still pending: the modelled quota refuses.
        let mut last = delegation(created);
        last.arn = delegation_arn(MAX_RESOURCES_PER_FAMILY as u64);
        store.delegations.insert(last.arn.clone(), last);
        assert_eq!(
            store.delegation_quota_exceeded(created),
            Some("pending delegations"),
            "case all pending: expected the pending-delegation quota to refuse"
        );

        // Cancelling them all empties the pending subset but releases no record, so the
        // store's own ceiling is what refuses the next create.
        for record in store.delegations.values_mut() {
            record.status = DELEGATION_STATUS_CANCELLED.to_string();
        }
        assert_eq!(
            store.pending_delegations(created),
            0,
            "case all cancelled: no delegation is pending any more"
        );
        assert_eq!(
            store.delegation_quota_exceeded(created),
            Some("delegations"),
            "case all cancelled: the records are still held, so the family ceiling refuses"
        );
    }

    /// A cancelled delegation is never moved on by the clock.
    #[test]
    fn a_settled_status_is_not_moved_by_the_clock() {
        let created = 1_700_000_000_000_i64;
        let mut record = delegation(created);
        record.status = DELEGATION_STATUS_CANCELLED.to_string();
        record.settle(created + DELEGATION_REQUEST_WINDOW_MILLIS * 10);
        assert_eq!(
            record.status, DELEGATION_STATUS_CANCELLED,
            "case cancelled: expected the status to stay CANCELLED, got {}",
            record.status
        );
    }

    /// The role name a delegation reports follows the capability's type and the
    /// delegation's own override.
    #[test]
    fn reported_role_name_follows_the_capability_type_and_the_override() {
        let override_entry = |role: Option<&str>, values: Vec<ParameterValue>| {
            DelegationCapabilityParameter {
                capability_arn: capability_arn(7),
                parameters: (!values.is_empty()).then_some(values),
                role_name: role.map(str::to_string),
            }
        };
        let cases: [RoleCase<'_>; 5] = [
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                Some("CodaReadOnly"),
                None,
                Some("CodaReadOnly"),
            ),
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                Some("CodaReadOnly"),
                Some("CustomerRole"),
                Some("CustomerRole"),
            ),
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                None,
                Some("CustomerRole"),
                Some("CustomerRole"),
            ),
            (CAPABILITY_TYPE_DELEGATION_AND_ACCESS, None, None, None),
            (
                CAPABILITY_TYPE_DELEGATION_ONLY,
                None,
                Some("CustomerRole"),
                None,
            ),
        ];
        for (capability_type, default_role, override_role, expected) in cases {
            let capability = capability(capability_type, default_role);
            let entry = override_entry(override_role, Vec::new());
            let reported = delegation_capability(&capability, Some(&entry));
            assert_eq!(
                reported.role_name.as_deref(),
                expected,
                "case {capability_type} default={default_role:?} override={override_role:?}: \
                 expected RoleName {expected:?}, got {:?}",
                reported.role_name
            );
            assert_eq!(
                reported.grant_type.as_deref(),
                Some(capability_type),
                "case {capability_type}: GrantType must be the capability's own type, got {:?}",
                reported.grant_type
            );
        }
    }

    /// The supplied parameter values are carried into the snapshot, and an entry that
    /// supplies none leaves the member absent.
    #[test]
    fn supplied_parameters_are_carried_into_the_snapshot() {
        let capability = capability(CAPABILITY_TYPE_DELEGATION_AND_ACCESS, None);
        let values = vec![ParameterValue {
            name: "Retention".to_string(),
            value: "30".to_string(),
        }];
        let entry = DelegationCapabilityParameter {
            capability_arn: capability.arn.clone(),
            parameters: Some(values.clone()),
            role_name: None,
        };
        let with_values = delegation_capability(&capability, Some(&entry));
        assert_eq!(
            with_values
                .parameters
                .as_ref()
                .map(|parameters| parameters.len()),
            Some(1),
            "case supplied: expected the one supplied value, got {:?}",
            with_values.parameters
        );

        let without = delegation_capability(&capability, None);
        assert!(
            without.parameters.is_none(),
            "case none supplied: expected no Parameters member, got {:?}",
            without.parameters
        );
    }
}
