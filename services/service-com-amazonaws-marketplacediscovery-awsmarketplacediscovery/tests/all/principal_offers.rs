// SPDX-License-Identifier: CC0-1.0

//! The PRINCIPAL OFFERS this catalog holds: the third kind of purchase option, read on its
//! own and paged for its terms.
//!
//! THE RULE UNDER TEST, over the class rather than over one record: a principal offer is a
//! purchase option of type `PRINCIPAL_OFFER` (`PurchaseOptionType`) that names no product,
//! offer or offer set (`PurchaseOptionSummary$associatedEntities`: "[f]or `PRINCIPAL_OFFER`
//! purchase options, this list is empty"), and the detail read of it reports the SAME stored
//! record the purchase-option listing reports — its catalog, its name, its availability
//! dates, its seller of record and its badges — while `GetPrincipalOfferTerms` pages over the
//! terms attached to it, each element carrying exactly one of the term types
//! `PrincipalOfferTerm` declares. An identifier the catalog holds no principal offer for is
//! HTTP 404 `ResourceNotFoundException`, never an empty success.
//!
//! The rows are the principal offers the catalog itself reports, so nothing here is keyed to
//! an identifier written by hand: the suite asks `ListPurchaseOptions` which ones exist and
//! then drives every read from that answer. Every request goes through the
//! `MultiServiceRouter`, so the protocol, the routing table and the framework's input walk
//! are exercised end to end.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::ops::types::{
    PURCHASE_OPTION_BADGE_TYPE_VALUES, TERM_TYPE_VALUES,
};

use crate::catalog_drilldown::{array, call, ok, router, text};

/// The union members `PrincipalOfferTerm` declares, each the lower-camel name of the term
/// type it carries.
///
/// Source: `smithy_query(query="shape",shape="PrincipalOfferTerm")` — a discount pricing
/// term, a validity term and a legal term. Each is also a value of the model's `TermType`
/// enum, which `every_term_member_is_a_modelled_term_type` below checks against
/// `TERM_TYPE_VALUES`, so this table cannot silently fall behind the model.
const TERM_MEMBERS: [(&str, &str); 3] = [
    ("discountPricingTerm", "DiscountPricingTerm"),
    ("validityTerm", "ValidityTerm"),
    ("legalTerm", "LegalTerm"),
];

/// The locales the reads are driven in: the default locale, one the catalog translates a
/// principal offer's name into, and one it does not.
const LOCALES: [Option<&str>; 4] = [None, Some("en-US"), Some("fr"), Some("ja")];

/// Every purchase-option row of type `PRINCIPAL_OFFER`, paged to exhaustion, so the rows this
/// suite drives come from the service rather than from a hand-written list.
async fn principal_offer_rows(router: &MultiServiceRouter) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut input = json!({
            "maxResults": 100,
            "filters": [
                { "filterType": "PURCHASE_OPTION_TYPE", "filterValues": ["PRINCIPAL_OFFER"] },
            ],
        });
        if let Some(token) = &token {
            input["nextToken"] = json!(token);
        }
        let body = ok(router, "listPurchaseOptions", &input).await;
        rows.extend(array(&body, "purchaseOptions"));
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
        assert!(
            rows.len() < 10_000,
            "case listPurchaseOptions: paging must terminate, collected {}",
            rows.len()
        );
    }
    assert!(
        !rows.is_empty(),
        "case setup: the catalog must hold principal offers, or this suite asserts nothing"
    );
    rows
}

/// The badge types a row reports, as a set.
fn badge_types(row: &Value) -> BTreeSet<String> {
    array(row, "badges")
        .iter()
        .map(|badge| text(badge, "badgeType"))
        .collect()
}

/// Every term of one principal offer, paged at `max_results`.
async fn terms_at(
    router: &MultiServiceRouter,
    principal_offer_id: &str,
    locale: Option<&str>,
    max_results: u64,
) -> Vec<Value> {
    let mut terms: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut input = json!({
            "principalOfferId": principal_offer_id,
            "maxResults": max_results,
        });
        if let Some(locale) = locale {
            input["locale"] = json!(locale);
        }
        if let Some(token) = &token {
            input["nextToken"] = json!(token);
        }
        let body = ok(router, "getPrincipalOfferTerms", &input).await;
        let page = array(&body, "terms");
        assert!(
            page.len() <= usize::try_from(max_results).unwrap_or(usize::MAX),
            "case {principal_offer_id} maxResults={max_results}: a page carries at most \
             maxResults terms, got {page:?}"
        );
        terms.extend(page);
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
        assert!(
            terms.len() < 1_000,
            "case {principal_offer_id} maxResults={max_results}: paging must terminate, \
             collected {}",
            terms.len()
        );
    }
    terms
}

