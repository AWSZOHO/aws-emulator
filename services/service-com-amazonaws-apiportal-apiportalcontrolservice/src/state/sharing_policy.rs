// SPDX-License-Identifier: CC0-1.0

//! The sharing policy of a product: the sub-resource `PutProductSharingPolicy` writes,
//! `GetProductSharingPolicy` reads and `DeleteProductSharingPolicy` removes.
//!
//! The policy "controls which other accounts can read the product"
//! (`smithy_query(query="doc", shape="PutProductSharingPolicy")`), and it is addressed
//! under the product that owns it (`/products/{productId}/sharingpolicy`), so the record
//! lives in that product's [`super::Product`]: deleting the product takes its policy with
//! it, and a product that was never given one holds none.

use std::collections::BTreeMap;
use std::collections::HashMap;

/// The `ResourceNotFoundException` message for a product that holds no sharing policy.
///
/// The whole sentence is fixed text: the sub-resource the request addressed is the one
/// thing missing, and the product it belongs to is named by the URI the caller already
/// wrote.
pub const SHARING_POLICY_NOT_FOUND_MESSAGE: &str = "Sharing policy does not exist";

/// The `BadRequestException` message for a `policyDocument` that is not a resource policy.
///
/// `BadRequestException` is documented as "The request is not valid. The message
/// identifies the field or value that failed validation."
/// (`smithy_query(query="shape", shape="BadRequestException")`), and this control plane
/// states that refusal as one fixed sentence naming the sub-resource the document was
/// submitted as, with no part of the document echoed into it.
pub const INVALID_POLICY_DOCUMENT_MESSAGE: &str = "Sharing policy is invalid";

/// The segment that names a product's sharing policy inside an API Portal ARN's
/// resource portion, the same one the operation URIs address it by
/// (`/products/{productId}/sharingpolicy`).
const SHARING_POLICY_SEGMENT: &str = "sharingpolicy";

/// The `productId` whose sharing policy `arn` names, or `None` when `arn` is not an API
/// Portal ARN of this account naming a sharing policy.
///
/// The policy is a sub-resource of its product, so its ARN is the product's with the
/// sub-resource appended — the form the ARN-addressed tagging surface resolves it by,
/// read here the one way the other resource ARNs of this service are read
/// ([`super::parse_product_arn`], [`super::parse_product_page_arn`]).
pub fn parse_sharing_policy_arn(arn: &str) -> Option<&str> {
    let resource = super::parse_apiportal_resource(arn)?;
    let (product_id, rest) = resource.strip_prefix("products/")?.split_once('/')?;
    (!product_id.is_empty() && rest == SHARING_POLICY_SEGMENT).then_some(product_id)
}

/// Refuse a `policyDocument` that is not a resource-based policy, naming what it failed
/// to be; `Ok(())` for one the IAM policy language admits.
///
/// `policyDocument` is "the sharing policy as a JSON resource policy document"
/// (`smithy_query(query="doc", shape="PutProductSharingPolicyRequest",
/// member="policyDocument")`), so the document has to be a document in the IAM JSON
/// policy language — the reading every service in this tree shares — and not merely text
/// that parses as JSON. Nothing about its SIZE is judged here: `PolicyDocument` carries
/// the modelled length bound, which the boundary validator enforces before the handler
/// runs.
pub fn validate_policy_document(policy_document: &str) -> Result<(), String> {
    match ::service_common::iam_policy::resource_policy_defect(policy_document) {
        Some(_) => Err(INVALID_POLICY_DOCUMENT_MESSAGE.to_string()),
        None => Ok(()),
    }
}

/// One product's sharing policy, as the store holds it.
#[derive(Debug, Clone, Default)]
pub struct SharingPolicy {
    /// The `PolicyDocument` the last put carried, kept as submitted: `policyDocument` is
    /// `@required` on the read, so whatever a read reports is what some put stored.
    pub policy_document: String,
    /// The tags this sub-resource carries. `GetProductSharingPolicy` reports them, so
    /// they belong to the policy rather than to the product that owns it.
    pub tags: BTreeMap<String, String>,
}

impl SharingPolicy {
    /// `tags`, or `None` when the policy carries none: `Tags` is `@length(min: 1, max:
    /// 50)`, so an empty map is not a value the shape admits.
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
