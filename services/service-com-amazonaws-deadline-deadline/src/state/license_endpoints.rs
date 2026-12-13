// SPDX-License-Identifier: CC0-1.0

//! The license endpoints this emulator holds, and what the clock owes each one.
//!
//! A license endpoint is the one resource of this API that hangs off nothing: its paths
//! carry no parent id (`/2023-10-12/license-endpoints`, `/2023-10-12/license-endpoints/
//! {licenseEndpointId}`), so it belongs to the account rather than to a farm, and it is
//! stored beside the farms instead of inside one
//! ([`ComAmazonawsDeadlineDeadlineState::license_endpoints`]).
//!
//! Two of its transitions are the CLOCK's rather than any call's, which is why they live
//! here with the record instead of in a handler:
//!
//! * `CreateLicenseEndpoint` answers with an endpoint the service is still standing up, so
//!   it is created in the NON-TERMINAL [`LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS`] and
//!   reaches [`LICENSE_ENDPOINT_STATUS_READY`] [`LICENSE_ENDPOINT_READY_AFTER`] later;
//! * `DeleteLicenseEndpoint` starts a removal, so the endpoint carries
//!   [`LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS`] and is gone
//!   [`LICENSE_ENDPOINT_REMOVED_AFTER`] later — which is what the modelled
//!   `DELETE_IN_PROGRESS` status is for: a read between the delete and the removal reports
//!   it.
//!
//! Neither span is ever slept for: the due instant is stored and compared on read
//! ([`LicenseEndpoint::settle_status`],
//! [`ComAmazonawsDeadlineDeadlineState::settle_license_endpoints`]), exactly as the fleet's
//! own `CREATE_IN_PROGRESS -> ACTIVE` move is ([`super::Fleet::settle_status`]). Applying a
//! move that was already due is REPORTING, not mutating: it was owed at that instant
//! whether or not anybody called.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest, Sha256};

use super::ComAmazonawsDeadlineDeadlineState;

/// `LicenseEndpointStatus` a license endpoint carries while the service is standing it up.
///
/// From `smithy_query(query="shape", shape="LicenseEndpointStatus")`: `CREATE_IN_PROGRESS`,
/// `DELETE_IN_PROGRESS`, `READY`, `NOT_READY`.
pub const LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// `LicenseEndpointStatus` a license endpoint reaches once it is serving licences.
pub const LICENSE_ENDPOINT_STATUS_READY: &str = "READY";

/// `LicenseEndpointStatus` a license endpoint carries between the delete that asked for its
/// removal and the removal itself.
pub const LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// How long after `CreateLicenseEndpoint` the endpoint's
/// `CREATE_IN_PROGRESS -> READY` transition comes due.
///
/// `CreateLicenseEndpoint` answers with an endpoint in a NON-TERMINAL status, so reaching
/// `READY` is owed by the clock rather than by any later call. AWS documents no duration for
/// it, so this is the emulator's chosen span — the same one the fleet's own stand-up takes
/// ([`super::FLEET_ACTIVE_AFTER`]): a caller that reads the endpoint straight back still
/// observes `CREATE_IN_PROGRESS`.
pub const LICENSE_ENDPOINT_READY_AFTER: Duration = Duration::from_secs(3);

/// How long after `DeleteLicenseEndpoint` the endpoint is gone.
///
/// The delete answers at once and the endpoint is taken away afterwards, which is the only
/// thing `DELETE_IN_PROGRESS` can describe. AWS documents no duration for it either, so the
/// span is the emulator's own and matches [`LICENSE_ENDPOINT_READY_AFTER`].
pub const LICENSE_ENDPOINT_REMOVED_AFTER: Duration = Duration::from_secs(3);

/// How many license endpoints this emulator holds at once. See [`super::MAX_FARMS`] for why
/// each level of this store carries a maximum.
pub const MAX_LICENSE_ENDPOINTS: usize = 500;

