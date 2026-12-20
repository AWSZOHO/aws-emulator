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

use ::service_common::data_plane_addressing as addressing;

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

/// The status message a license endpoint with no condition to report carries.
///
/// `statusMessage` reports a CONDITION qualifying the endpoint's status, not the status
/// itself — the status travels in its own member — so a service that has nothing to qualify
/// states that it has nothing: AWS answers this one sentence, fixed text with no variable
/// part, for such an endpoint. Every endpoint this emulator stores is one: its statuses
/// describe the stand-up, the ready state and the removal, and nothing here puts an endpoint
/// into a condition beyond them.
pub const LICENSE_ENDPOINT_NO_STATUS_MESSAGE: &str = "No status message provided.";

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
    /// endpoint" and the model REQUIRES it (`StatusMessage`, `@length 0..1024`), so a reply
    /// carries it whether or not the service has a condition to report about the endpoint —
    /// and which stage the endpoint is at is already reported in `status` beside it. An
    /// endpoint with no condition to report carries
    /// [`LICENSE_ENDPOINT_NO_STATUS_MESSAGE`], which is every endpoint this emulator stores:
    /// nothing here puts an endpoint into a condition beyond the stand-up, the ready state
    /// and the removal its own status names.
    ///
    /// The ONE source of the member for both readers — the single read and the listing's
    /// summary — so the two views cannot report different text for one endpoint.
    pub fn status_message(&self) -> String {
        LICENSE_ENDPOINT_NO_STATUS_MESSAGE.to_string()
    }

    /// This endpoint as the summary `ListLicenseEndpoints` pages, for a call signed for
    /// `region`.
    ///
    /// The ONE place a stored endpoint becomes a `LicenseEndpointSummary`, so the listing
    /// and the single read report the same values for it
    /// (`smithy_query(query="shape", shape="LicenseEndpointSummary")` declares all four
    /// members; the recorded listing carries the endpoint's `arn` beside them, which
    /// `smithy-model/LOCAL-ADDITIONS.md` states).
    pub fn summary(&self, region: &str) -> crate::ops::types::LicenseEndpointSummary {
        crate::ops::types::LicenseEndpointSummary {
            license_endpoint_id: Some(self.license_endpoint_id.clone()),
            status: Some(self.status.clone()),
            status_message: Some(self.status_message()),
            vpc_id: Some(self.vpc_id.clone()),
            arn: self.arn(region),
        }
    }
}

/// The label every VPC-endpoint DNS name AWS publishes carries, between the Region and the
/// partition's own zone: `<endpoint>.<service>.<region>.vpce.<partition suffix>`.
///
/// Fixed text of the name, as AWS writes it for an interface VPC endpoint; the labels around
/// it are the values below.
const VPC_ENDPOINT_DNS_LABEL: &str = "vpce";

/// The prefix of an interface VPC endpoint's own id (`^vpce-[0-9a-f]+$`).
const VPC_ENDPOINT_ID_PREFIX: &str = "vpce-";

/// The prefix of the id of the endpoint SERVICE an interface VPC endpoint reaches
/// (`^vpce-svc-[0-9a-f]+$`).
const VPC_ENDPOINT_SERVICE_ID_PREFIX: &str = "vpce-svc-";

/// How many characters of a derived digest an id of either family carries after its prefix,
/// so the whole id is the 17 hexadecimal digits AWS writes one in: the leading `0` of an
/// issued id plus this many.
const DERIVED_ID_DIGITS: usize = 16;

/// How many characters the per-endpoint label of a VPC-endpoint DNS name carries, the
/// `-<label>` AWS appends to the endpoint's id in the name's first segment.
const DNS_LABEL_CHARS: usize = 8;