/// RULE: the detail read of a principal offer restates the record the purchase-option listing
/// reports for the same identifier — in every locale, and whether or not the record carries a
/// name, an expiration or a translation.
#[tokio::test]
async fn a_principal_offer_detail_read_restates_the_purchase_option_row() {
    let router = router();
    for row in principal_offer_rows(&router).await {
        let principal_offer_id = text(&row, "purchaseOptionId");
        assert!(
            array(&row, "associatedEntities").is_empty(),
            "case {principal_offer_id}: a PRINCIPAL_OFFER row names no associated entity, got \
             {row}"
        );

        for locale in LOCALES {
            let case = format!("{principal_offer_id} locale={locale:?}");
            let mut input = json!({ "principalOfferId": principal_offer_id.clone() });
            if let Some(locale) = locale {
                input["locale"] = json!(locale);
            }
            let detail = ok(&router, "getPrincipalOffer", &input).await;

            assert_eq!(
                text(&detail, "principalOfferId"),
                principal_offer_id,
                "case {case}: the read echoes the identifier it was asked for, got {detail}"
            );
            assert_eq!(
                text(&detail, "catalog"),
                text(&row, "catalog"),
                "case {case}: expected the catalog the listing reports, got {detail}"
            );
            assert_eq!(
                detail.get("sellerOfRecord"),
                row.get("sellerOfRecord"),
                "case {case}: expected the seller the listing reports, got {detail}"
            );
            assert_eq!(
                detail.get("availableFromTime"),
                row.get("availableFromTime"),
                "case {case}: expected the availability date the listing reports, got {detail}"
            );
            assert_eq!(
                detail.get("expirationTime"),
                row.get("expirationTime"),
                "case {case}: expected the expiration the listing reports, got {detail}"
            );
            assert_eq!(
                badge_types(&detail),
                badge_types(&row),
                "case {case}: expected the badges the listing reports, got {detail}"
            );
            for badge_type in badge_types(&detail) {
                assert!(
                    PURCHASE_OPTION_BADGE_TYPE_VALUES.contains(&badge_type.as_str()),
                    "case {case}: {badge_type} must be a modelled PurchaseOptionBadgeType, \
                     which are {PURCHASE_OPTION_BADGE_TYPE_VALUES:?}"
                );
            }
            assert!(
                !text(&detail, "agreementProposalId").is_empty(),
                "case {case}: an acceptor needs the agreementProposalId, got {detail}"
            );
            // The default locale and a locale the catalog does not translate the record into
            // both report the record's own name; a translated locale may differ, but a
            // record the seller named none for carries no name in any locale.
            assert_eq!(
                detail.get("principalOfferName").is_some(),
                row.get("purchaseOptionName").is_some(),
                "case {case}: an unnamed record carries no name in any locale, got {detail}"
            );
        }
    }
}

/// RULE: a locale the catalog translates a principal offer's name into is answered in that
/// locale, and one it holds no translation for falls back to the default locale and the
/// record's own name — the same record either way.
#[tokio::test]
async fn a_principal_offer_name_follows_the_locale_the_catalog_holds() {
    let router = router();
    let mut translated = 0_usize;
    let mut fell_back = 0_usize;
    for row in principal_offer_rows(&router).await {
        let principal_offer_id = text(&row, "purchaseOptionId");
        let default = ok(
            &router,
            "getPrincipalOffer",
            &json!({ "principalOfferId": principal_offer_id.clone() }),
        )
        .await;
        assert_eq!(
            text(&default, "locale"),
            "en-US",
            "case {principal_offer_id} locale absent: the service answers in the default \
             locale, got {default}"
        );

        // Every locale the service serves, each either translated or fallen back — and a
        // read is one or the other, never a third thing.
        for locale in ["fr", "ja", "es", "ko"] {
            let case = format!("{principal_offer_id} locale={locale}");
            let read = ok(
                &router,
                "getPrincipalOffer",
                &json!({ "principalOfferId": principal_offer_id.clone(), "locale": locale }),
            )
            .await;
            let answered = text(&read, "locale");
            assert!(
                answered == locale || answered == "en-US",
                "case {case}: a read answers in the requested locale or falls back to the \
                 default, got {read}"
            );
            if answered == "en-US" {
                assert_eq!(
                    read.get("principalOfferName"),
                    default.get("principalOfferName"),
                    "case {case}: a fallback reports the record's own name, got {read}"
                );
                fell_back += 1;
            } else {
                assert_ne!(
                    read.get("principalOfferName"),
                    default.get("principalOfferName"),
                    "case {case}: a read answered in the requested locale carries that \
                     locale's own text, got {read}"
                );
                translated += 1;
            }
            // The record itself is the same whichever locale it is read in.
            assert_eq!(
                read.get("sellerOfRecord"),
                default.get("sellerOfRecord"),
                "case {case}: the locale changes the text, never the record, got {read}"
            );
            assert_eq!(
                text(&read, "agreementProposalId"),
                text(&default, "agreementProposalId"),
                "case {case}: the locale changes the text, never the record, got {read}"
            );
        }
    }
    assert!(
        translated > 0 && fell_back > 0,
        "case the whole catalog: both a translated read and a fallback must be reachable, got \
         {translated} translated and {fell_back} fallen back"
    );
}

