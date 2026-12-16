// SPDX-License-Identifier: CC0-1.0

//! The PRINCIPAL OFFERS this catalog holds: the third kind of purchase option, its terms, and
//! the projections the reads of it are served from.
//!
//! A principal offer is an offer made to the CALLING PRINCIPAL rather than against one
//! product: `GetPrincipalOffer` "[p]rovides details about a principal offer, such as the
//! seller of record, availability dates, and badges"
//! (`smithy_query(query="doc",shape="GetPrincipalOffer")`), `PurchaseOptionType` names
//! `PRINCIPAL_OFFER` beside `OFFER` and `OFFERSET`, and
//! `PurchaseOptionSummary$associatedEntities` states that "[f]or `PRINCIPAL_OFFER` purchase
//! options, this list is empty" — so such an offer names no product, offer or offer set in the
//! purchase-option surface at all.
//!
//! What it DOES carry is terms: `PrincipalOfferTerm` is "[a] term attached to a principal
//! offer", one of a discount pricing term, a validity term or a legal term, which
//! `GetPrincipalOfferTerms` pages over. The discount term names the products its percentages
//! apply to, read off the stored product records so a discount can never name a product this
//! catalog does not hold.

use super::*;

/// A principal offer in the seeded catalog.
///
/// Every member the two principal-offer reads report comes from here or is derived from it
/// (the badges, the availability status), so the detail read, the terms read and
/// `ListPurchaseOptions` cannot disagree about one offer.
#[derive(Debug, Clone, Default)]
pub struct PrincipalOffer {
    pub principal_offer_id: String,
    /// The offer's display name in the default locale, and `None` for an offer the seller
    /// named none for (`GetPrincipalOfferOutput$principalOfferName` is optional).
    pub principal_offer_name: Option<String>,
    /// The display name in each locale the catalog has a translation for.
    pub name_translations: BTreeMap<String, String>,
    pub available_from_time: Option<i64>,
    /// "The date and time until which you can accept the principal offer. This value is null
    /// for principal offers that never expire."
    pub expiration_time: Option<i64>,
    pub seller_of_record: SellerInformation,
    /// "An encoded string that you pass when you accept the terms and create an agreement."
    pub agreement_proposal_id: String,
    /// The scope this offer is visible in, which is what its `PRIVATE_PRICING` badge
    /// restates — the same member an offer and an offer set of this catalog carry.
    pub visibility_scope: String,
}

impl PrincipalOffer {
    /// The locale this offer's text is returned in: the preferred one when the catalog has a
    /// translation of the offer name, the default locale otherwise.
    pub fn content_locale(&self, preferred: &'static str) -> &'static str {
        if preferred == DEFAULT_LOCALE || self.name_translations.contains_key(preferred) {
            preferred
        } else {
            DEFAULT_LOCALE
        }
    }

    /// The offer name in `locale`, falling back to the default-locale name.
    pub fn name(&self, locale: &str) -> Option<String> {
        self.name_translations
            .get(locale)
            .cloned()
            .or_else(|| self.principal_offer_name.clone())
    }
}

impl ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    /// The badges a principal offer reports, derived from its own record exactly as an
    /// offer's are.
    ///
    /// `GetPrincipalOfferOutput$badges` is "[b]adges indicating special attributes of the
    /// principal offer, such as private pricing", and only two of the modelled badge types
    /// restate something a principal offer's record says: `PRIVATE_PRICING` its visibility
    /// scope and `FUTURE_DATED` an availability date still ahead of `now_secs`. The other
    /// three restate members a principal offer has none of — it replaces and amends no
    /// agreement, and `PrincipalOfferTerm` models no renewal term — so none of them is ever
    /// claimed.
    pub fn principal_offer_badges(
        &self,
        offer: &PrincipalOffer,
        now_secs: i64,
    ) -> Vec<PurchaseOptionBadge> {
        purchase_option_badges(
            offer.visibility_scope == VISIBILITY_PRIVATE,
            future_dated(offer.available_from_time, now_secs),
            false,
            false,
            false,
        )
    }

