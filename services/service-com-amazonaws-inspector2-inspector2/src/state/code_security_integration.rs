// SPDX-License-Identifier: CC0-1.0

//! The CODE SECURITY INTEGRATIONS with a source code repository provider — the
//! integrations `CreateCodeSecurityIntegration` records,
//! `GetCodeSecurityIntegration` reports one of, and `ListCodeSecurityIntegrations`
//! pages through.
//!
//! An integration is a stored RESOURCE: the create mints its
//! `CodeSecurityIntegrationArn` and records the name, provider type and provider
//! instance details it was sent, and every read reports that record — so two reads
//! of one integration agree and nothing is written when one is read.
//!
//! A created integration is [`INTEGRATION_PENDING`]: the operation's own
//! documentation states that after the create the caller completes authentication
//! and authorization WITH THE PROVIDER and then calls
//! `UpdateCodeSecurityIntegration` to finish the setup, so the status an
//! integration reports stays the one the create recorded until that call writes
//! another. The transition is owed to that call, not to the clock, which is why no
//! span falls due for it.
//!
//! Creating one is GATED on the calling account having Amazon Inspector code
//! repository scanning switched on ([`ComAmazonawsInspector2Inspector2State::code_security_enabled`]):
//! an account that has not activated it is refused, and nothing is recorded for it.
//!
//! BOUNDED by [`MAX_CODE_SECURITY_INTEGRATIONS`]: the create is the only operation
//! that adds a record and refuses once the store holds that many, so a caller
//! looping it cannot grow the store without limit.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{timestamp, ComAmazonawsInspector2Inspector2State, SERVICE_NAMESPACE, STATUS_ENABLED};
use crate::ops::types::{CodeSecurityIntegrationSummary, CodeSecurityIntegrationVpcConfiguration};

/// The `ResourceScanType` token for Amazon Inspector code repository scanning — the
/// scanning a code security integration feeds, and so the account-level activation
/// creating one is gated on.
/// Source: `smithy_query(query="shape", shape="ResourceScanType")` —
/// `EC2 | ECR | LAMBDA | LAMBDA_CODE | CODE_REPOSITORY`.
pub const CODE_REPOSITORY_SCAN_TYPE: &str = "CODE_REPOSITORY";

/// The `IntegrationStatus` token of an integration whose setup the caller has not
/// completed with the repository provider yet — what a create records, since the
/// create is only the first half of the documented two-call setup.
/// Source: `smithy_query(query="shape", shape="IntegrationStatus")` — `PENDING |
/// IN_PROGRESS | ACTIVE | INACTIVE | DISABLING |
/// ESTABLISHING_CONNECTION_IN_PROGRESS | ESTABLISHING_CONNECTION_COMPLETED |
/// ESTABLISHING_CONNECTION_FAILED | PENDING_MANIFEST_CODE | DELETE_IN_PROGRESS |
/// DELETE_FAILED`.
pub const INTEGRATION_PENDING: &str = "PENDING";

/// Why a created integration reports [`INTEGRATION_PENDING`]: `statusReason` is a
/// required member of every read of an integration, and the reason a freshly
/// created one is pending is the authorization step the caller still owes its
/// provider. The sentence states that class and nothing about the request, so every
/// pending integration reports the same one.
pub const INTEGRATION_PENDING_STATUS_REASON: &str =
    "Authorization with the repository provider has not been completed.";

/// How this service refuses a create from an account that has not switched Amazon
/// Inspector code repository scanning on. The sentence states the class of failure
/// and carries no value from the request, so every such account is refused the same
/// way.
pub const NOT_CODE_SECURITY_ENABLED_MESSAGE: &str = "Invoking account is not Code Security enabled.";

/// How this service refuses a read of an integration ARN it holds no record for.
/// The sentence states the class of failure and carries no value from the request,
/// so every ARN that names no stored integration is refused the same way.
pub const INTEGRATION_NOT_FOUND_MESSAGE: &str = "The specified integration does not exist.";

/// The most code security integrations this emulator stores before refusing to mint
/// another, so a caller looping `CreateCodeSecurityIntegration` cannot grow the
/// process heap without bound. That operation models
/// `ServiceQuotaExceededException` precisely because the real service caps
/// integrations per account too; this is the emulator's own bound, of the same order
/// as this service's other create bounds.
pub const MAX_CODE_SECURITY_INTEGRATIONS: usize = 1_000;

/// The refusal text for a create that would take the number of stored integrations
/// past [`MAX_CODE_SECURITY_INTEGRATIONS`].
pub fn too_many_code_security_integrations_message() -> String {
    format!(
        "You have reached the limit of {MAX_CODE_SECURITY_INTEGRATIONS} code security \
         integrations. Delete an integration and try again."
    )
}