/// The DNS zone AWS answers an interface VPC endpoint's own names in: the `vpce` label under
/// the commercial partition's endpoint suffix
/// (`::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`' first entry, the
/// partition every ARN this emulator mints names), with the Region ahead of it.
const VPC_ENDPOINT_DNS_ZONE: &str = "vpce.amazonaws.com";

/// How many hexadecimal digits the id of a VPC endpoint and of a VPC endpoint service carry
/// in the names AWS publishes for them (`vpce-<17 hex>`, `vpce-svc-<17 hex>`), which is the
/// long resource-id form EC2 issues.
const VPC_ENDPOINT_ID_DIGITS: usize = 17;

/// How many characters the per-endpoint label of a regional VPC endpoint DNS name carries —
/// the suffix AWS appends to the endpoint's own id in that name
/// (`vpce-<id>-<suffix>.vpce-svc-<id>.<region>.vpce.amazonaws.com`).
const VPC_ENDPOINT_NAME_SUFFIX_DIGITS: usize = 8;

/// `width` hexadecimal digits derived from `parts`, as a stable identifier label.
///
/// One value derived from the same parts is the same value on every read, which is what lets
/// a name be reported rather than stored: the digest is of the parts themselves, not of the
/// clock or of anything per-call.
fn derived_label(parts: &[&str], width: usize) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"/");
    }
    hex::encode(hasher.finalize())
        .chars()
        .take(width)
        .collect()
}

/// A persisted license endpoint, as `CreateLicenseEndpoint` stored it.
#[derive(Debug, Clone)]
pub struct LicenseEndpoint {
    pub license_endpoint_id: String,
    pub vpc_id: String,
    pub subnet_ids: Vec<String>,
    pub security_group_ids: Vec<String>,
    pub status: String,
    pub tags: HashMap<String, String>,
    /// When the endpoint was created. Nothing in the model reports it; it is what orders the
    /// listing (oldest first), so a page token names one place in a stable sequence.
    pub created_at: SystemTime,
    /// When the clock-owed `CREATE_IN_PROGRESS -> READY` move comes due; `None` once it has
    /// been materialised. See [`LICENSE_ENDPOINT_READY_AFTER`].
    pub ready_due_at: Option<Instant>,
    /// When the clock-owed removal comes due; `None` while no delete has asked for one. See
    /// [`LICENSE_ENDPOINT_REMOVED_AFTER`].
    pub removed_due_at: Option<Instant>,
}

impl LicenseEndpoint {
    /// The endpoint `CreateLicenseEndpoint` stores for the request's own members: it is
    /// still being stood up, so it carries [`LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS`]
    /// and the instant its `READY` move comes due.
    pub fn new(
        license_endpoint_id: String,
        vpc_id: String,
        subnet_ids: Vec<String>,
        security_group_ids: Vec<String>,
        tags: HashMap<String, String>,
    ) -> Self {
        Self {
            license_endpoint_id,
            vpc_id,
            subnet_ids,
            security_group_ids,
            status: LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS.to_string(),
            tags,
            created_at: SystemTime::now(),
            ready_due_at: Some(Instant::now() + LICENSE_ENDPOINT_READY_AFTER),
            removed_due_at: None,
        }
    }

    /// Materialise the `CREATE_IN_PROGRESS -> READY` move the clock already made due.
    ///
    /// An endpoint a delete has taken hold of is left where it is: its next move is its
    /// removal, not a stand-up it will never finish.
    pub fn settle_status(&mut self) {
        if self.removed_due_at.is_some() {
            return;
        }
        if let Some(due) = self.ready_due_at {
            if Instant::now() >= due {
                self.status = LICENSE_ENDPOINT_STATUS_READY.to_string();
                self.ready_due_at = None;
            }
        }
    }

    /// Whether the clock has made this endpoint's removal due, so a read answers as if it
    /// were already gone — which it is, as of that instant.
    pub fn removal_due(&self) -> bool {
        self.removed_due_at
            .is_some_and(|due| Instant::now() >= due)
    }

