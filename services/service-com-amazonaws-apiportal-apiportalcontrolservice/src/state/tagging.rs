// SPDX-License-Identifier: CC0-1.0

//! Tags as the tagging operations reach them: the tag set of the resource an ARN names,
//! and the shape a response reports a tag set in.
//!
//! `ListTagsForResource` / `TagResource` / `UntagResource` address a resource by ARN
//! rather than by id, so the rule all three share lives here: the tags a request means
//! are the ones persisted on the record whose ARN the request carries, and nothing
//! else. The resolution of that ARN to a record is the one this service already
//! performs — [`super::parse_apiportal_resource`] and the page readers beside it — so a
//! reader and a writer of one resource's tags resolve the same values.

use std::collections::{BTreeMap, HashMap};

use super::ComAmazonawsApiportalApiportalcontrolserviceState;

/// A tag set as a response reports it: absent when it is empty.
///
/// `Tags` is `@length(min: 1, max: 50)` (`smithy_query(query="shape", shape="Tags")`),
/// so an empty map is not a value the shape admits — a resource carrying no tags
/// reports none rather than an empty map. The one place that rule is applied, so every
/// shape of this service that carries `tags` reports an untagged resource alike.
pub fn tags_or_none(tags: &BTreeMap<String, String>) -> Option<HashMap<String, String>> {
    if tags.is_empty() {
        return None;
    }
    Some(
        tags.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// Which record of this store an ARN-addressed tagging request names.
///
/// The ONE reading of a tagging request's `resourceArn`: the reader and the two writers
/// resolve an ARN through this, so they cannot disagree about which record a tag belongs
/// to. Each variant names a record that keeps a tag set of its own — the one the
/// resource's own read reports it from. An ARN of any other API Portal resource names no
/// record this store holds, because every operation that would mint one is still
/// scaffolded.
enum TaggedResource<'a> {
    /// A product, by `productId`.
    Product(&'a str),
    /// One page of a product, by `(productId, productPageId)`.
    ProductPage(&'a str, &'a str),
    /// The sharing policy a product carries, by the `productId` that owns it: the policy
    /// is a tag-carrying sub-resource in its own right — `PutProductSharingPolicy`
    /// supplies its tags and `GetProductSharingPolicy` reports them — addressed by the
    /// ARN of the sub-resource it is.
    SharingPolicy(&'a str),
}

/// The record `resource_arn` names, or `None` for an ARN of no resource kind this
/// service holds. The ARN forms are read the one way this service reads each of them.
fn tagged_resource(resource_arn: &str) -> Option<TaggedResource<'_>> {
    if let Some(product_id) = super::parse_product_arn(resource_arn) {
        return Some(TaggedResource::Product(product_id));
    }
    if let Some((product_id, page_id)) = super::parse_product_page_arn(resource_arn) {
        return Some(TaggedResource::ProductPage(product_id, page_id));
    }
    super::parse_sharing_policy_arn(resource_arn).map(TaggedResource::SharingPolicy)
}

impl ComAmazonawsApiportalApiportalcontrolserviceState {
    /// The tag set persisted on the resource `resource_arn` names, or `None` when this
    /// store holds no resource under that ARN.
    ///
    /// The READ counterpart of [`Self::tags_for_resource_mut`], resolving the ARN
    /// through the same [`TaggedResource`] reading: each resource keeps its tags on its
    /// own record — the record that resource's own read reports them from — so one
    /// resource's tags have exactly one home.
    pub fn tags_for_resource(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        match tagged_resource(resource_arn)? {
            TaggedResource::Product(product_id) => Some(&self.products.get(product_id)?.tags),
            TaggedResource::ProductPage(product_id, page_id) => {
                Some(&self.products.get(product_id)?.pages.get(page_id)?.tags)
            }
            TaggedResource::SharingPolicy(product_id) => Some(
                &self
                    .products
                    .get(product_id)?
                    .sharing_policy
                    .as_ref()?
                    .tags,
            ),
        }
    }

    /// The same tag set, for a `TagResource` or `UntagResource` write: the tags are
    /// written onto the resource's own record, so every read of that resource reports
    /// them.
    pub fn tags_for_resource_mut(
        &mut self,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        match tagged_resource(resource_arn)? {
            TaggedResource::Product(product_id) => {
                Some(&mut self.products.get_mut(product_id)?.tags)
            }
            TaggedResource::ProductPage(product_id, page_id) => Some(
                &mut self
                    .products
                    .get_mut(product_id)?
                    .pages
                    .get_mut(page_id)?
                    .tags,
            ),
            TaggedResource::SharingPolicy(product_id) => Some(
                &mut self
                    .products
                    .get_mut(product_id)?
                    .sharing_policy
                    .as_mut()?
                    .tags,
            ),
        }
    }
}