    /// Every principal offer as a row of `ListPurchaseOptions`.
    ///
    /// `associatedEntities` is EMPTY and the row is indexed under no product, because the
    /// model states both: a principal offer is not an offer of one product, so neither the
    /// list nor a `PRODUCT_ID` filter has a product of it to name.
    pub(super) fn principal_offer_entries(
        &self,
        now_secs: i64,
        preferred: &'static str,
    ) -> Vec<PurchaseOptionEntry> {
        self.principal_offers
            .values()
            .map(|offer| PurchaseOptionEntry {
                summary: PurchaseOptionSummary {
                    purchase_option_id: offer.principal_offer_id.clone(),
                    catalog: self.catalog.clone(),
                    purchase_option_type: "PRINCIPAL_OFFER".to_string(),
                    purchase_option_name: offer.name(offer.content_locale(preferred)),
                    available_from_time: offer.available_from_time.map(datetime),
                    expiration_time: offer.expiration_time.map(datetime),
                    seller_of_record: offer.seller_of_record.clone(),
                    badges: Some(self.principal_offer_badges(offer, now_secs)),
                    associated_entities: Vec::new(),
                },
                product_ids: Vec::new(),
                seller_profile_id: offer.seller_of_record.seller_profile_id.clone(),
                visibility_scope: offer.visibility_scope.clone(),
                availability_status: availability_status(offer.expiration_time, now_secs)
                    .to_string(),
            })
            .collect()
    }
}

/// Each principal-offer term as it is ANNOUNCED on `endpoint_base`: the document of a legal
/// term is read at the address this emulator serves it at, exactly as an offer term's is.
/// Every other term carries no address at all and is unchanged.
#[must_use]
pub fn announced_principal_offer_terms(
    terms: &[PrincipalOfferTerm],
    endpoint_base: &str,
) -> Vec<PrincipalOfferTerm> {
    terms
        .iter()
        .map(|term| match term {
            PrincipalOfferTerm::legalTerm(legal) => PrincipalOfferTerm::legalTerm(LegalTerm {
                documents: legal
                    .documents
                    .iter()
                    .map(|document| DocumentItem {
                        url: announced_page(&document.url, endpoint_base),
                        ..document.clone()
                    })
                    .collect(),
                ..legal.clone()
            }),
            other => other.clone(),
        })
        .collect()
}

/// The validity term of a principal offer: the duration or date range of the agreement it
/// would create.
fn principal_validity_term(id: &str, duration: &str, start: i64, end: i64) -> PrincipalOfferTerm {
    PrincipalOfferTerm::validityTerm(ValidityTerm {
        id: id.to_string(),
        r#type: "ValidityTerm".to_string(),
        agreement_duration: Some(duration.to_string()),
        agreement_start_date: Some(datetime(start)),
        agreement_end_date: Some(datetime(end)),
    })
}

/// The legal term of a principal offer, whose `documents` name the agreement document the
/// buyer reads before it accepts: a page this emulator serves for that term
/// ([`catalog_pages`]), stored as that page's path so the read that reports it announces the
/// answering request's own authority.
fn principal_legal_term(id: &str, document_type: &str) -> PrincipalOfferTerm {
    PrincipalOfferTerm::legalTerm(LegalTerm {
        id: id.to_string(),
        r#type: "LegalTerm".to_string(),
        documents: vec![DocumentItem {
            r#type: document_type.to_string(),
            url: catalog_page_path(
                CatalogPageKind::AgreementDocument,
                &format!("{id}/{document_type}"),
            ),
            version: Some("1".to_string()),
        }],
    })
}

