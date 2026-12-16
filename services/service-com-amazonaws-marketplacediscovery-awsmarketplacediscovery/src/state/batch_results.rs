// SPDX-License-Identifier: CC0-1.0

//! The ONE projection of an offer record and of a product record, and the per-entry failure a
//! batch read reports.
//!
//! `GetOfferResult` "has the same fields as the `GetOffer` output" and `GetProductResult`
//! "has the same fields as the `GetProduct` output"
//! (`smithy_query(query="shape",shape="GetOfferResult,GetProductResult")`), so a batch read
//! and the single read of the same record answer with the same values. Both are computed here,
//! once, and the single reads build their own output shapes from this result — a record
//! cannot be reported one way by `GetOffer` and another by `BatchGetOffer`.
//!
//! A batch read answers per ENTRY rather than per call: `BatchGetError` is "[a] failure for
//! one ID requested in a batch operation", matched to its entry by `identifier`, and its
//! `code` is one of `RESOURCE_NOT_FOUND` or `INTERNAL_SERVICE_ERROR` (`BatchGetErrorCode`) —
//! so an id the catalog does not hold is one error in the response rather than a failure of
//! the whole request.

use super::*;

/// The `BatchGetErrorCode` for an id the catalog holds no record for: "The requested resource
/// was not found. Don't retry the request for this ID."
const BATCH_GET_ERROR_RESOURCE_NOT_FOUND: &str = "RESOURCE_NOT_FOUND";

/// The failure a batch read reports for `identifier`, an id the catalog holds no record for.
///
/// `message` is "[a] human-readable description of the failure", worded by the one writer of
/// this service's not-found sentence ([`not_found_message`]), so the batch read and the single
/// read say the same thing about the same missing record. `id_member` is the input member the
/// lookup was made by (`"offerId"`, `"productId"`).
#[must_use]
pub fn batch_get_not_found(identifier: &str, id_member: &str) -> BatchGetError {
    BatchGetError {
        identifier: identifier.to_string(),
        code: BATCH_GET_ERROR_RESOURCE_NOT_FOUND.to_string(),
        message: not_found_message(id_member),
    }
}

/// Refuse a batch whose entries name one record more than once, naming the repeated id.
///
/// "Offer IDs must be unique within a request" / "Product IDs must be unique within a
/// request" (`BatchGetOfferInput$requests`, `BatchGetProductInput$requests`). The model's
/// `@uniqueItems` bounds the ENTRIES, which differ when two of them name one record in two
/// locales, so the rule about the IDS is enforced here — as a property of the REQUEST, before
/// any record is looked up, because one response cannot report one id twice ("[e]ach requested
/// ID appears either in the result list or in errors, never both").
///
/// `id_member` is the entry member that names a record, so both batch surfaces state the one
/// sentence with their own member's name in it. `Err` is the refusal message, which each
/// operation lifts into its own 400 channel.
pub fn reject_repeated_batch_identifiers<'a>(
    identifiers: impl IntoIterator<Item = &'a str>,
    id_member: &str,
) -> Result<(), String> {
    let mut named: Vec<&str> = Vec::new();
    for identifier in identifiers {
        if named.contains(&identifier) {
            return Err(format!(
                "requests: {id_member} must be unique within a request, got '{identifier}' \
                 more than once"
            ));
        }
        named.push(identifier);
    }
    Ok(())
}

impl ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    /// Everything a read of `offer` reports, in the locale `preferred` resolves to, with every
    /// address this emulator serves announced on `endpoint_base`.
    pub fn offer_result(
        &self,
        offer: &Offer,
        preferred: &'static str,
        endpoint_base: &str,
        now_secs: i64,
    ) -> GetOfferResult {
        let locale = offer.content_locale(preferred);

        // One entity per product the offer covers, each carrying the offer set the offer
        // belongs to when it belongs to one.
        let offer_set = offer
            .offer_set_id
            .as_deref()
            .and_then(|id| self.offer_set_information(id));
        let associated_entities: Vec<OfferAssociatedEntity> = offer
            .product_ids
            .iter()
            .filter_map(|id| self.product_information(id, preferred))
            .map(|product| OfferAssociatedEntity {
                product,
                offer_set: offer_set.clone(),
            })
            .collect();

        GetOfferResult {
            locale: Some(locale.to_string()),
            offer_id: offer.offer_id.clone(),
            catalog: self.catalog.clone(),
            offer_name: offer.name(locale),
            expiration_time: offer.expiration_time.map(datetime),
            available_from_time: offer.available_from_time.map(datetime),
            seller_of_record: offer.seller_of_record.clone(),
            associated_entities,
            agreement_proposal_id: offer.agreement_proposal_id.clone(),
            replacement_agreement_id: offer.replacement_agreement_id.clone(),
            amendment_agreement_id: offer.amendment_agreement_id.clone(),
            pricing_model: offer.pricing_model.clone(),
            // Each badge restates an attribute the stored offer already has, so the detail
            // read and `ListPurchaseOptions` report the same badges for the same offer.
            badges: self.offer_badges(offer, now_secs),
            // The compliance documents this offer's SELLER OF RECORD publishes, each at the
            // address this emulator serves that document at, announced on the address this
            // request arrived on ([`catalog_pages`]). An offer whose seller publishes none
            // carries no map at all.
            seller_compliance_documents: announced_compliance_documents(
                &offer.seller_compliance_documents,
                endpoint_base,
            ),
        }
    }

    /// Everything a read of `product` reports, in the locale `preferred` resolves to, with
    /// every address this emulator serves announced on `endpoint_base`.
    pub fn product_result(
        &self,
        product: &Product,
        preferred: &'static str,
        endpoint_base: &str,
        now_secs: i64,
    ) -> GetProductResult {
        let locale = product.text.content_locale(preferred);
        let text = product.text.text(locale);

        GetProductResult {
            locale: Some(locale.to_string()),
            product_id: product.product_id.clone(),
            catalog: self.catalog.clone(),
            product_name: text.name.clone(),
            manufacturer: product.manufacturer.clone(),
            // Derived from the product's fulfillment options, the single record of how it is
            // delivered, so the deployment it reports cannot contradict them.
            deployed_on_aws: product.deployed_on_aws().to_string(),
            short_description: text.short_description.clone(),
            long_description: text.long_description.clone(),
            logo_thumbnail_url: product.logo.announced(endpoint_base),
            // Derived from the product's fulfillment options, the single record of how it is
            // fulfilled, so this list and `ListFulfillmentOptions` cannot disagree.
            fulfillment_option_summaries: product.fulfillment_option_summaries(),
            categories: product.categories.clone(),
            highlights: product.highlights.clone(),
            promotional_media: announced_promotional_media(&product.promotional_media, endpoint_base),
            resources: announced_resources(&product.resources, endpoint_base),
            seller_engagements: announced_engagements(&product.seller_engagements, endpoint_base),
            // The listing whose `associatedEntities` name this product: stored on the product
            // as the back-pointer to it, so the two directions cannot disagree.
            listing_id: product.listing_id.clone(),
            // Derived from the offers that cover this product, the single record of how it is
            // bought, so a purchase condition it reports cannot contradict the purchase
            // options `ListPurchaseOptions` reports for the same offers.
            purchase_indicators: self.product_purchase_indicators(&product.product_id, now_secs),
        }
    }
}