/// The DNS name a read reports for the license endpoint `license_endpoint_id`, as a call
/// signed for `region` reports it.
///
/// `GetLicenseEndpointResponse$dnsName` is "the DNS name" of a license endpoint, and a
/// license endpoint IS an interface VPC endpoint: the service stands one up in the VPC and
/// subnets the create named, so the name a read reports is a VPC-endpoint DNS name and
/// carries that form's fixed labels — the endpoint's own `vpce-` id with the per-endpoint
/// label appended, the `vpce-svc-` id of the endpoint service it reaches, the Region, the
/// `vpce` label, and the zone that Region's partition publishes its endpoints in
/// ([`addressing::partition_endpoint_dns_suffix`], the same reading every other
/// partition-aware name in this workspace takes).
///
/// Every variable part is derived from state this emulator holds and from the Region the
/// request was signed for, never taken from a request body and never random: the endpoint id
/// and the label are derived from the license endpoint's OWN id, so two reads of one endpoint
/// report one name and no two endpoints share one, and the endpoint-service id is derived
/// from the Region alone, because every license endpoint of a Region reaches the one licence
/// endpoint service published there. The derivation is the workspace's one stable mixing
/// ([`::service_common::stable_hex_id`]), so the same endpoint names the same host in every
/// build.
///
/// Nothing dials this name: the emulator serves no licence protocol, the member is metadata a
/// client parses — to configure a licence client, or to assert the endpoint landed in the
/// right Region — and a VPC-endpoint name resolves only inside the VPC that holds the
/// endpoint, so it addresses no reachable infrastructure. A client that has to reach THIS
/// process reaches it at the emulator's own endpoint, which is what every operation of this
/// service answers on.
#[must_use]
pub fn license_endpoint_dns_name(license_endpoint_id: &str, region: &str) -> String {
    format!(
        "{}-{}.{}.{region}.{VPC_ENDPOINT_DNS_LABEL}.{}",
        vpc_endpoint_id(license_endpoint_id),
        vpc_endpoint_dns_label(license_endpoint_id),
        license_endpoint_service_id(region),
        addressing::partition_endpoint_dns_suffix(region),
    )
}

/// The id of the interface VPC endpoint the license endpoint `license_endpoint_id` is served
/// through: AWS's `vpce-` id form, 17 hexadecimal digits under a leading `0`, derived from
/// the license endpoint's own id.
fn vpc_endpoint_id(license_endpoint_id: &str) -> String {
    format!(
        "{VPC_ENDPOINT_ID_PREFIX}0{}",
        derived_digits(
            &["license-endpoint-vpc-endpoint", license_endpoint_id],
            DERIVED_ID_DIGITS,
        )
    )
}

/// The per-endpoint label AWS appends to the endpoint's id in the first segment of a
/// VPC-endpoint DNS name, derived from the same license endpoint id: [`DNS_LABEL_CHARS`]
/// characters of the digits-and-lowercase alphabet a DNS label is written in.
fn vpc_endpoint_dns_label(license_endpoint_id: &str) -> String {
    derived_digits(
        &["license-endpoint-dns-label", license_endpoint_id],
        DNS_LABEL_CHARS,
    )
}

/// The id of the endpoint SERVICE a Region's license endpoints reach: AWS's `vpce-svc-` id
/// form, 17 hexadecimal digits under a leading `0`.
///
/// Derived from the Region alone, because the licence plane is ONE endpoint service per
/// Region: two license endpoints of a Region name the same service, and two Regions name
/// different ones.
fn license_endpoint_service_id(region: &str) -> String {
    format!(
        "{VPC_ENDPOINT_SERVICE_ID_PREFIX}0{}",
        derived_digits(&["license-endpoint-service", region], DERIVED_ID_DIGITS)
    )
}

