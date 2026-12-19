// SPDX-License-Identifier: CC0-1.0

//! The product page resource and the page references a product's `displayOrder`
//! carries.
//!
//! A product page is "free-form documentation" a product publishes
//! (`smithy_query(query="operation", operation="CreateProductPage")`), and a product's
//! navigation order points at those pages by ARN. `CreateProductPage` writes one record
//! here, `GetProductPage` reads it and `DeleteProductPage` removes it — and because a
//! navigation entry is a REFERENCE to one of these records, the same module owns the
//! forms those ARNs take and the parsing a reference has to go through to be resolved.

use std::collections::BTreeMap;
use std::collections::HashMap;

use crate::ops::types::DisplayContent;

/// The most product pages one product holds.
///
/// Documented twice in the model: `CreateProductPage` says "A product can have up to 40
/// pages", and `ProductPageArnList` (`smithy_query(query="shape",
/// shape="ProductPageArnList")`) carries `@length(max: 40)` with the note that "a
/// product has at most ... (40) pages".
pub const MAX_PAGES_PER_PRODUCT: usize = 40;

/// The `ResourceNotFoundException` message for a product page the store does not hold.
///
/// The whole sentence is fixed text, in the same form as the other resources of this
/// control plane: the resource's name, then `not found`.
pub const PRODUCT_PAGE_NOT_FOUND_MESSAGE: &str = "ProductPage not found";

/// The same sentence for a product API page, the other page resource a product's
/// navigation order references.
pub const PRODUCT_API_PAGE_NOT_FOUND_MESSAGE: &str = "ProductApiPage not found";

/// The same sentence for an ARN that names no resource kind this service holds.
pub const RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource not found";

/// The `productPageId` for the `sequence`-th product page this store minted.
///
/// `ProductPageId` is `@length(min: 10, max: 30)` with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="ProductPageId")`), which this form satisfies:
/// two lowercase letters and eight lowercase hex digits, ten characters in all. It is
/// drawn from a monotonic counter, so an id is unique for the life of the store.
pub fn product_page_id(sequence: u64) -> String {
    format!("pg{sequence:08x}")
}

/// The `productPageArn` of `product_page_id` under `product_id` in `region`.
///
/// `ProductPageArn`'s pattern is
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}/productpages/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape", shape="ProductPageArn")`), so the resource portion is
/// `products/<productId>/productpages/<productPageId>`.
pub fn product_page_arn(region: &str, product_id: &str, product_page_id: &str) -> String {
    ::engine::emulator_arn(
        "apiportal",
        region,
        &format!("products/{product_id}/productpages/{product_page_id}"),
    )
}

/// The `(productId, pageId)` a `ProductPageArn` names, or `None` when `arn` is not of
/// that form.
pub fn parse_product_page_arn(arn: &str) -> Option<(&str, &str)> {
    parse_page_arn(arn, "productpages")
}

/// The `(productId, pageId)` a `ProductApiPageArn` names, or `None` when `arn` is not
/// of that form.
///
/// `ProductApiPageArn` differs from `ProductPageArn` in exactly one segment —
/// `apipages` rather than `productpages` (`smithy_query(query="shape",
/// shape="ProductApiPageArn")`).
pub fn parse_product_api_page_arn(arn: &str) -> Option<(&str, &str)> {
    parse_page_arn(arn, "apipages")
}

/// The `(productId, pageId)` an `arn:...:products/<productId>/<collection>/<pageId>`
/// ARN names, or `None` when `arn` is not an apiportal ARN of that collection.
///
/// Only the structure both page ARN patterns share is checked here; the member-level
/// `@pattern` is enforced at the boundary, before a handler sees the request.
fn parse_page_arn<'a>(arn: &'a str, collection: &str) -> Option<(&'a str, &'a str)> {
    let resource = parse_apiportal_resource(arn)?;
    let (product_id, rest) = resource.strip_prefix("products/")?.split_once('/')?;
    let page_id = rest.strip_prefix(collection)?.strip_prefix('/')?;
    if product_id.is_empty() || page_id.is_empty() || page_id.contains('/') {
        return None;
    }
    Some((product_id, page_id))
}

/// The resource portion of an apiportal ARN of the account this emulator presents, or
/// `None` for any other ARN.
pub fn parse_apiportal_resource(arn: &str) -> Option<&str> {
    let mut segments = arn.splitn(6, ':');
    let prefix = segments.next()?;
    let partition = segments.next()?;
    let service = segments.next()?;
    let _region = segments.next()?;
    let account = segments.next()?;
    let resource = segments.next()?;
    if prefix != "arn" || !partition.starts_with("aws") || service != "apiportal" {
        return None;
    }
    if !account.is_empty() && !super::is_emulator_account(account) {
        return None;
    }
    Some(resource)
}

/// One product page, as the store holds it.
#[derive(Debug, Clone)]
pub struct ProductPage {
    pub product_page_id: String,
    pub product_page_arn: String,
    /// `DisplayContent`: "the title and body of the page", both `@required`.
    pub title: String,
    pub body: String,
    pub updated_at_millis: i64,
    pub tags: BTreeMap<String, String>,
}

impl ProductPage {
    /// A page as `CreateProductPage` mints it.
    pub fn new(
        product_page_id: String,
        product_page_arn: String,
        display_content: DisplayContent,
        tags: BTreeMap<String, String>,
        now_millis: i64,
    ) -> Self {
        Self {
            product_page_id,
            product_page_arn,
            title: display_content.title,
            body: display_content.body,
            updated_at_millis: now_millis,
            tags,
        }
    }

    /// `displayContent`, as a response reports it.
    pub fn display_content(&self) -> DisplayContent {
        DisplayContent {
            title: self.title.clone(),
            body: self.body.clone(),
        }
    }

    /// `updatedAt`, in the modelled timestamp shape.
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.updated_at_millis)
    }

    /// `tags`, or `None` when the page carries none: `Tags` is
    /// `@length(min: 1, max: 50)`, so an empty map is not a value the shape admits.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        if self.tags.is_empty() {
            return None;
        }
        Some(
            self.tags
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minted page ARN parses back to the product and page it was minted for, and an
    /// ARN of the other page collection — or of another service — does not resolve as
    /// one.
    #[test]
    fn a_page_arn_parses_back_to_the_page_it_names() {
        let arn = product_page_arn("us-west-2", "p000000001", "pg00000001");
        assert_eq!(
            parse_product_page_arn(&arn),
            Some(("p000000001", "pg00000001")),
            "case {arn:?}: a minted ProductPageArn must parse back to its page"
        );
        assert_eq!(
            parse_product_api_page_arn(&arn),
            None,
            "case {arn:?}: a ProductPageArn is not a ProductApiPageArn"
        );

        for arn in [
            "arn:aws:apigateway:us-west-2:000000000000:products/p000000001/productpages/pg00000001",
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001",
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/productpages/",
            "not-an-arn",
        ] {
            assert_eq!(
                parse_product_page_arn(arn),
                None,
                "case {arn:?}: expected no ProductPage reference, got one"
            );
        }
    }
}
