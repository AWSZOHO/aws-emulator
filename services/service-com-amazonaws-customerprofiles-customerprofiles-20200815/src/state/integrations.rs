// SPDX-License-Identifier: CC0-1.0

//! The INTEGRATIONS of a domain: the data source `PutIntegration` attached to it, and —
//! where that call carried a `FlowDefinition` — the Amazon AppFlow flow the service has
//! created to read that source.
//!
//! An integration is identified by its `Uri` ("The URI of the S3 bucket or any other type
//! of data source"): every read and the delete address one by that value, and "[a]n
//! integration can belong to only one domain", so the records live on [`super::Domain`]
//! and are dropped with it.
//!
//! For an integration whose source is read through Amazon AppFlow the `Uri` is not a value
//! the caller chose: `FlowDefinition` is "[t]he configurations that control how Customer
//! Profiles retrieves data from the source, Amazon AppFlow. Customer Profiles uses this
//! information to create an AppFlow flow on behalf of customers", and the integration is
//! then addressed by the ARN of that flow — which is why the `Uri` such a call stores is
//! the one AppFlow minted for the flow it created (see
//! [`super::put_integration_flow`]) rather than one spelled here.

use std::collections::HashMap;
use std::time::SystemTime;

use crate::ops::types::{IntegrationStats, ListIntegrationItem};

/// Emulator resource guard, NOT an AWS quota: the most integrations this emulator stores
/// for one domain. Set well above any realistic emulator workload, and checked before the
/// insert so repeated `PutIntegration` calls cannot grow the store without bound.
pub const MAX_INTEGRATIONS_PER_DOMAIN: usize = 1_000;

/// The `ObjectTypeName` of the template AWS ingests UNSTRUCTURED data through, which is
/// what `IsUnstructured` reports an integration of ("Boolean that shows if the Flow that's
/// associated with the Integration is created in Amazon Appflow, or with ObjectTypeName
/// equals _unstructured via API/CLI in flowDefinition").
pub const UNSTRUCTURED_OBJECT_TYPE: &str = "_unstructured";

/// The `Scope` an integration applies at when the request names none: "Specifies whether
/// the integration applies to profile level data (associated with profiles) or domain level
/// data (not associated with any specific profile). The default value is PROFILE." The
/// service fills it in, so every stored integration has a scope and every read reports one.
pub const SCOPE_PROFILE: &str = "PROFILE";

/// One stored integration: the source `PutIntegration` attached to a domain, the mapping it
/// ingests through, and the flow this service had created for it.
#[derive(Debug, Clone)]
pub struct StoredIntegration {
    /// `Uri`, as stored (also this record's key in [`super::Domain::integrations`]): the
    /// data source the integration reads, which for an AppFlow-read source is the ARN of
    /// the flow that reads it.
    pub uri: String,
    /// `ObjectTypeName`, as stored: the profile object type the ingested data is mapped
    /// through.
    pub object_type_name: Option<String>,
    /// `ObjectTypeNames`, as stored: the per-event-type mapping an integration with more
    /// than one event type ingests through.
    pub object_type_names: Option<HashMap<String, String>>,
    /// `RoleArn`, as stored: "The Integration uses this role to make Customer Profiles
    /// requests on your behalf".
    pub role_arn: Option<String>,
    /// `Scope`, as stored: the value the request named, or the default the service applies
    /// to an integration that named none ([`SCOPE_PROFILE`]).
    pub scope: String,
    /// `EventTriggerNames`, as stored.
    pub event_trigger_names: Option<Vec<String>>,
    /// `Tags`, as stored.
    pub tags: Option<HashMap<String, String>>,
    /// The `flowName` of the Amazon AppFlow flow this service had created for the
    /// integration, for an integration whose source is read through one; `None` for an
    /// integration created from a `Uri` alone, which names a source nothing was created
    /// for. It is what lets a later `PutIntegration` of the SAME integration re-define
    /// that same flow instead of colliding with it.
    pub flow_name: Option<String>,
    /// `CreatedAt`: generated when the integration was first attached, and kept when a
    /// later put re-states it.
    pub created_at: SystemTime,
    /// `LastUpdatedAt`: the last time the integration was written.
    pub last_updated_at: SystemTime,
}