    /// Take hold of this endpoint for `DeleteLicenseEndpoint`.
    ///
    /// The operation is `@idempotent`, so a repeated delete of an endpoint already being
    /// removed changes nothing — it does not push the removal further out, and the endpoint
    /// disappears when the FIRST delete's span is up.
    pub fn begin_deletion(&mut self) {
        if self.removed_due_at.is_some() {
            return;
        }
        self.status = LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS.to_string();
        self.ready_due_at = None;
        self.removed_due_at = Some(Instant::now() + LICENSE_ENDPOINT_REMOVED_AFTER);
    }

    /// The message a read reports beside the status.
    ///
    /// `GetLicenseEndpointResponse$statusMessage` is "the status message of the license
    /// endpoint" and the model REQUIRES it, so every read states the stage the endpoint is
    /// at. It is derived from the status in this one place, so no reader can report a
    /// message that contradicts the status beside it; a status this emulator never puts an
    /// endpoint in has nothing to state, and the modelled `@length` admits the empty string
    /// (`len 0..1024`).
    pub fn status_message(&self) -> String {
        let message = match self.status.as_str() {
            LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS => "License endpoint is being created",
            LICENSE_ENDPOINT_STATUS_READY => "License endpoint is ready",
            LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS => "License endpoint is being deleted",
            _ => "",
        };
        message.to_string()
    }

    /// The DNS name a read reports for the VPC endpoint this license endpoint is served
    /// through, in `region`.
    ///
    /// `GetLicenseEndpointResponse$dnsName` is the name an application's own licence client
    /// resolves to reach the licences this endpoint meters, and the endpoint the service
    /// creates for it is an INTERFACE VPC ENDPOINT: its regional name is
    /// `vpce-<endpoint>-<suffix>.vpce-svc-<service>.<region>.vpce.amazonaws.com`, which is
    /// the form this composes — the fixed labels and the Region the request was signed for,
    /// with the variable parts derived from the ids they name.
    ///
    /// Each part is DERIVED rather than invented per call, so every read of one endpoint
    /// reports one name: the endpoint's own two labels from its `licenseEndpointId`, and the
    /// endpoint-service label from this service's own namespace and the Region, which is what
    /// an AWS-managed endpoint service is — one service per Region, fronted by one endpoint
    /// per caller's VPC.
    ///
    /// Nothing in this emulator ANSWERS at that name: the licensed applications' licence
    /// daemons are not emulated, and a socket that accepted a connection and spoke no licence
    /// protocol would be worse than a name. What the member reports is what the service
    /// states about the VPC endpoint it created, which is why it is composed in the zone AWS
    /// publishes those names in rather than over an address of this emulator's own.
    pub fn dns_name(&self, region: &str) -> String {
        let endpoint = derived_label(&[&self.license_endpoint_id], VPC_ENDPOINT_ID_DIGITS);
        let suffix = derived_label(
            &[&self.license_endpoint_id, "name"],
            VPC_ENDPOINT_NAME_SUFFIX_DIGITS,
        );
        let service = derived_label(&[super::ARN_NAMESPACE, region], VPC_ENDPOINT_ID_DIGITS);
        format!(
            "vpce-{endpoint}-{suffix}.vpce-svc-{service}.{region}.{VPC_ENDPOINT_DNS_ZONE}"
        )
    }

