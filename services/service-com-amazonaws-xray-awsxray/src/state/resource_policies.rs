// SPDX-License-Identifier: CC0-1.0

//! The account's RESOURCE POLICIES: the documents `PutResourcePolicy` stores,
//! `ListResourcePolicies` reports and `DeleteResourcePolicy` removes.
//!
//! One concern, one file: every surface that reads or writes a resource policy
//! answers from this module, so the revision a writer mints is the revision a
//! reader reports and the limits the API publishes are written down once.
//!
//! What the API publishes about them
//! (`smithy_query(query="doc",shape="PutResourcePolicy")`): "Each resource
//! policy will be associated with a specific Amazon Web Services account. Each
//! Amazon Web Services account can have a maximum of 5 resource policies, and
//! each policy name must be unique within that account. The maximum size of each
//! resource policy is 5KB." So a policy is keyed by its NAME
//! ([`ResourcePolicyKey`]) — X-Ray is Regional, so the keyspace is the account's
//! policies IN ONE REGION, exactly as a group's is — the store holds at most
//! [`MAX_RESOURCE_POLICIES`] of them per Region and refuses a document past
//! [`MAX_RESOURCE_POLICY_BYTES`].
//!
//! A policy carries a REVISION: "By default the resource policy is created if it
//! does not exist, or updated with an incremented revision id. The revision id is
//! unique to each policy in the account. If the policy revision id does not match
//! the latest revision id, the operation will fail with an
//! InvalidPolicyRevisionIdException exception. You can also provide a
//! PolicyRevisionId of 0. In this case, the operation will fail with an
//! InvalidPolicyRevisionIdException exception if a resource policy with the same
//! name already exists."
//! ([`PutResourcePolicyRequest$PolicyRevisionId`]) — so the revision is a counter
//! the store increments per policy ([`next_revision_id`]), [`NO_POLICY_REVISION`]
//! is the revision a caller states to mean "there must be no such policy yet",
//! and a stated revision that is not the one in force is refused before anything
//! is written.
//!
//! The DOCUMENT itself is judged by the one shared reading of the IAM JSON policy
//! language ([`::service_common::iam_policy::resource_policy_defect`]), because a
//! member documented as a policy document is not satisfied by any JSON value;
//! whether such a document would lock every writer out of this API is the reading
//! beside it ([`locks_out_policy_writers`]), which is what the request's
//! `BypassPolicyLockoutCheck` waives. A document X-Ray refuses as no policy is
//! answered under `MalformedPolicyDocumentException` with NO message of its own —
//! that shape's `Message` member is optional and this class carries none, so what a
//! caller's SDK raises is built from the code alone.

use std::collections::BTreeMap;

use super::ComAmazonawsXrayAwsxrayState;
use crate::ops::types::ResourcePolicy;

/// A stored policy's key: the Region it lives in and its case-sensitive
/// `PolicyName`, which is the name "unique within that account" every call on one
/// addresses it by.
pub type ResourcePolicyKey = (String, String);

/// The most resource policies one Region of the account holds: "each Amazon Web
/// Services account can have a maximum of 5 resource policies"
/// (`smithy_query(query="doc",shape="PutResourcePolicy")`). A `PutResourcePolicy`
/// that would store one past this is refused with the modelled
/// `PolicyCountLimitExceededException`.
pub const MAX_RESOURCE_POLICIES: usize = 5;

/// The largest policy document the API takes: "the maximum size of each resource
/// policy is 5KB" (`smithy_query(query="doc",shape="PutResourcePolicy")`), in
/// bytes of the document as submitted. A longer one is refused with the modelled
/// `PolicySizeLimitExceededException`.
pub const MAX_RESOURCE_POLICY_BYTES: usize = 5 * 1024;

/// The revision a caller states to say that there must be NO policy of this name
/// yet: "you can also provide a PolicyRevisionId of 0. In this case, the operation
/// will fail … if a resource policy with the same name already exists"
/// (`PutResourcePolicyRequest$PolicyRevisionId`).
pub const NO_POLICY_REVISION: &str = "0";

/// What `PutResourcePolicy` answers for a document past [`MAX_RESOURCE_POLICY_BYTES`]:
/// the model's own statement of `PolicySizeLimitExceededException`, "exceeded the
/// maximum size for a resource policy".
pub const POLICY_SIZE_LIMIT_MESSAGE: &str = "Exceeded the maximum size for a resource policy.";

