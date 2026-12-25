// SPDX-License-Identifier: CC0-1.0

//! The detector the account's GuardDuty enablement gives a Region, and the record
//! that keeps one Region's enablement settled.
//!
//! GuardDuty is enabled for the account this emulator serves, and a detector "is a
//! resource that represents the GuardDuty service" of which "you can have only one
//! per account per Region" (`smithy_query(query="doc",shape="CreateDetector")`). So a
//! Region's endpoint serves that one detector before any caller creates anything: a
//! client discovers it the documented way — list the account's detectors, then use
//! the id it reports — and every resource that hangs off a detector is addressed
//! through that id.
//!
//! The detector is materialised the first time this service enumerates the account's
//! detectors for a Region ([`ComAmazonawsGuarddutyGuarddutyapiserviceState::ensure_account_detector`]),
//! which is idempotent per Region: the Region's entry is recorded, so a second
//! enumeration answers with the detector already there rather than a second one. The
//! entry is never removed, so a detector the account DELETED — which disables
//! GuardDuty in that Region — is not materialised again, and the Region holds none
//! until a `CreateDetector` enables it there anew.

use super::*;

/// The resource portion of GuardDuty's service-linked role, the value `ServiceRole`
/// reports.
pub const GUARDDUTY_SERVICE_LINKED_ROLE: &str =
    "role/aws-service-role/guardduty.amazonaws.com/AWSServiceRoleForAmazonGuardDuty";

/// The resource portion of the Malware Protection service-linked role, the value
/// `DataSources.MalwareProtection.ServiceRole` reports. Malware Protection runs
/// under its own service principal (`malware-protection.guardduty.amazonaws.com`),
/// so this is a different role from [`GUARDDUTY_SERVICE_LINKED_ROLE`] — the model
/// calls it "The GuardDuty Malware Protection service role"
/// (`smithy_query(shape="MalwareProtectionConfigurationResult")`).
pub const MALWARE_PROTECTION_SERVICE_LINKED_ROLE: &str = "role/aws-service-role/malware-protection.guardduty.amazonaws.com/AWSServiceRoleForAmazonGuardDutyMalwareProtection";

/// The publishing frequency a detector gets when nothing names one. AWS documents
/// SIX_HOURS as the cadence a new detector exports findings on; the member's three
/// legal values come from `smithy_query(shape="FindingPublishingFrequency")`.
pub const DEFAULT_FINDING_PUBLISHING_FREQUENCY: &str = "SIX_HOURS";

impl Detector {
    /// An ENABLED detector as it stands the instant it comes into existence: the
    /// service-linked roles GuardDuty reads the account through, the default
    /// publishing frequency, the feature set a detector comes up with
    /// ([`default_features`]) and nothing else — no findings, no filters, no lists,
    /// no members and no administrator.
    ///
    /// The ONE place a detector record is built, whether it is the one the account's
    /// enablement gives a Region
    /// ([`ComAmazonawsGuarddutyGuarddutyapiserviceState::ensure_account_detector`])
    /// or the one a caller's own `CreateDetector` enables it with, so the two cannot
    /// disagree about what a detector IS. Only what the REQUEST states — the status,
    /// the frequency, the features and the tags — is written over it afterwards, by
    /// the create.
    pub fn enabled(id: String, region: String, now: i64) -> Self {
        Self {
            id,
            region,
            status: ENABLED.to_string(),
            // GuardDuty reads the account's data through its own service-linked
            // role; the account id and partition come from `engine::emulator_arn`.
            service_role: ::engine::emulator_arn("iam", "", GUARDDUTY_SERVICE_LINKED_ROLE),
            // Malware Protection reads through its OWN service-linked role, under
            // its own service principal.
            malware_protection_service_role: ::engine::emulator_arn(
                "iam",
                "",
                MALWARE_PROTECTION_SERVICE_LINKED_ROLE,
            ),
            finding_publishing_frequency: Some(DEFAULT_FINDING_PUBLISHING_FREQUENCY.to_string()),
            features: default_features(now),
            tags: BTreeMap::new(),
            created_at_millis: now,
            updated_at_millis: now,
            findings: BTreeMap::new(),
            filters: BTreeMap::new(),
            publishing_destinations: BTreeMap::new(),
            threat_intel_sets: BTreeMap::new(),
            investigations: BTreeMap::new(),
            trusted_entity_sets: BTreeMap::new(),
            threat_entity_sets: BTreeMap::new(),
            ip_sets: BTreeMap::new(),
            // Malware Protection scans every eligible resource and retains no
            // snapshot until `UpdateMalwareScanSettings` says otherwise.
            malware_scan_settings: MalwareScanSettings::default(),
            // A new detector administers nobody: `CreateMembers` is what records a
            // member account against it.
            members: BTreeMap::new(),
            // And nobody administers it: an invitation is delivered to this account
            // by another account's `InviteMembers`, and accepting one is what
            // establishes the administrator relationship.
            received_invitations: BTreeMap::new(),
            administrator: None,
            // Nothing is auto-enabled for the organization's accounts until an
            // `UpdateOrganizationConfiguration` says so.
            organization: OrganizationConfiguration::default(),
        }
    }
}

