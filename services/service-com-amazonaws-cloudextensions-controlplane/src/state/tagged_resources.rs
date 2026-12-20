// SPDX-License-Identifier: CC0-1.0

//! How a caller-supplied `resourceArn` resolves to the resource it names.
//!
//! The ARN-addressed tagging operations (`/tags/{resourceArn}`) name their resource
//! themselves rather than by a label the model constrains to one resource's identifier, so
//! this is the one place an ARN of this service is read back into the record it was minted
//! for: `ListTagsForResource` reports "the tags on a profile or profile entry", and a
//! `TagResource`/`UntagResource` that writes them resolves the same way.
//!
//! The resolution is EXACT: an ARN resolves only to the record whose own stored ARN it is,
//! so a value naming the right resource in the wrong partition, account or Region names
//! nothing — the ARN this service minted is the one it answers for. A value that resolves to
//! nothing is the tagging layer's not-found ([`super::tagged_resource_not_found`]), whatever
//! its spelling, because none of those spellings names a resource either.

use std::collections::BTreeMap;

use super::ComAmazonawsCloudextensionsControlplaneState;

/// The first segment of the resource field of a profile's ARN, from the `Profile`
/// resource's own ARN template (`profiles/{profileIdentifier}`).
const PROFILES_SEGMENT: &str = "profiles";

/// The segment that follows a profile's id in a profile ENTRY's ARN, from the
/// `ProfileEntry` resource's template
/// (`profiles/{profileIdentifier}/entries/{profileEntryIdentifier}`).
const ENTRIES_SEGMENT: &str = "entries";

impl ComAmazonawsCloudextensionsControlplaneState {
    /// The tags on the profile or profile entry `resource_arn` names, or `None` when this
    /// store holds no resource with exactly that ARN.
    ///
    /// The ARN's own fields say where to look — "an ARN that uniquely identifies a Cloud
    /// Extensions resource" carries the Region the resource lives in — and the record found
    /// there answers only when the ARN it stores is the one submitted.
    pub fn tags_by_arn(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        let arn = ::service_common::arn::parse_of(resource_arn, super::ARN_NAMESPACE)?;
        let mut segments = arn.resource.split('/');
        if segments.next()? != PROFILES_SEGMENT {
            return None;
        }
        let profile = self.profile(arn.region, segments.next()?)?;
        match segments.next() {
            // `profiles/<id>`: the profile itself.
            None => (profile.arn == resource_arn).then_some(&profile.tags),
            // `profiles/<id>/entries/<id>`: one entry of it, and nothing after.
            Some(ENTRIES_SEGMENT) => {
                let entry = profile.entry(segments.next()?)?;
                match segments.next() {
                    None => (entry.arn == resource_arn).then_some(&entry.tags),
                    Some(_) => None,
                }
            }
            Some(_) => None,
        }
    }
}