impl StoredIntegration {
    /// `IsUnstructured` as a read of this integration reports it: reported for an
    /// integration that ingests through the unstructured template
    /// ([`UNSTRUCTURED_OBJECT_TYPE`]), and absent for every other, which is structured
    /// data mapped through an object type of the domain.
    pub fn is_unstructured(&self) -> Option<bool> {
        self.object_type_name
            .as_deref()
            .filter(|name| *name == UNSTRUCTURED_OBJECT_TYPE)
            .map(|_| true)
    }

    /// `Tags` as an integration projection reports it: the tag map this integration
    /// carries, PRESENT and empty for one that carries none, exactly as
    /// [`super::Domain::reported_tags`] reports a domain's.
    pub fn reported_tags(&self) -> Option<HashMap<String, String>> {
        Some(self.tags.clone().unwrap_or_default())
    }

    /// This integration as one entry of a LISTING of the integrations of `domain_name`:
    /// every member `ListIntegrationItem` declares, read off this same stored record, so a
    /// listing reports an integration exactly as a read of that one integration does.
    ///
    /// `WorkflowId` identifies the ingestion WORKFLOW a `CreateIntegrationWorkflow` runs;
    /// an integration a put attached had none run for it, so there is no workflow to name
    /// — the same answer the put and the read of it give. `Stats` is not a member of this
    /// shape: the ingestion backlog belongs to the read of one integration.
    pub fn list_item(&self, domain_name: &str) -> ListIntegrationItem {
        ListIntegrationItem {
            domain_name: domain_name.to_string(),
            uri: self.uri.clone(),
            object_type_name: self.object_type_name.clone(),
            created_at: super::to_date_time(self.created_at),
            last_updated_at: super::to_date_time(self.last_updated_at),
            tags: self.reported_tags(),
            object_type_names: self.object_type_names.clone(),
            workflow_id: None,
            is_unstructured: self.is_unstructured(),
            role_arn: self.role_arn.clone(),
            event_trigger_names: self.event_trigger_names.clone(),
            scope: Some(self.scope.clone()),
        }
    }
}

impl super::ComAmazonawsCustomerprofilesCustomerprofiles20200815State {
    /// Every integration of `region` that reads `uri`, as (the name of the domain holding
    /// it, that integration projected as one listed entry), walked in domain-name order.
    ///
    /// This is the ACCOUNT-wide view of one source: "[a]n integration can belong to only one
    /// domain", so a source is held by at most one domain and the answer is at most one
    /// entry long — but the set is computed by walking the Region's domains rather than
    /// assumed, so a source attached to a second domain is reported for both. The cursor is
    /// the domain name, which is unique within the Region and already walked in ascending
    /// order, so a page of this listing resumes exactly like every other.
    ///
    /// Each entry is [`StoredIntegration::list_item`], the SAME projection the listing of one
    /// domain's integrations serves, so the two listings cannot disagree about an integration
    /// they both report.
    pub fn account_integrations_of_uri(
        &self,
        region: &str,
        uri: &str,
    ) -> Vec<(String, ListIntegrationItem)> {
        self.domains_in(region)
            .into_iter()
            .flatten()
            .filter_map(|(name, domain)| Some((name.clone(), domain.integration(uri)?.list_item(name))))
            .collect()
    }
}

impl super::Domain {
    /// The integration this domain holds under `uri`, or `None` when it holds none.
    pub fn integration(&self, uri: &str) -> Option<&StoredIntegration> {
        self.integrations.get(uri)
    }

    /// The `Stats` a read of one integration of this domain reports: the ingestion backlog
    /// that read publishes beside the stored record.
    ///
    /// What is still owed an ingest is held at the DOMAIN — the records of the files
    /// written to its upload jobs that no call has started
    /// ([`super::Domain::pending_ingestion_objects`]) — because this service queues profile
    /// data for ingestion per domain rather than per source: an integration names where data
    /// is read FROM, and the records read through one are ingested as they arrive. So the
    /// backlog a read of an integration reports is counted off that same state, and a read
    /// of the integration and a read of its domain agree about how much is waiting.
    pub fn integration_stats(&self) -> IntegrationStats {
        IntegrationStats {
            pending_ingestion_object_count: self.pending_ingestion_objects(),
        }
    }