impl ComAmazonawsGuarddutyGuarddutyapiserviceState {
    /// Make sure `region`'s endpoint holds the detector the account's GuardDuty
    /// enablement gives it, and answer that detector's `DetectorId`.
    ///
    /// GuardDuty is enabled for the account this emulator serves and a detector is
    /// the resource that represents the service, one per account per Region
    /// (`smithy_query(query="doc",shape="CreateDetector")`), so the detector exists
    /// in whichever Region the account is calling in and this is the one place it is
    /// materialised: an [`ENABLED`] detector with the feature set a detector comes up
    /// with ([`Detector::enabled`]).
    ///
    /// IDEMPOTENT per Region: the Region's entry is recorded
    /// ([`Self::account_detector_ids`]), so a second call answers the id already
    /// there rather than materialising a second detector — which is what lets the
    /// operation that ENUMERATES the account's detectors call it. The detector has
    /// been the account's since GuardDuty was enabled for it, not since the call, and
    /// the entry is never removed, so a detector the account DELETED is not
    /// materialised again: deleting it is how an account disables GuardDuty in a
    /// Region, and only `CreateDetector` enables it there again. Such a Region
    /// therefore answers `None`.
    ///
    /// `None` also when nothing was materialised: `region` is not a Region Amazon Web
    /// Services runs ([`is_served_region`] — the Region of a credential scope is
    /// caller-controlled text, and an account has GuardDuty in the Regions that
    /// EXIST), or the detector store will not partition into another Region
    /// ([`Self::detector_regions_exhausted`], the bound a create is held to as well,
    /// and the one that bounds the settled-Region index this writes).
    pub fn ensure_account_detector(&mut self, region: &str) -> Option<String> {
        if let Some(settled) = self.account_detector_ids.get(region) {
            // The Region's enablement is already settled: it holds that detector, or
            // it holds none because the account deleted it.
            return self.detectors.contains_key(settled).then(|| settled.clone());
        }
        if !is_served_region(region) {
            return None;
        }
        if self.detector_regions_exhausted(region) {
            return None;
        }
        let now = self.tick_millis();
        let id = self.mint_id();
        self.detectors
            .insert(id.clone(), Detector::enabled(id.clone(), region.to_string(), now));
        self.record_account_detector(region, &id);
        Some(id)
    }

    /// Record `id` as the detector `region`'s endpoint serves for the account.
    ///
    /// Written by both paths that give a Region its one detector — the account's own
    /// enablement ([`Self::ensure_account_detector`]) and a caller's `CreateDetector`
    /// — so a Region whose detector a caller created is as settled as one whose
    /// detector was materialised: neither is given a second detector by a later
    /// enumeration, and either one's DELETE leaves the Region holding none.
    ///
    /// Both of those callers refuse past [`Self::detector_regions_exhausted`] before
    /// they reach this, which is the bound on the index this writes: a Region already
    /// settled re-uses its own entry, and a new one is taken only while the store will
    /// partition again.
    pub fn record_account_detector(&mut self, region: &str, id: &str) {
        self.account_detector_ids
            .insert(region.to_string(), id.to_string());
    }

    /// Drop the detector `region`'s endpoint serves for `id`, reporting whether there
    /// was one to drop.
    ///
    /// Dropping the detector drops the findings, filters, lists, destinations,
    /// investigations and members it owns, which is the cascade GuardDuty performs,
    /// and the idempotency mappings that named it stop resolving — a replayed
    /// `CreateDetector` must not answer with a detector id that no longer exists.
    ///
    /// The Region's entry ([`Self::account_detector_ids`]) is LEFT naming the deleted
    /// id, which is what keeps the delete observable: the Region's enablement stays
    /// settled, so a later enumeration materialises nothing and the Region holds no
    /// detector until a `CreateDetector` enables it again. The entry occupies the
    /// Region partition it already held — [`Self::detector_regions_exhausted`] counts
    /// it either way — so a delete frees no partition and the two maps are bounded by
    /// the same ceiling.
    pub fn remove_detector_in(&mut self, region: &str, id: &str) -> bool {
        if self.detector_in(region, id).is_none() {
            return false;
        }
        self.detectors.remove(id);
        self.forget_client_tokens_for(id);
        true
    }
}

/// Whether `region` names a Region Amazon Web Services runs, read off the shared
/// catalogue rather than a copy of it here.
///
/// The Region a request is attributed to comes from its credential scope, which is
/// caller-controlled text: an account has GuardDuty enabled in the Regions that
/// exist, not in every string shaped like a Region code, so only a Region of the
/// catalogue is given the account's detector. A Region outside it is still served —
/// nothing refuses a request for being signed outside the catalogue — it simply
/// starts with no detector of the account's, exactly as it does today.
pub fn is_served_region(region: &str) -> bool {
    ::emulator_telemetry::policy::KNOWN_REGIONS
        .binary_search(&region)
        .is_ok()
}

#[cfg(test)]
mod tests {
    //! The Region catalogue reading, over a SET of values. The enablement rule
    //! itself is driven through real requests in
    //! `tests/all/account_detector_enablement.rs`.

    use super::is_served_region;

    /// A value names a served Region exactly when the shared catalogue holds it:
    /// Regions from several partitions, and values shaped like a Region code that
    /// name none.
    #[test]
    fn the_region_catalogue_admits_exactly_the_regions_aws_runs() {
        let cases: [(&str, bool); 10] = [
            ("us-east-1", true),
            ("us-west-2", true),
            ("eu-west-1", true),
            ("ap-southeast-2", true),
            ("sa-east-1", true),
            ("cn-north-1", true),
            ("us-gov-west-1", true),
            ("zz-detector-0", false),
            ("us-east-99", false),
            ("", false),
        ];
        for (region, expected) in cases {
            let actual = is_served_region(region);
            assert_eq!(
                actual, expected,
                "case {region:?}: expected is_served_region == {expected}, got {actual}"
            );
        }
    }
}
