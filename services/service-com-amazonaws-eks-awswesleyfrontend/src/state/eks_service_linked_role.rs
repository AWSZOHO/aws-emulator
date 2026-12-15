// SPDX-License-Identifier: CC0-1.0

//! The access entry Amazon EKS keeps for its OWN service-linked role on every
//! cluster that serves the access-entry API.
//!
//! Amazon EKS reaches the Kubernetes API of a cluster it manages as an
//! authenticated principal of its own: the service-linked role it assumes in the
//! account, filed under the IAM path reserved for one
//! (`role/aws-service-role/<service principal>/<role name>`). A cluster whose
//! `accessConfig.authenticationMode` includes the access-entry API
//! ([`ClusterRecord::serves_access_entries`]) grants Kubernetes access through
//! access entries, so EKS's own access is one of them: the entry exists from the
//! moment the cluster starts serving that API, alongside whatever the caller
//! created.
//!
//! It is an access entry like any other — the same [`AccessEntryRecord`]
//! `CreateAccessEntry` writes — so every reader of the slice reports it
//! (`ListAccessEntries`, `DescribeAccessEntry`), which is what tells a client
//! enumerating who may authenticate to the cluster that Amazon EKS itself may.
//!
//! Nothing here mints an IAM role: the role belongs to the account, and this
//! names the one principal Amazon EKS authenticates as.

use super::*;

/// The name IAM holds Amazon EKS's service-linked role under.
pub const EKS_SERVICE_LINKED_ROLE_NAME: &str = "AWSServiceRoleForAmazonEKS";

/// The ARN of Amazon EKS's service-linked role in this account:
/// `arn:<partition>:iam::<account>:role/aws-service-role/<service
/// principal>/<role name>`.
///
/// IAM files a service-linked role under the service principal of the service it
/// is linked to, which is this service's own [`EKS_SERVICE_PRINCIPAL`]. IAM is
/// global, which is what the empty region renders, and the account is the one
/// this emulator serves — the same account every ARN it mints carries — so the
/// entry a cluster holds for this role names a principal of the caller's own
/// account.
pub fn eks_service_linked_role_arn() -> String {
    ::engine::emulator_arn(
        "iam",
        "",
        &format!("role/aws-service-role/{EKS_SERVICE_PRINCIPAL}/{EKS_SERVICE_LINKED_ROLE_NAME}"),
    )
}

/// The access entry a cluster holds for Amazon EKS's own service-linked role.
///
/// Everything the entry reports is computed here and stored, exactly as
/// `CreateAccessEntry` stores what it wrote: `type` is `STANDARD` (the type of
/// every IAM principal that is not a node), `username` is the identity that
/// principal presents to the API server ([`default_username`]), and the ARN and
/// the two instants are the server-generated parts. It carries no access-policy
/// association: the policies an entry is granted are the ones
/// `AssociateAccessPolicy` writes, and nothing grants this one a published
/// policy.
///
/// `None` only if the ARN above is not an IAM principal ARN
/// ([`parse_iam_principal_arn`]), which is what every access entry is keyed by.
pub fn service_linked_role_access_entry(
    region: &str,
    cluster_name: &str,
    now: SystemTime,
) -> Option<AccessEntryRecord> {
    let principal_arn = eks_service_linked_role_arn();
    let principal = parse_iam_principal_arn(&principal_arn)?;
    let arn = access_entry_arn(region, cluster_name, &principal, &principal_arn);
    let username = default_username(ACCESS_ENTRY_TYPE_STANDARD, &principal_arn);
    Some(AccessEntryRecord {
        cluster_name: cluster_name.to_string(),
        principal_arn,
        arn,
        created_at: now,
        // Nothing has modified the entry: the cluster that holds it is its last
        // change.
        modified_at: now,
        kubernetes_groups: Vec::new(),
        username,
        entry_type: ACCESS_ENTRY_TYPE_STANDARD.to_string(),
        tags: BTreeMap::new(),
        // No call carried an idempotency token for this entry: Amazon EKS keeps
        // it, no `CreateAccessEntry` of the caller's wrote it.
        client_request_token: None,
        associated_policies: BTreeMap::new(),
    })
}

impl ClusterRecord {
    /// Put the access entry for Amazon EKS's own service-linked role on this
    /// cluster, if it serves the access-entry API and does not hold it yet.
    ///
    /// IDEMPOTENT: a cluster that already holds an entry for that principal keeps
    /// the one it holds, so this never overwrites what a later call wrote or
    /// re-files one the caller deleted. It writes nothing at all for a cluster
    /// that serves no access-entry API (one authenticating through the `aws-auth`
    /// ConfigMap alone keeps no access entries) or for one `RegisterCluster`
    /// connected (Amazon EKS manages no Kubernetes access on it).
    pub fn ensure_service_linked_role_access_entry(&mut self, region: &str, now: SystemTime) {
        if self.is_connected() || !self.serves_access_entries() {
            return;
        }
        let principal_arn = eks_service_linked_role_arn();
        if self.access_entries.contains_key(&principal_arn) {
            return;
        }
        if let Some(entry) = service_linked_role_access_entry(region, &self.name, now) {
            self.access_entries.insert(principal_arn, entry);
        }
    }
}