    /// This endpoint as the summary `ListLicenseEndpoints` pages.
    ///
    /// The ONE place a stored endpoint becomes a `LicenseEndpointSummary`, so the listing
    /// and the single read report the same four values for it
    /// (`smithy_query(query="shape", shape="LicenseEndpointSummary")` declares all four).
    pub fn summary(&self) -> crate::ops::types::LicenseEndpointSummary {
        crate::ops::types::LicenseEndpointSummary {
            license_endpoint_id: Some(self.license_endpoint_id.clone()),
            status: Some(self.status.clone()),
            status_message: Some(self.status_message()),
            vpc_id: Some(self.vpc_id.clone()),
        }
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// Materialise everything the clock owes the stored license endpoints: an endpoint whose
    /// removal is due is taken away, and every one that remains settles its own status.
    ///
    /// The client tokens of the endpoints removed here are released with them
    /// ([`Self::forget_resources`]), so the idempotency record cannot outlive the resources
    /// it describes, and each removed id is remembered
    /// ([`Self::remember_removed_license_endpoint`]) so a delete that names it again is
    /// answered as the retry it is.
    pub fn settle_license_endpoints(&mut self) {
        let removed: Vec<String> = self
            .license_endpoints
            .values()
            .filter(|endpoint| endpoint.removal_due())
            .map(|endpoint| endpoint.license_endpoint_id.clone())
            .collect();
        for license_endpoint_id in &removed {
            self.license_endpoints.remove(license_endpoint_id);
            self.remember_removed_license_endpoint(license_endpoint_id);
        }
        if !removed.is_empty() {
            self.forget_resources(&removed);
        }
        for endpoint in self.license_endpoints.values_mut() {
            endpoint.settle_status();
        }
    }

    /// Record that this emulator has removed the license endpoint `license_endpoint_id`
    /// named.
    ///
    /// Bounded on purpose: a caller that creates and deletes endpoints in a loop must not be
    /// able to grow this record without limit, so at the cap the OLDEST id is dropped.
    /// Dropping one costs that caller only the retry-tolerance of a delete it made
    /// [`MAX_LICENSE_ENDPOINTS`] deletes ago; it never affects a stored endpoint.
    fn remember_removed_license_endpoint(&mut self, license_endpoint_id: &str) {
        if self
            .removed_license_endpoints
            .iter()
            .any(|removed| removed == license_endpoint_id)
        {
            return;
        }
        self.removed_license_endpoints
            .push_back(license_endpoint_id.to_string());
        while self.removed_license_endpoints.len() > MAX_LICENSE_ENDPOINTS {
            self.removed_license_endpoints.pop_front();
        }
    }

    /// Whether this emulator has already removed the license endpoint
    /// `license_endpoint_id` names, which is what tells a REPEATED delete from a delete of
    /// an endpoint this account never held.
    pub fn license_endpoint_was_removed(&self, license_endpoint_id: &str) -> bool {
        self.removed_license_endpoints
            .iter()
            .any(|removed| removed == license_endpoint_id)
    }

    /// The license endpoint `license_endpoint_id` names, with everything the clock owes it
    /// already materialised: `None` for an endpoint this emulator never held and for one
    /// whose removal is due, which is gone as of this instant.
    pub fn settled_license_endpoint(
        &mut self,
        license_endpoint_id: &str,
    ) -> Option<&LicenseEndpoint> {
        self.settle_license_endpoints();
        self.license_endpoints.get(license_endpoint_id)
    }

    /// Every license endpoint this emulator holds, each settled the same way, oldest first
    /// with the id breaking a tie so paging over them is stable.
    pub fn settled_license_endpoints(&mut self) -> Vec<LicenseEndpoint> {
        self.settle_license_endpoints();
        let mut endpoints: Vec<LicenseEndpoint> =
            self.license_endpoints.values().cloned().collect();
        endpoints.sort_by(|left, right| {
            (left.created_at, &left.license_endpoint_id)
                .cmp(&(right.created_at, &right.license_endpoint_id))
        });
        endpoints
    }

    /// The license endpoint `license_endpoint_id` names, exactly as stored.
    ///
    /// The plain lookup, beside [`settled_license_endpoint`](Self::settled_license_endpoint):
    /// a call about an endpoint's TAGS is about neither its stand-up nor its removal, so it
    /// asks whether the endpoint is here without settling what the clock owes it — the same
    /// reading a tagging call makes of a job ([`Self::job`]).
    pub fn license_endpoint(&self, license_endpoint_id: &str) -> Option<&LicenseEndpoint> {
        self.license_endpoints.get(license_endpoint_id)
    }

    /// Start the removal of the license endpoint `license_endpoint_id` names, as
    /// `DeleteLicenseEndpoint` asks for it. `false` when this emulator holds no such
    /// endpoint.
    pub fn begin_license_endpoint_deletion(&mut self, license_endpoint_id: &str) -> bool {
        match self.license_endpoints.get_mut(license_endpoint_id) {
            Some(endpoint) => {
                endpoint.begin_deletion();
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Modelled `@length` bounds of `StatusMessage`, the target of `statusMessage`
    /// (`len 0..1024`), from `smithy_query(query="shape", shape="StatusMessage")`.
    const MAX_STATUS_MESSAGE: usize = 1024;

    /// An endpoint stored with the ids a request carried, for a test that drives the record
    /// rather than the wire.
    fn endpoint(license_endpoint_id: &str) -> LicenseEndpoint {
        LicenseEndpoint::new(
            license_endpoint_id.to_string(),
            "vpc-0123456789abcdef0".to_string(),
            vec!["subnet-0123456789abcdef0".to_string()],
            vec!["sg-0123456789abcdef0".to_string()],
            HashMap::new(),
        )
    }

    /// A fresh endpoint is in the non-terminal status, and nothing it reports contradicts
    /// that status.
    #[test]
    fn a_fresh_endpoint_is_being_created_and_is_not_removed() {
        let stored = endpoint("le-0123456789abcdef0123456789abcdef");
        assert_eq!(
            stored.status, LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS,
            "expected a fresh endpoint to be {LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS}, \
             got {:?}",
            stored.status
        );
        assert!(
            !stored.removal_due(),
            "expected a fresh endpoint to have no removal due, got {stored:?}"
        );
        assert!(
            stored.ready_due_at.is_some(),
            "expected a fresh endpoint to owe its READY move, got {stored:?}"
        );
    }

    /// Every status an endpoint of this emulator carries states its stage, within the
    /// modelled length of the member, and the summary carries the same pair the read does.
    #[test]
    fn the_status_message_states_the_status_it_is_reported_beside() {
        let cases = [
            LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS,
            LICENSE_ENDPOINT_STATUS_READY,
            LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
        ];
        for case in cases {
            let mut stored = endpoint("le-0123456789abcdef0123456789abcdef");
            stored.status = case.to_string();
            let message = stored.status_message();
            assert!(
                !message.is_empty() && message.len() <= MAX_STATUS_MESSAGE,
                "case {case:?}: expected a message within 0..{MAX_STATUS_MESSAGE} \
                 characters, got {message:?}"
            );
            let summary = stored.summary();
            assert_eq!(
                (summary.status, summary.status_message),
                (Some(case.to_string()), Some(message.clone())),
                "case {case:?}: expected the summary to carry the status and the message \
                 the read reports, got {:?}",
                stored.summary()
            );
        }

        // Two statuses never state the same thing, so a client switching on the message
        // can tell the stages apart.
        let mut seen: Vec<String> = Vec::new();
        for case in cases {
            let mut stored = endpoint("le-0123456789abcdef0123456789abcdef");
            stored.status = case.to_string();
            let message = stored.status_message();
            assert!(
                !seen.contains(&message),
                "case {case:?}: expected a message of its own, got {message:?} twice"
            );
            seen.push(message);
        }
    }

    /// Whether `value` is `width` lowercase hexadecimal digits, which is what every derived
    /// label of a VPC endpoint DNS name is.
    fn is_hex(value: &str, width: usize) -> bool {
        value.len() == width && value.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
    }

    /// Whether `name` is the regional DNS name of an interface VPC endpoint in `region`:
    /// `vpce-<17 hex>-<8 hex>.vpce-svc-<17 hex>.<region>.vpce.amazonaws.com`, the form AWS
    /// publishes such a name in.
    fn is_regional_vpc_endpoint_name(name: &str, region: &str) -> bool {
        let Some(rest) = name.strip_suffix(&format!(".{region}.{VPC_ENDPOINT_DNS_ZONE}")) else {
            return false;
        };
        let Some((endpoint, service)) = rest.split_once('.') else {
            return false;
        };
        let Some(service_id) = service.strip_prefix("vpce-svc-") else {
            return false;
        };
        let Some(endpoint_labels) = endpoint.strip_prefix("vpce-") else {
            return false;
        };
        let Some((endpoint_id, suffix)) = endpoint_labels.split_once('-') else {
            return false;
        };
        is_hex(endpoint_id, VPC_ENDPOINT_ID_DIGITS)
            && is_hex(suffix, VPC_ENDPOINT_NAME_SUFFIX_DIGITS)
            && is_hex(service_id, VPC_ENDPOINT_ID_DIGITS)
    }

    /// The name an endpoint publishes is the regional name of a VPC endpoint in the Region
    /// the read was signed for, it is the same on every read, and two endpoints never
    /// publish one name.
    ///
    /// The rows are Regions this emulator may be signed for, differing in length and in the
    /// digit their name ends with, because the Region is a label of the name.
    #[test]
    fn the_dns_name_is_the_regional_name_of_a_vpc_endpoint_in_that_region() {
        let regions = ["us-east-1", "eu-west-2", "ap-southeast-2"];
        let ids = [
            "le-0123456789abcdef0123456789abcdef",
            "le-ffffffffffffffffffffffffffffffff",
        ];
        let mut seen: Vec<String> = Vec::new();
        for region in regions {
            for id in ids {
                let case = format!("{id} in {region}");
                let stored = endpoint(id);
                let name = stored.dns_name(region);
                assert!(
                    is_regional_vpc_endpoint_name(&name, region),
                    "case {case:?}: expected a regional VPC endpoint DNS name in {region}, \
                     got {name:?}"
                );
                assert_eq!(
                    stored.dns_name(region),
                    name,
                    "case {case:?}: expected the same name on a second read, got {:?}",
                    stored.dns_name(region)
                );
                assert!(
                    !seen.contains(&name),
                    "case {case:?}: expected a name of its own, got {name:?} twice"
                );
                seen.push(name);
            }
        }

        // The endpoint-service label is the Region's, not the endpoint's: two endpoints of
        // one Region are fronted by one endpoint service, as an AWS-managed service is.
        let region = "us-east-1";
        let service_of = |id: &str| {
            endpoint(id)
                .dns_name(region)
                .split('.')
                .nth(1)
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(
            service_of(ids[0]),
            service_of(ids[1]),
            "expected one endpoint service per Region, got {:?} and {:?}",
            service_of(ids[0]),
            service_of(ids[1])
        );
    }

    /// A delete takes hold of the endpoint once: the status moves, a removal comes due, and
    /// a repeated delete leaves that due instant exactly where the first one put it.
    #[test]
    fn a_repeated_delete_does_not_push_the_removal_out() {
        let mut stored = endpoint("le-0123456789abcdef0123456789abcdef");
        stored.begin_deletion();
        let first_due = stored.removed_due_at;
        assert_eq!(
            stored.status, LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
            "expected a deleted endpoint to be {LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS}, \
             got {:?}",
            stored.status
        );
        assert!(
            first_due.is_some() && stored.ready_due_at.is_none(),
            "expected the removal to be due and the stand-up dropped, got {stored:?}"
        );

        stored.begin_deletion();
        assert_eq!(
            stored.removed_due_at, first_due,
            "expected the second delete to leave the removal where the first put it, got \
             {stored:?}"
        );

        // A settle of an endpoint being removed does not report it as ready: its next move
        // is the removal.
        stored.settle_status();
        assert_eq!(
            stored.status, LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
            "expected a settle to leave a deleting endpoint alone, got {:?}",
            stored.status
        );
    }
}