    /// Attach `integration` to this domain, keeping the instant an integration already
    /// stored under the same `Uri` was created with — a put that re-states an integration
    /// edits it rather than replacing it, so `CreatedAt` is the instant it was FIRST
    /// attached.
    ///
    /// Answers `false` without storing anything when the domain already holds
    /// [`MAX_INTEGRATIONS_PER_DOMAIN`] integrations and this is not one of them.
    pub fn put_integration(&mut self, mut integration: StoredIntegration) -> bool {
        match self.integrations.get(&integration.uri) {
            Some(held) => integration.created_at = held.created_at,
            None if self.integrations.len() >= MAX_INTEGRATIONS_PER_DOMAIN => return false,
            None => {}
        }
        self.integrations
            .insert(integration.uri.clone(), integration);
        true
    }

    /// Drop the integration this domain holds under `uri`, answering the record removed or
    /// `None` when it holds none — which is what tells a delete there was nothing to
    /// delete. The record carries the name of the flow that was created for it, so the
    /// caller can drop that too.
    pub fn remove_integration(&mut self, uri: &str) -> Option<StoredIntegration> {
        self.integrations.remove(uri)
    }
}

/// The `ResourceNotFoundException` message a READ of an integration the domain it addressed
/// does not hold is refused with, as the service words that refusal: the `Uri` the request
/// carried and the `DomainName` its URI label named, each in brackets after the member it
/// belongs to.
///
/// It belongs to the case where the domain itself RESOLVED — an absent domain is reported as
/// such ([`integration_domain_not_found`]) — and only to the read: the delete words the same
/// absence in its own fixed sentence ([`INTEGRATION_NOT_FOUND`]).
pub fn integration_not_found(uri: &str, domain_name: &str) -> String {
    format!("Integration URI ({uri}) not found for DomainName ({domain_name})")
}

/// The `ResourceNotFoundException` message a DELETE of an integration the domain it
/// addressed does not hold is refused with: fixed text, interpolating nothing. The delete
/// echoes neither the `Uri` it named nor the `DomainName` its URI label carried, so an
/// "already gone" refusal reads the same whichever source it was asked for.
pub const INTEGRATION_NOT_FOUND: &str = "Integration not found";

/// The `ResourceNotFoundException` message the INTEGRATION surface words an absent domain
/// with: the stop-ended "with name … could not be found." sentence
/// ([`super::domain_with_name_could_not_be_found_stopped`]), whose ONLY variable part is the
/// `DomainName` the request's URI label carried. Shared by every operation addressing an
/// integration of a domain, which resolve the domain BEFORE the integration in it, so a
/// request naming a domain that was never created reads as such rather than as a missing
/// source inside a domain that does not exist.
pub fn integration_domain_not_found(domain_name: &str) -> String {
    super::domain_with_name_could_not_be_found_stopped(domain_name)
}

/// The `BadRequestException` message for a `PutIntegration` carrying neither of the two
/// members that can name the source it attaches: a put states its source either as a `Uri`
/// or as the `FlowDefinition` the service creates a flow from, so one of them has to be
/// there for the integration to read anything. Fixed text, interpolating nothing.
pub const INTEGRATION_SOURCE_MISSING: &str =
    "Either Uri or FlowDefinition must be specified to create an integration";

/// The `BadRequestException` message for a `PutIntegration` naming no profile object type
/// at all: the ingested data is mapped through an object type, which the put states as
/// `ObjectTypeName` or, for a source carrying more than one event type, as the
/// `ObjectTypeNames` map. Fixed text, interpolating nothing.
pub const INTEGRATION_OBJECT_TYPE_MISSING: &str =
    "Either ObjectTypeName or ObjectTypeNames must be specified to create an integration";

/// The `BadRequestException` message for a put whose integration this domain has no room
/// left for: the emulator's own guard on how many integrations one domain holds
/// ([`MAX_INTEGRATIONS_PER_DOMAIN`]), named with the domain the request addressed.
pub fn too_many_integrations(domain_name: &str) -> String {
    format!(
        "The maximum number of integrations for domain {domain_name} has been reached: \
         {MAX_INTEGRATIONS_PER_DOMAIN}"
    )
}