/// RULE: `GetPrincipalOfferTerms` pages over exactly the terms attached to the offer, in one
/// order, however the page is cut — and each element carries exactly one modelled term type.
#[tokio::test]
async fn principal_offer_terms_page_over_one_stable_order() {
    let router = router();
    let mut terms_seen: BTreeSet<String> = BTreeSet::new();
    for row in principal_offer_rows(&router).await {
        let principal_offer_id = text(&row, "purchaseOptionId");
        let whole = terms_at(&router, &principal_offer_id, None, 25).await;
        assert!(
            !whole.is_empty(),
            "case {principal_offer_id}: a principal offer of this catalog carries terms, got \
             {whole:?}"
        );
        // Rows: every page size from one term at a time up to the modelled maximum, and
        // every locale, so the walk is the same whatever the cut.
        for max_results in [1_u64, 2, 3, 10, 25] {
            for locale in LOCALES {
                let walked = terms_at(&router, &principal_offer_id, locale, max_results).await;
                assert_eq!(
                    walked,
                    whole,
                    "case {principal_offer_id} maxResults={max_results} locale={locale:?}: \
                     paging must walk the same terms in the same order, got {walked:?}"
                );
            }
        }

        for term in &whole {
            let members: Vec<&str> = TERM_MEMBERS
                .iter()
                .map(|(member, _)| *member)
                .filter(|member| term.get(*member).is_some())
                .collect();
            assert_eq!(
                members.len(),
                1,
                "case {principal_offer_id}: a PrincipalOfferTerm carries exactly one term \
                 type, got {term}"
            );
            let (member, term_type) = TERM_MEMBERS
                .iter()
                .find(|(member, _)| *member == members[0])
                .copied()
                .expect("the member just matched");
            let body = term.get(member).cloned().unwrap_or(Value::Null);
            assert_eq!(
                text(&body, "type"),
                term_type,
                "case {principal_offer_id} {member}: a term names its own type, got {body}"
            );
            assert!(
                !text(&body, "id").is_empty(),
                "case {principal_offer_id} {member}: a term carries its identifier, got {body}"
            );
            terms_seen.insert(member.to_string());
        }
    }
    assert!(
        terms_seen.len() > 1,
        "case the whole catalog: the principal offers must carry more than one term type, got \
         {terms_seen:?}"
    );
}

/// The term types this suite tables are the ones the model declares, so the table cannot fall
/// behind `TermType`.
#[test]
fn every_term_member_is_a_modelled_term_type() {
    for (member, term_type) in TERM_MEMBERS {
        assert!(
            TERM_TYPE_VALUES.contains(&term_type),
            "case {member}: {term_type} must be a modelled TermType, which are \
             {TERM_TYPE_VALUES:?}"
        );
    }
}

/// RULE: an identifier the catalog holds no principal offer for is HTTP 404
/// `ResourceNotFoundException`, with the sentence this service words a missing resource with
/// — for both reads of a principal offer, and whatever well-formed identifier was asked for.
#[tokio::test]
async fn an_unknown_principal_offer_is_a_resource_not_found() {
    let router = router();
    // Rows: identifiers inside `PrincipalOfferId`'s own `@length` and `@pattern`, differing
    // in length, in the characters they use and in how close they are to a held id.
    let unknown = [
        "po-0000-no-such-principal-offer",
        "x",
        "PO_9999",
        "po-0001-zephyr-enterprise-x",
        &"p".repeat(255),
    ];
    for operation in ["getPrincipalOffer", "getPrincipalOfferTerms"] {
        for principal_offer_id in unknown {
            let case = format!("{operation} principalOfferId={principal_offer_id}");
            let (status, body) = call(
                &router,
                operation,
                &json!({ "principalOfferId": principal_offer_id }),
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case}: an unknown principal offer is a 404, got {status} with {body}"
            );
            assert_eq!(
                text(&body, "__type"),
                "ResourceNotFoundException",
                "case {case}: expected a ResourceNotFoundException, got {body}"
            );
            assert_eq!(
                text(&body, "message"),
                "PrincipalOffer not found",
                "case {case}: expected this service's not-found sentence, got {body}"
            );
        }
    }
}
