// SPDX-License-Identifier: CC0-1.0

//! The terms only a principal purchase agreement holds, the document that
//! publishes them, and the `agreementType` a quote asking for them is for.
//!
//! `AcceptedTerm$discountPricingTerm` is "the percentage discounts that a
//! `PrincipalPurchaseAgreement` applies to the buyer's base-offer prices for the
//! covered products and dimensions", and `DiscountPricingTerm` itself is "the
//! discounts of a `PrincipalPurchaseAgreement`" — so a term of that kind names
//! the type of agreement that holds it, and nothing else in the model does.
//! What follows for such an agreement is stated member by member:
//!
//! * `ProposalSummary$principalOfferId` is "the unique identifier of the
//!   principal offer that the agreement comes from … present only for a
//!   `PrincipalPurchaseAgreement`", while `offerId` and `offerSetId` are
//!   "present only for a `PurchaseAgreement`";
//! * `ProposalSummary$resources` "is empty for a `PrincipalPurchaseAgreement`,
//!   which covers no resources", so its acceptance provisions no entitlement
//!   either — an entitlement is granted per resource the agreement covers;
//! * `ChargeSummary` "is applicable only when a request is created for a
//!   `PurchaseAgreement`", so such a quote reports none.
//!
//! SOURCE of the percentages and the amount below: the emulator's OWN document,
//! on exactly the same footing as [`RATE_CARD`] and [`OFFER_DOCUMENT`] and for
//! the same reason — the discounts and the commitment of a principal offer
//! belong to the agreement proposal, which is a resource of a different AWS
//! Marketplace API and is in neither this service's model nor its state, so
//! there is nothing to read a proposer's document from and nothing to compute
//! one from either.

use super::*;

/// The term kind `DiscountPricingTerm` is published and reported under, as the
/// term's own `type` member spells it.
pub const DISCOUNT_PRICING_TERM: &str = "DiscountPricingTerm";

/// The term kind `CommitmentTerm` is published and reported under.
///
/// Unlike [`DISCOUNT_PRICING_TERM`] it names no type of agreement: the model
/// documents it as "the total pre-tax amount that the acceptor commits to spend
/// over the duration of the agreement" without tying it to one kind of
/// agreement, so it is a term either kind can hold.
pub const COMMITMENT_TERM: &str = "CommitmentTerm";

/// `DiscountRule$priceProtection`'s value for a rule the offer protects the
/// price under (`PriceProtection` is an enum of `Enabled` and `Disabled`,
/// `smithy_query(query="shape", shape="PriceProtection")`).
///
/// The offer this emulator publishes protects the price: "the base-offer price
/// at acceptance becomes the maximum price for every dimension that the base
/// offer prices at acceptance".
const PRICE_PROTECTION: &str = "Enabled";

/// The percentage this offer's discount rule takes off each product dimension it
/// covers, as `(dimensionKey, discountPercentage)`.
///
/// Data on the same footing as [`RATE_CARD`], and keyed by the same dimensions
/// that card prices, since a discount is "the discount percentage for each
/// dimension that the rule covers" of a price the card states.
/// `DiscountPercentage` is "the discount percentage, from `0` to `100` with up
/// to two decimal places (for example, `30.00`)" and is spelled that way here.
///
/// It is deliberately a SLICE of the card: a dimension these rows do not cover
/// is the case `DiscountPricingTerm` states as "if no rule covers a dimension,
/// its price isn't discounted".
pub const PUBLISHED_DISCOUNTS: &[(&str, &str)] = &[
    ("Users", "30.00"),
    ("Admins", "25.50"),
    ("Hosts", "10.00"),
    ("Nodes", "15.00"),
    ("Storage", "5.25"),
];

/// The total pre-tax amount the commitment term of this offer commits the
/// acceptor to spend, in minor units of [`CURRENCY_CODE`].
///
/// Data on the same footing as [`TERM_PRICE_LIST`]: `CommitmentTerm$totalAmount`
/// is "the total amount committed for the duration of the agreement, before tax,
/// in the currency given by `currencyCode`", which the proposal's term document
/// states rather than this service computing it.
pub const COMMITMENT_AMOUNT: u64 = 50_000_000;

/// Whether a term of `kind` is one only a principal purchase agreement holds.
///
/// Exactly one kind is: a discount term is "the discounts of a
/// `PrincipalPurchaseAgreement`". A commitment term is not — see
/// [`COMMITMENT_TERM`].
pub fn principal_only_term_kind(kind: &str) -> bool {
    kind == DISCOUNT_PRICING_TERM
}

/// The `agreementType` of the agreement a quote asking for `requested` is for.
///
/// The ONE place that decides it, so the type a request reports, the type the
/// agreement its acceptance mints carries, and which members their proposal
/// summaries report are one decision rather than several. A quote asking for a
/// term only a principal purchase agreement holds
/// ([`principal_only_term_kind`]) is a quote for one; every other quote is for
/// the purchase of the proposal's products, which is [`AGREEMENT_TYPE`].
///
/// An amendment "modifies an existing agreement" rather than starting one, so a
/// quote with that intent is for the type the agreement it acts upon already
/// carries.
pub fn agreement_type_of(
    requested: &[RequestedTerm],
    source: Option<&Agreement>,
    intent: &str,
) -> String {
    if let Some(amended) = source.filter(|_| intent == INTENT_AMEND) {
        return amended.agreement_type.clone();
    }
    if requested
        .iter()
        .any(|term| principal_only_term_kind(term_kind(term, source)))
    {
        AGREEMENT_TYPE_PRINCIPAL_PURCHASE.to_string()
    } else {
        AGREEMENT_TYPE.to_string()
    }
}

/// The products this offer's discount rule applies to, as
/// `DiscountAppliesTo$products` reports them: the products the offer is for
/// ([`OFFER_RESOURCES`]), since "the discount applies to the price of the offer
/// that the buyer buys each product through (the base offer)".
fn published_discount_products() -> Vec<DiscountProduct> {
    OFFER_RESOURCES
        .iter()
        .map(|(id, _, _)| DiscountProduct {
            id: Some((*id).to_string()),
        })
        .collect()
}

/// The discount rules the offer this emulator publishes proposes, as
/// `DiscountPricingTerm$discounts` reports them.
///
/// ONE rule, covering every product the offer is for and every dimension
/// [`PUBLISHED_DISCOUNTS`] publishes a percentage for. A single rule per product
/// and dimension pair is what makes the published document unambiguous: "if more
/// than one rule covers the same product and dimension pair, the largest
/// discount percentage among them applies".
pub fn published_discount_rules() -> Vec<DiscountRule> {
    vec![DiscountRule {
        applies_to: DiscountAppliesTo {
            products: Some(published_discount_products()),
        },
        dimension_discounts: PUBLISHED_DISCOUNTS
            .iter()
            .map(|(dimension_key, percentage)| DimensionDiscount {
                dimension_key: Some((*dimension_key).to_string()),
                discount_percentage: Some((*percentage).to_string()),
            })
            .collect(),
        price_protection: PRICE_PROTECTION.to_string(),
    }]
}
