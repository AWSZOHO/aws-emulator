// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a tag operation is about, out of the two members that name one.
//!
//! One concern of this service's state, reached from the [`crate::state`] root like every
//! other primitive there. `AddTags` and `RemoveTags` carry the same pair of members —
//! `ResourceId`, "the Amazon EMR resource identifier to which tags will be added", and the
//! `ClusterId` that "scopes the tag operation" — and the pair says which resource the call
//! is ABOUT rather than what it does to it, so both operations resolve their target through
//! the one reading here.

use super::*;

impl ComAmazonawsEmrElasticmapreduceState {
    /// The tag set of the resource a tag operation's `ResourceId` names, scoped by the
    /// `ClusterId` the request carries, or why no resource of this account answers to it.
    ///
    /// The order is Amazon EMR's own:
    ///
    /// * "the Amazon EMR resource identifier to which tags will be added. For example, a
    ///   cluster identifier or an Amazon EMR Studio ID" (`AddTags$ResourceId` doc) is the
    ///   member that names the resource being tagged, so it is resolved FIRST and on its
    ///   own: an id this service holds a resource under IS the target, whatever the
    ///   request's other member carries. The `ClusterId` beside it only "scopes the tag
    ///   operation" (`AddTags$ClusterId` / `RemoveTags$ClusterId` doc) — it is not the
    ///   resource being tagged — so on that path it is neither resolved nor judged, which
    ///   is why a scoping value the modelled bound on the member would refuse decides
    ///   nothing about a call that names a resource this account holds;
    /// * otherwise the `ClusterId` is what the `ResourceId` has to be resolved against —
    ///   "required when the resource being tagged is a session-scoped resource" — so the
    ///   cluster it names is resolved and the resource is looked for among that cluster's
    ///   sessions. `ClusterId` is `len 0..256`, so the empty string reaches a handler, and
    ///   it scopes nothing;
    /// * with neither naming a resource, the id alone said which resource it meant, so the
    ///   refusal is the one the surface that owns an id of that form answers.
    ///
    /// WHICH resource the pair names is decided by reads alone, so the store is borrowed
    /// mutably once — for the target that was resolved — rather than once per candidate.
    pub fn tag_target_mut(
        &mut self,
        cluster_id: Option<&str>,
        resource_id: &str,
        now: SystemTime,
    ) -> Result<TagSetMut<'_>, TagTargetRefusal> {
        /// The resource the pair named, as the reads below resolved it.
        enum Named {
            /// The `ResourceId` names a cluster this service holds.
            Cluster,
            /// It names a Studio this service holds.
            Studio,
            /// It names neither, and the scoping cluster it is resolved against is held, so
            /// what is left is a session of that cluster.
            SessionOf(String),
        }

        let named = if self.clusters.contains_key(resource_id) {
            Named::Cluster
        } else if self.studios.contains_key(resource_id) {
            Named::Studio
        } else if let Some(scoping) = cluster_id.filter(|id| !id.is_empty()) {
            if !self.clusters.contains_key(scoping) {
                return Err(TagTargetRefusal::MalformedClusterId(scoping.to_string()));
            }
            Named::SessionOf(scoping.to_string())
        } else {
            // Nothing resolved: the refusal is the one the surface that owns an id of this
            // form answers, so a caller reads here the same sentence a read of the resource
            // it asked about answers.
            if resource_id.starts_with(STUDIO_ID_PREFIX) {
                return Err(TagTargetRefusal::Absent(unknown_studio_message()));
            }
            return Err(TagTargetRefusal::MalformedClusterId(
                resource_id.to_string(),
            ));
        };

        match named {
            Named::Cluster => match self.clusters.get_mut(resource_id) {
                Some(cluster) => {
                    // Materialises the transitions the clock already made due, which were
                    // owed at this instant whether or not anybody asked about a tag.
                    cluster.advance_to(now);
                    Ok(TagSetMut::List(&mut cluster.tags))
                }
                None => Err(TagTargetRefusal::MalformedClusterId(
                    resource_id.to_string(),
                )),
            },
            Named::Studio => match self.studios.get_mut(resource_id) {
                Some(studio) => Ok(TagSetMut::Optional(&mut studio.tags)),
                None => Err(TagTargetRefusal::Absent(unknown_studio_message())),
            },
            Named::SessionOf(scoping) => match self.clusters.get_mut(&scoping) {
                Some(cluster) => {
                    cluster.advance_to(now);
                    match cluster.session_mut(resource_id) {
                        Some(session) => Ok(TagSetMut::Optional(&mut session.session.tags)),
                        None => Err(TagTargetRefusal::MalformedSessionId(
                            resource_id.to_string(),
                        )),
                    }
                }
                None => Err(TagTargetRefusal::MalformedClusterId(scoping)),
            },
        }
    }
}

/// How a tag operation refuses a `ResourceId` it cannot use: the resource the member names,
/// then the id the request sent, quoted, through the tail every quoted-value sentence of
/// this service ends in ([`not_valid_message`]).
///
/// Recorded behavior for the text, on a tag call that carried no `ResourceId` at all, where
/// the id reads [`ABSENT_VALUE`]. The pair of members says WHICH resource the call is about
/// (see this module's docs), so with the member that names the resource missing there is no
/// surface to answer for, and Amazon EMR states the member's own class instead: an id of
/// that class the account holds no resource under is refused by the surface that owns an id
/// of its form ([`TagTargetRefusal`]).
pub fn malformed_resource_id_message(resource_id: &str) -> String {
    format!("Resource id {}", not_valid_message(resource_id))
}

/// The refusal a tag operation answers a `ResourceId` it cannot use with: that sentence
/// under the discriminator the tag plane publishes for the class
/// ([`error_code::MALFORMED_RESOURCE_ID`]).
///
/// The code is paired with the wording HERE, in the one place the wording is built, so the
/// two tag operations cannot answer this sentence under two codes.
pub fn malformed_resource_id(resource_id: &str) -> InvalidRequestException {
    InvalidRequestException {
        error_code: Some(error_code::MALFORMED_RESOURCE_ID.to_string()),
        message: Some(malformed_resource_id_message(resource_id)),
    }
}