/// One stored code security integration: exactly what the create was given, plus the
/// ARN the service minted for it and the two instants it maintains.
#[derive(Debug, Clone)]
pub struct StoredCodeSecurityIntegration {
    /// The minted ARN; also this record's key in
    /// [`ComAmazonawsInspector2Inspector2State::code_security_integrations`], so a
    /// record and the ARN it reports can never diverge.
    pub arn: String,
    /// The name the create named it, as sent.
    pub name: String,
    /// The `IntegrationType` token the create named — the repository provider this
    /// integration is with.
    pub integration_type: String,
    /// The `IntegrationStatus` token this integration currently reports.
    pub status: String,
    /// Why it reports that status, which every read of an integration reports
    /// beside it.
    pub status_reason: String,
    /// The provider instance the create's `details` named, for a provider whose
    /// details carry one, and `None` for a provider whose details do not (and for a
    /// create that carried no `details` at all).
    pub instance_url: Option<String>,
    /// The VPC configuration the create's `details` carried, absent for a provider
    /// instance reached without one, and never holding the TLS certificate the create
    /// supplied ([`stored_vpc_configuration`]).
    pub vpc_configuration: Option<CodeSecurityIntegrationVpcConfiguration>,
    /// The tags the create carried, absent while it carried no `tags` member at all
    /// — which is what tells a resource created without tags from one whose tags
    /// were cleared.
    pub tags: Option<BTreeMap<String, String>>,
    /// The instant the create recorded it, which `createdOn` reports.
    pub created_at: SystemTime,
    /// The instant it was last written, which `lastUpdateOn` reports. An integration
    /// nothing has updated reports its creation instant here.
    pub updated_at: SystemTime,
}

/// The VPC configuration a create's `details` carried, as it is STORED: every setting
/// that names the network path to the provider instance, and NOT the TLS certificate
/// the create supplied to trust that instance. A certificate is material the caller
/// hands over for the connection alone — no read of an integration needs it back — and a
/// record that does not hold it can never report it.
pub fn stored_vpc_configuration(
    configuration: CodeSecurityIntegrationVpcConfiguration,
) -> CodeSecurityIntegrationVpcConfiguration {
    CodeSecurityIntegrationVpcConfiguration {
        tls_certificate: None,
        ..configuration
    }
}

/// One stored integration as the wire `CodeSecurityIntegrationSummary`: its
/// identity, the provider it is with, the status it reports and the two instants it
/// maintains.
///
/// Source: `smithy_query(query="shape", shape="CodeSecurityIntegrationSummary")` —
/// every member of the summary is required.
pub fn code_security_integration_summary(
    stored: &StoredCodeSecurityIntegration,
) -> CodeSecurityIntegrationSummary {
    CodeSecurityIntegrationSummary {
        integration_arn: stored.arn.clone(),
        name: stored.name.clone(),
        r#type: stored.integration_type.clone(),
        status: stored.status.clone(),
        status_reason: stored.status_reason.clone(),
        created_on: timestamp(stored.created_at),
        last_update_on: timestamp(stored.updated_at),
    }
}

impl ComAmazonawsInspector2Inspector2State {
    /// Whether `account_id` has Amazon Inspector code repository scanning switched
    /// on — the account-level activation a code security integration belongs to. An
    /// account this store holds no record for has nothing switched on, which is the
    /// state of an account Amazon Inspector was never enabled for.
    pub fn code_security_enabled(&self, account_id: &str) -> bool {
        self.accounts
            .get(account_id)
            .is_some_and(|enablement| enablement.status_of(CODE_REPOSITORY_SCAN_TYPE) == STATUS_ENABLED)
    }

    /// Mint the ARN for a new code security integration:
    /// `arn:aws:inspector2:<region>:<account>:codesecurity-integration/<id>`.
    ///
    /// `CodeSecurityIntegrationArn` ends `codesecurity-integration/[a-f0-9-]{36}`,
    /// which is the hyphenated UUID form the real service mints that segment in. The
    /// 16 bytes behind it are this emulator's monotonic counter, so no two
    /// integrations of one run collide and the ARNs sort in the order they were
    /// created; the UUID LAYOUT is `service_common`'s one rendering of 16 opaque
    /// bytes, so it is not restated here.
    pub fn mint_code_security_integration_arn(&mut self, region: &str) -> String {
        self.next_code_security_integration_id += 1;
        let counter = self.next_code_security_integration_id.to_be_bytes();
        let mut bytes = [0u8; 16];
        // The counter's low 56 bits, placed BELOW the byte the variant bits land in,
        // so the layout never overwrites a digit of the counter.
        bytes[9..].copy_from_slice(&counter[1..]);
        let id = ::service_common::uuid_from_random_bytes(bytes);
        ::engine::emulator_arn(
            SERVICE_NAMESPACE,
            region,
            &format!("codesecurity-integration/{id}"),
        )
    }
}