/// What `PutResourcePolicy` answers once the account already holds
/// [`MAX_RESOURCE_POLICIES`] policies: the model's own statement of
/// `PolicyCountLimitExceededException`.
pub const POLICY_COUNT_LIMIT_MESSAGE: &str =
    "Exceeded the maximum number of resource policies for a target Amazon Web Services account.";

/// What `PutResourcePolicy` answers for a document that would lock every writer
/// out of this API, where the request did not ask for that check to be bypassed:
/// the model's own statement of `LockoutPreventionException`.
pub const LOCKOUT_PREVENTION_MESSAGE: &str =
    "The provided resource policy would prevent the caller of this request from calling \
     PutResourcePolicy in the future.";

/// What a call stating a `PolicyRevisionId` that is not the one in force is
/// answered with: the model's own statement of
/// `InvalidPolicyRevisionIdException`.
///
/// FIXED text, for every shape the mismatch takes — a revision stated for a policy
/// that does not exist, one that is not the latest, and the
/// [`NO_POLICY_REVISION`] of a name already taken — because all three are the one
/// condition the class states, and the revision in force is not told to a caller
/// that did not read it.
pub const INVALID_POLICY_REVISION_MESSAGE: &str =
    "A policy revision id was provided which does not match the latest policy revision.";

/// What `DeleteResourcePolicy` answers for a policy this account and Region do not
/// hold, under the one client-error class that call models
/// (`InvalidRequestException`).
///
/// The name is the request's own, so a caller addressing several policies can tell
/// which call was refused.
pub fn no_such_policy_message(policy_name: &str) -> String {
    format!("Policy with name {policy_name} does not exist")
}

/// One stored resource policy: the document as it was accepted, the revision in
/// force for it and when that revision was written.
#[derive(Debug, Clone, Default)]
pub struct ResourcePolicyRecord {
    /// The case-sensitive `PolicyName` the policy is addressed by.
    pub policy_name: String,
    /// The document the accepted call carried, stored as submitted.
    pub policy_document: String,
    /// The revision in force, which every later call on the policy may state to
    /// make its write atomic ([`next_revision_id`]).
    pub policy_revision_id: String,
    /// When this revision was written, in seconds of epoch time — the
    /// `LastUpdatedTime` a reader reports "in Unix time seconds".
    pub last_updated_time: i64,
}

impl ResourcePolicyRecord {
    /// This record as the modelled `ResourcePolicy`.
    ///
    /// The ONE place a stored policy becomes a wire shape, so `PutResourcePolicy`
    /// and `ListResourcePolicies` report the same policy alike.
    pub fn to_resource_policy(&self) -> ResourcePolicy {
        ResourcePolicy {
            policy_name: Some(self.policy_name.clone()),
            policy_document: Some(self.policy_document.clone()),
            policy_revision_id: Some(self.policy_revision_id.clone()),
            last_updated_time: Some(::aws_smithy_types::DateTime::from_secs(
                self.last_updated_time,
            )),
        }
    }
}

/// The revision that follows `current`: the stored revision counted up, and the
/// FIRST revision for a policy that does not exist yet.
///
/// "The resource policy is created if it does not exist, or updated with an
/// incremented revision id" (`PutResourcePolicyRequest$PolicyRevisionId`), and
/// [`NO_POLICY_REVISION`] is the revision a caller states for a policy that is not
/// there — so the first revision a stored policy carries is the one after it, and
/// a revision this store cannot read as a count starts the sequence again rather
/// than making the write unanswerable.
pub fn next_revision_id(current: Option<&str>) -> String {
    let counted = current
        .and_then(|revision| revision.parse::<u64>().ok())
        .unwrap_or(0);
    counted.saturating_add(1).to_string()
}

/// Whether `document` would prevent every caller from calling this API again:
/// a statement that DENIES the write of a resource policy to every principal.
///
/// "The provided resource policy would prevent the caller of this request from
/// calling PutResourcePolicy in the future" is what
/// `LockoutPreventionException` states, and the request may waive the check with
/// `BypassPolicyLockoutCheck` ("setting this value to true increases the risk that
/// the policy becomes unmanageable"). A deny reaches the caller for certain only
/// when it names no principal in particular — the wildcard every IAM document
/// writes for "anybody" — so that is the reading: a deny scoped to principals
/// something NAMES leaves the callers outside that set able to write the policy,
/// and is not a lockout.
///
/// Takes the PARSED document, as
/// [`::service_common::iam_policy::resource_policy_defect_of`] does, so a caller
/// applying both readings parses the text once. Every part of it is read through
/// the shared policy-language readings — the statements, their action values and
/// whether their principal element names every principal
/// ([`::service_common::public_resource_policy::names_any_principal`], which reads
/// the `{"AWS": "*"}` spelling of the wildcard as well as the bare one) — so this
/// service and every other one handed the same document agree about what it says.
pub fn locks_out_policy_writers(document: &::serde_json::Value, write_action: &str) -> bool {
    ::service_common::iam_policy::statements(document)
        .into_iter()
        .any(|statement| {
            let denies = statement
                .get("Effect")
                .and_then(::serde_json::Value::as_str)
                .is_some_and(|effect| effect.eq_ignore_ascii_case("Deny"));
            denies && denies_write_to_everybody(statement, write_action)
        })
}