/// A discount pricing term: "per-product, per-dimension discount percentages"
/// (`PrincipalOfferTerm$discountPricingTerm`).
///
/// The products the rule applies to are read off the stored product records, so a rule can
/// neither name a product this catalog does not hold nor display one under a name that
/// disagrees with the product read. `price_protection` is a value of the model's
/// `PriceProtection` enum (`Enabled` or `Disabled`).
fn discount_pricing_term(
    state: &ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState,
    id: &str,
    product_ids: &[&str],
    dimension_discounts: &[(&str, &str, &str)],
    price_protection: &str,
) -> PrincipalOfferTerm {
    PrincipalOfferTerm::discountPricingTerm(DiscountPricingTerm {
        id: id.to_string(),
        r#type: "DiscountPricingTerm".to_string(),
        discounts: vec![DiscountRule {
            applies_to: DiscountAppliesTo {
                products: product_ids
                    .iter()
                    .filter_map(|product_id| state.products.get(*product_id))
                    .map(|product| DiscountProduct {
                        id: product.product_id.clone(),
                        product_name: product.text.text(DEFAULT_LOCALE).name.clone(),
                    })
                    .collect(),
            },
            dimension_discounts: dimension_discounts
                .iter()
                .map(
                    |(dimension_key, display_name, percentage)| DimensionDiscount {
                        dimension_key: (*dimension_key).to_string(),
                        display_name: (*display_name).to_string(),
                        discount_percentage: (*percentage).to_string(),
                    },
                )
                .collect(),
            price_protection: price_protection.to_string(),
        }],
    })
}

/// Seed the principal offers this catalog publishes, once its products exist: a discount
/// offer a buyer can accept now, and one that is not yet available.
///
/// Both are PRIVATE, which is what a principal offer is — an offer made to one principal
/// rather than published to the catalog — so both carry the `PRIVATE_PRICING` badge, and the
/// second carries `FUTURE_DATED` as well while its availability date is still ahead.
pub(super) fn seed_principal_offers(
    state: &mut ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState,
    now: i64,
) {
    let year_ago = now - 365 * DAY;
    let next_year = now + 365 * DAY;
    let next_month = now + 30 * DAY;

    // Zephyr Labs sells both machine-learning products of this catalog, so its principal
    // offer discounts both: a rule applies to the products of the seller that made it.
    let zephyr = seller("sp-zephyr", "Zephyr Labs");
    state.principal_offers.insert(
        "po-0001-zephyr-enterprise".to_string(),
        PrincipalOffer {
            principal_offer_id: "po-0001-zephyr-enterprise".to_string(),
            principal_offer_name: Some("Zephyr Labs enterprise discount".to_string()),
            name_translations: BTreeMap::from([(
                "fr".to_string(),
                "Remise entreprise Zephyr Labs".to_string(),
            )]),
            available_from_time: Some(year_ago),
            expiration_time: Some(next_year),
            seller_of_record: zephyr,
            agreement_proposal_id: agreement_proposal_id(101, "zephyr-enterprise"),
            visibility_scope: VISIBILITY_PRIVATE.to_string(),
        },
    );
    let zephyr_terms = vec![
        discount_pricing_term(
            state,
            "pt-0001-discount",
            &["p-0004-mlkit-vision", "p-0005-mlkit-nlp"],
            // The dimension the products' own usage-based offer meters, discounted by this
            // offer: a discount names a billing dimension the catalog really prices.
            &[("Inference", "Inference request", "15")],
            "Enabled",
        ),
        principal_validity_term("pt-0001-validity", "P365D", year_ago, next_year),
        principal_legal_term("pt-0001-legal", "EnterpriseEula"),
    ];
    state
        .principal_offer_terms
        .insert("po-0001-zephyr-enterprise".to_string(), zephyr_terms);

    let acme = seller("sp-acme", "Acme Software");
    state.principal_offers.insert(
        "po-0002-acme-preview".to_string(),
        PrincipalOffer {
            principal_offer_id: "po-0002-acme-preview".to_string(),
            // An offer the seller named none for: the member is optional, so the read
            // reports no name rather than an invented one.
            principal_offer_name: None,
            name_translations: BTreeMap::new(),
            available_from_time: Some(next_month),
            // "This value is null for principal offers that never expire."
            expiration_time: None,
            seller_of_record: acme,
            agreement_proposal_id: agreement_proposal_id(102, "acme-preview"),
            visibility_scope: VISIBILITY_PRIVATE.to_string(),
        },
    );
    let acme_terms = vec![discount_pricing_term(
        state,
        "pt-0002-discount",
        &["p-0001-analytics-core"],
        &[("ActiveUser", "Active user", "10")],
        "Disabled",
    )];
    state
        .principal_offer_terms
        .insert("po-0002-acme-preview".to_string(), acme_terms);
}