/// `characters` hexadecimal digits derived from `parts`, through the workspace's one stable
/// mixing ([`::service_common::stable_hex_id`]).
///
/// The ONE derivation every label of a license endpoint's DNS name is taken from, so each one
/// is a function of what it names and of nothing else, and each carries exactly the number of
/// digits AWS writes that label in however wide the mixing itself is.
fn derived_digits(parts: &[&str], characters: usize) -> String {
    ::service_common::stable_hex_id(parts)
        .chars()
        .take(characters)
        .collect()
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

    /// RULE: the status message states that there is no condition to report, whatever status
    /// the endpoint carries, and the summary reports the very same text the single read does.
    ///
    /// The rows are every status this emulator puts an endpoint in, because the rule
    /// generalises over the status: the member qualifies a status, it does not restate one.
    #[test]
    fn the_status_message_states_that_there_is_no_condition_to_report() {
        let cases = [
            LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS,
            LICENSE_ENDPOINT_STATUS_READY,
            LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
        ];
        let region = "us-east-1";
        for case in cases {
            let mut stored = endpoint("le-0123456789abcdef0123456789abcdef");
            stored.status = case.to_string();
            let message = stored.status_message();
            assert_eq!(
                message, LICENSE_ENDPOINT_NO_STATUS_MESSAGE,
                "case {case:?}: expected {LICENSE_ENDPOINT_NO_STATUS_MESSAGE:?}, got \
                 {message:?}"
            );
            assert!(
                message.len() <= MAX_STATUS_MESSAGE,
                "case {case:?}: expected a message within 0..{MAX_STATUS_MESSAGE} \
                 characters, got {message:?}"
            );
            let summary = stored.summary(region);
            assert_eq!(
                (summary.status, summary.status_message),
                (Some(case.to_string()), Some(message.clone())),
                "case {case:?}: expected the summary to carry the status and the message \
                 the read reports, got {:?}",
                stored.summary(region)
            );
        }
    }

    /// How many hexadecimal digits an issued `vpce-`/`vpce-svc-` id carries after its prefix:
    /// the 17 of AWS's long id form, which [`DERIVED_ID_DIGITS`] plus the leading `0` make up.
    const ISSUED_ID_DIGITS: usize = DERIVED_ID_DIGITS + 1;

    /// A VPC-endpoint DNS name read back into the labels it is built from, so a row asserts on
    /// each part rather than on one long string.
    struct VpcEndpointDnsName {
        /// The endpoint's own `vpce-` id, the first label up to the per-endpoint label.
        endpoint_id: String,
        /// The per-endpoint label AWS appends to that id.
        label: String,
        /// The `vpce-svc-` id of the endpoint service the endpoint reaches.
        service_id: String,
        /// The Region label.
        region: String,
        /// The `vpce` label AWS publishes every VPC endpoint under.
        vpce_label: String,
        /// Everything after it: the zone of the Region's partition.
        zone: String,
    }

    /// `name` split into its labels, `None` for a name that is not of the VPC-endpoint form at
    /// all (too few labels, or a first label carrying no per-endpoint label).
    fn parse_dns_name(name: &str) -> Option<VpcEndpointDnsName> {
        let labels: Vec<&str> = name.split('.').collect();
        let [first, service_id, region, vpce_label, zone @ ..] = labels.as_slice() else {
            return None;
        };
        let (endpoint_id, label) = first.rsplit_once('-')?;
        Some(VpcEndpointDnsName {
            endpoint_id: endpoint_id.to_string(),
            label: label.to_string(),
            service_id: (*service_id).to_string(),
            region: (*region).to_string(),
            vpce_label: (*vpce_label).to_string(),
            zone: zone.join("."),
        })
    }

    /// Whether `value` is `digits` lowercase hexadecimal digits, which is how AWS writes the
    /// suffix of a `vpce-` or `vpce-svc-` id.
    fn is_lowercase_hex(value: &str, digits: usize) -> bool {
        value.chars().count() == digits
            && value
                .chars()
                .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))
    }

    /// RULE: the DNS name a read reports for a license endpoint is the name of the interface
    /// VPC endpoint it is served through — the endpoint's own `vpce-` id with its
    /// per-endpoint label, the `vpce-svc-` id of the endpoint service it reaches, the Region
    /// the call was signed for, the `vpce` label and the zone that Region's partition
    /// publishes its endpoints in — with every variable part derived from the endpoint's own
    /// id and that Region.
    ///
    /// The rows span what the rule generalises over: the endpoint (two of one Region, so the
    /// name is a function of the endpoint and not of the Region alone) and the Region's
    /// partition (the commercial one, a second commercial Region, China, GovCloud and an
    /// isolated partition). The expected zones are written out here independently of the code
    /// that derives them, from the partition table the workspace reads
    /// (`service_common::data_plane_addressing::NON_COMMERCIAL_PARTITION_DNS_SUFFIXES`, whose
    /// default is the commercial `amazonaws.com`), and the isolated row is one no recording
    /// of this service cites.
    #[test]
    fn the_dns_name_is_the_vpc_endpoint_name_of_its_own_region() {
        let first = "le-0123456789abcdef0123456789abcdef";
        let second = "le-fedcba9876543210fedcba9876543210";
        // (case, the license endpoint id, the Region the call was signed for, the zone)
        let rows: &[(&str, &str, &str, &str)] = &[
            ("the commercial partition", first, "us-east-1", "amazonaws.com"),
            (
                "another endpoint of the same Region",
                second,
                "us-east-1",
                "amazonaws.com",
            ),
            (
                "another Region of the same partition",
                first,
                "eu-west-3",
                "amazonaws.com",
            ),
            ("the China partition", first, "cn-north-1", "amazonaws.com.cn"),
            ("GovCloud", first, "us-gov-west-1", "amazonaws.com"),
            ("an isolated partition", first, "us-iso-east-1", "c2s.ic.gov"),
        ];

        let mut names: Vec<(&str, String)> = Vec::new();
        for (case, license_endpoint_id, region, zone) in rows {
            let name = license_endpoint_dns_name(license_endpoint_id, region);
            let parsed = parse_dns_name(&name).unwrap_or_else(|| {
                panic!("case {case:?}: expected a VPC endpoint DNS name, got {name:?}")
            });
            let endpoint_digits = parsed
                .endpoint_id
                .strip_prefix(VPC_ENDPOINT_ID_PREFIX)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected an id under {VPC_ENDPOINT_ID_PREFIX:?}, got {:?} \
                         in {name:?}",
                        parsed.endpoint_id
                    )
                });
            assert!(
                is_lowercase_hex(endpoint_digits, ISSUED_ID_DIGITS),
                "case {case:?}: expected {ISSUED_ID_DIGITS} hexadecimal digits of endpoint id, \
                 got {endpoint_digits:?} in {name:?}"
            );
            assert!(
                parsed.label.chars().count() == DNS_LABEL_CHARS
                    && parsed
                        .label
                        .chars()
                        .all(|character| character.is_ascii_lowercase()
                            || character.is_ascii_digit()),
                "case {case:?}: expected a {DNS_LABEL_CHARS}-character endpoint label, got {:?} \
                 in {name:?}",
                parsed.label
            );
            let service_digits = parsed
                .service_id
                .strip_prefix(VPC_ENDPOINT_SERVICE_ID_PREFIX)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a service id under \
                         {VPC_ENDPOINT_SERVICE_ID_PREFIX:?}, got {:?} in {name:?}",
                        parsed.service_id
                    )
                });
            assert!(
                is_lowercase_hex(service_digits, ISSUED_ID_DIGITS),
                "case {case:?}: expected {ISSUED_ID_DIGITS} hexadecimal digits of endpoint \
                 service id, got {service_digits:?} in {name:?}"
            );
            assert_eq!(
                parsed.region, *region,
                "case {case:?}: expected the Region label {region:?}, got {:?} in {name:?}",
                parsed.region
            );
            assert_eq!(
                parsed.vpce_label, VPC_ENDPOINT_DNS_LABEL,
                "case {case:?}: expected the {VPC_ENDPOINT_DNS_LABEL:?} label, got {:?} in \
                 {name:?}",
                parsed.vpce_label
            );
            assert_eq!(
                parsed.zone, *zone,
                "case {case:?}: expected the zone {zone:?}, got {:?} in {name:?}",
                parsed.zone
            );

            // The name is a function of the endpoint and the Region and of nothing else, so a
            // second read of the same endpoint reports the very same name.
            let again = license_endpoint_dns_name(license_endpoint_id, region);
            assert_eq!(
                again, name,
                "case {case:?}: expected one name for one endpoint, got {name:?} then {again:?}"
            );
            names.push((case, name));
        }

        // No two of the rows name the same host: a second endpoint of one Region and the same
        // endpoint in another Region are each a name of their own.
        for (index, (case, name)) in names.iter().enumerate() {
            for (other_case, other) in names.iter().skip(index + 1) {
                assert_ne!(
                    name, other,
                    "case {case:?}: expected a name {other_case:?} does not also carry, got \
                     {name:?}"
                );
            }
        }

        // The endpoint SERVICE is the one the Region publishes, so two endpoints of a Region
        // reach the same service id and an endpoint of another Region does not.
        let service_of = |license_endpoint_id: &str, region: &str| {
            parse_dns_name(&license_endpoint_dns_name(license_endpoint_id, region))
                .map(|parsed| parsed.service_id)
        };
        assert_eq!(
            service_of(first, "us-east-1"),
            service_of(second, "us-east-1"),
            "expected two endpoints of one Region to reach one endpoint service, got {:?} and \
             {:?}",
            service_of(first, "us-east-1"),
            service_of(second, "us-east-1")
        );
        assert_ne!(
            service_of(first, "us-east-1"),
            service_of(first, "eu-west-3"),
            "expected each Region to publish its own endpoint service, got {:?} in both",
            service_of(first, "us-east-1")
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