/// Whether one DENY statement covers `write_action` for every principal.
fn denies_write_to_everybody(
    statement: &::serde_json::Value,
    write_action: &str,
) -> bool {
    let covers_action = statement
        .get("Action")
        .map(::service_common::iam_policy::element_values)
        .unwrap_or_default()
        .iter()
        .any(|value| {
            ::service_common::iam_authorization::wildcard_match(value, write_action, false)
        });
    let reaches_everybody = statement
        .get("Principal")
        .is_some_and(::service_common::public_resource_policy::names_any_principal);
    covers_action && reaches_everybody
}

impl ComAmazonawsXrayAwsxrayState {
    /// The key a `(region, PolicyName)` pair makes. The ONE place a policy key is
    /// built, so a lookup and the write that follows it cannot disagree about
    /// which record is addressed.
    fn resource_policy_key(region: &str, policy_name: &str) -> ResourcePolicyKey {
        (region.to_string(), policy_name.to_string())
    }

    /// The policy `policy_name` names in `region`, or `None` where this account
    /// and Region hold none.
    pub fn resource_policy(&self, region: &str, policy_name: &str) -> Option<&ResourcePolicyRecord> {
        self.resource_policies
            .get(&Self::resource_policy_key(region, policy_name))
    }

    /// Every policy this account holds in `region`, in `PolicyName` order — what
    /// `ListResourcePolicies` reports. Bounded by [`MAX_RESOURCE_POLICIES`].
    pub fn held_resource_policies(&self, region: &str) -> Vec<ResourcePolicyRecord> {
        // `resource_policies` is a `BTreeMap` keyed (region, name), so one
        // Region's records are a contiguous run in `PolicyName` order.
        self.resource_policies
            .range(Self::resource_policy_key(region, "")..)
            .take_while(|((stored_region, _), _)| stored_region == region)
            .map(|(_, record)| record.clone())
            .collect()
    }

    /// Store `document` under `policy_name` in `region` at `now`, as the revision
    /// after the one in force, and report the stored record.
    ///
    /// The caller has already decided that the write is allowed — the document is
    /// a policy, it is inside the published size, the name is free or the stated
    /// revision is the one in force, and the Region is not full — so this is the
    /// write itself: it replaces the policy of that name, keeping its place in the
    /// account's five.
    pub fn put_resource_policy(
        &mut self,
        region: &str,
        policy_name: &str,
        document: &str,
        now: i64,
    ) -> &ResourcePolicyRecord {
        let key = Self::resource_policy_key(region, policy_name);
        let revision = next_revision_id(
            self.resource_policies
                .get(&key)
                .map(|held| held.policy_revision_id.as_str()),
        );
        self.resource_policies.insert(
            key.clone(),
            ResourcePolicyRecord {
                policy_name: policy_name.to_string(),
                policy_document: document.to_string(),
                policy_revision_id: revision,
                last_updated_time: now,
            },
        );
        self.resource_policies
            .get(&key)
            .expect("the record just inserted is in the store")
    }

    /// Remove the policy `policy_name` names in `region`, reporting the record
    /// that was removed, or `None` where this account and Region hold none.
    pub fn remove_resource_policy(
        &mut self,
        region: &str,
        policy_name: &str,
    ) -> Option<ResourcePolicyRecord> {
        self.resource_policies
            .remove(&Self::resource_policy_key(region, policy_name))
    }

    /// Whether this account's policies in `region` already fill the published
    /// quota, asked of a write that would store a NEW one.
    pub fn resource_policies_are_full(&self, region: &str) -> bool {
        self.held_resource_policies(region).len() >= MAX_RESOURCE_POLICIES
    }
}

/// The stored policies of every Region, keyed by [`ResourcePolicyKey`] — the type
/// of the field on the state struct, named here so the store and this module's
/// readers cannot disagree about it.
pub type ResourcePolicyStore = BTreeMap<ResourcePolicyKey, ResourcePolicyRecord>;
