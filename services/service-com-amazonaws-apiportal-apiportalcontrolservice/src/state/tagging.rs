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

impl ComAmazonawsApiportalApiportalcontrolserviceState {
    /// The tag set persisted on the resource `resource_arn` names, or `None` when this
    /// store holds no resource under that ARN.
    ///
    /// The READ counterpart of [`Self::product_by_arn_mut`] and
    /// [`Self::product_page_by_arn_mut`], resolving the same ARNs the tag writes
    /// resolve: a product and one of its pages are the resources this store holds, and
    /// each keeps its tags on its own record — the record `GetProduct` and
    /// `GetProductPage` report them from — so one resource's tags have exactly one
    /// home. Every other API Portal resource is minted by an operation that is still
    /// scaffolded, so there is no record of one to carry tags and such an ARN resolves
    /// to nothing.
    pub fn tags_for_resource(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        if let Some(product) = self.product_by_arn(resource_arn) {
            return Some(&product.tags);
        }
        self.product_page_by_arn(resource_arn)
            .map(|page| &page.tags)
    }

    /// The product a `ProductArn` names, for a reader of that product's own record —
    /// through the same reading of a product ARN [`Self::product_by_arn_mut`] writes
    /// through.
    fn product_by_arn(&self, arn: &str) -> Option<&super::Product> {
        self.products.get(super::parse_product_arn(arn)?)
    }

    /// The product page a `ProductPageArn` names, resolved the same way:
    /// [`super::parse_product_page_arn`], as [`Self::product_page_by_arn_mut`] does.
    fn product_page_by_arn(&self, arn: &str) -> Option<&super::ProductPage> {
        let (product_id, page_id) = super::parse_product_page_arn(arn)?;
        self.products.get(product_id)?.pages.get(page_id)
    }
}
