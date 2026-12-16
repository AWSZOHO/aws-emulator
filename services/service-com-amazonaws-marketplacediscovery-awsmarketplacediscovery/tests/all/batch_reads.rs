// SPDX-License-Identifier: CC0-1.0

//! The BATCH reads of this catalog: `BatchGetOffer` and `BatchGetProduct`.
//!
//! THE RULE UNDER TEST, over the class rather than over one request: a batch read answers per
//! ENTRY. Every entry whose identifier the catalog holds is reported in the result list with
//! exactly what the SINGLE read of that record reports in that entry's own locale
//! (`GetOfferResult` "has the same fields as the `GetOffer` output", `GetProductResult` the
//! same of `GetProduct`); every entry whose identifier it does not hold is one `BatchGetError`
//! carrying that identifier, the `RESOURCE_NOT_FOUND` code and the sentence the single read
//! words a missing record with. Each requested identifier appears in exactly one of the two
//! lists, and an identifier repeated in one request is refused — the whole call is a success
//! whenever its entries are well formed, however many of them name nothing.
//!
//! The rows come from the catalog itself: the suite asks `ListPurchaseOptions` and
//! `SearchListings` which records exist and drives every batch from that answer, so nothing
//! is keyed to an identifier written by hand. Every request goes through the
//! `MultiServiceRouter`, so the protocol, the routing table and the framework's input walk
//! are exercised end to end.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::ops::types::BATCH_GET_ERROR_CODE_VALUES;

use crate::catalog_drilldown::{array, call, ok, router, text, whole_catalog};

/// The largest batch one request may ask for.
///
/// Source: `BatchGetOfferInput$requests` / `BatchGetProductInput$requests` — `@length(1..25)`
/// on both lists, and the result and error lists are bounded at 25 to match.
const MAX_ENTRIES: usize = 25;

/// What one batch surface is: the operation, the single read it must agree with, the entry
/// member that names a record, the result list, and the resource name a missing one is worded
/// by.
#[derive(Debug, Clone, Copy)]
struct Surface {
    batch: &'static str,
    single: &'static str,
    id_member: &'static str,
    results: &'static str,
    not_found: &'static str,
}

/// The two batch surfaces this service declares.
const SURFACES: [Surface; 2] = [
    Surface {
        batch: "batchGetOffer",
        single: "getOffer",
        id_member: "offerId",
        results: "offers",
        not_found: "Offer not found",
    },
    Surface {
        batch: "batchGetProduct",
        single: "getProduct",
        id_member: "productId",
        results: "products",
        not_found: "Product not found",
    },
];

/// Identifiers the catalog does not hold, each inside the id shape's own `@length` and
/// `@pattern`, differing in length and in the characters they use.
const UNKNOWN: [&str; 3] = ["no-such-record", "X", "0000-not-a-record-of-this-catalog"];

/// One batch entry.
fn entry(id_member: &str, id: &str, locale: Option<&str>) -> Value {
    let mut entry = json!({ id_member: id });
    if let Some(locale) = locale {
        entry[String::from("locale")] = json!(locale);
    }
    entry
}

/// The identifiers of every record `surface` reads, taken from the catalog's own listings.
async fn held_identifiers(router: &MultiServiceRouter, surface: Surface) -> Vec<String> {
    let mut identifiers: Vec<String> = Vec::new();
    if surface.id_member == "offerId" {
        let mut token: Option<String> = None;
        loop {
            let mut input = json!({
                "maxResults": 100,
                "filters": [
                    { "filterType": "PURCHASE_OPTION_TYPE", "filterValues": ["OFFER"] },
                ],
            });
            if let Some(token) = &token {
                input["nextToken"] = json!(token);
            }
            let body = ok(router, "listPurchaseOptions", &input).await;
            identifiers.extend(
                array(&body, "purchaseOptions")
                    .iter()
                    .map(|row| text(row, "purchaseOptionId")),
            );
            match body.get("nextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
            assert!(
                identifiers.len() < 10_000,
                "case listPurchaseOptions: paging must terminate, collected {}",
                identifiers.len()
            );
        }
    } else {
        for summary in whole_catalog(router).await {
            for associated in array(&summary, "associatedEntities") {
                let Some(product) = associated.get("product") else {
                    continue;
                };
                identifiers.push(text(product, "productId"));
            }
        }
    }
    identifiers.sort();
    identifiers.dedup();
    assert!(
        identifiers.len() >= MAX_ENTRIES,
        "case setup: the catalog must hold at least {MAX_ENTRIES} records for {}, got {}",
        surface.batch,
        identifiers.len()
    );
    identifiers
}

/// RULE: every entry naming a held record is reported with exactly what the single read of
/// that record reports, and every entry naming none is one `RESOURCE_NOT_FOUND` error.
#[tokio::test]
async fn a_batch_read_reports_each_entry_as_the_single_read_of_that_record_does() {
    let router = router();
    for surface in SURFACES {
        let held = held_identifiers(&router, surface).await;

        // Rows: one entry; two; a full batch of 25; a batch of only unknown identifiers; and
        // mixtures where the unknown ones come first, last and in the middle — each row also
        // varying the per-entry locale, which a batch read takes one of per entry.
        let rows: Vec<(String, Vec<Value>)> = vec![
            (
                "one held record".to_string(),
                vec![entry(surface.id_member, &held[0], None)],
            ),
            (
                "two held records in two locales".to_string(),
                vec![
                    entry(surface.id_member, &held[0], Some("fr")),
                    entry(surface.id_member, &held[1], Some("en-US")),
                ],
            ),
            (
                format!("a full batch of {MAX_ENTRIES} held records"),
                held.iter()
                    .take(MAX_ENTRIES)
                    .map(|id| entry(surface.id_member, id, None))
                    .collect(),
            ),
            (
                "only identifiers the catalog does not hold".to_string(),
                UNKNOWN
                    .iter()
                    .map(|id| entry(surface.id_member, id, None))
                    .collect(),
            ),
            (
                "the unknown identifier first".to_string(),
                vec![
                    entry(surface.id_member, UNKNOWN[0], None),
                    entry(surface.id_member, &held[0], None),
                    entry(surface.id_member, &held[1], Some("ja")),
                ],
            ),
            (
                "the unknown identifier in the middle and last".to_string(),
                vec![
                    entry(surface.id_member, &held[2], None),
                    entry(surface.id_member, UNKNOWN[1], Some("fr")),
                    entry(surface.id_member, &held[3], None),
                    entry(surface.id_member, UNKNOWN[2], None),
                ],
            ),
        ];

        for (row, requests) in rows {
            let case = format!("{} / {row}", surface.batch);
            let body = ok(
                &router,
                surface.batch,
                &json!({ "requests": Value::Array(requests.clone()) }),
            )
            .await;
            let results = array(&body, surface.results);
            let errors = array(&body, "errors");

            // Each requested identifier appears in exactly one of the two lists.
            let reported: BTreeSet<String> = results
                .iter()
                .map(|result| text(result, surface.id_member))
                .collect();
            let failed: BTreeSet<String> = errors
                .iter()
                .map(|error| text(error, "identifier"))
                .collect();
            assert!(
                reported.is_disjoint(&failed),
                "case {case}: an identifier appears either in {} or in errors, never both, \
                 got {body}",
                surface.results
            );
            assert_eq!(
                reported.len() + failed.len(),
                requests.len(),
                "case {case}: every requested identifier must be answered once, got {body}"
            );
            assert!(
                results.len() <= MAX_ENTRIES && errors.len() <= MAX_ENTRIES,
                "case {case}: neither list may exceed {MAX_ENTRIES} entries, got {body}"
            );

            for request in &requests {
                let id = text(request, surface.id_member);
                let locale = request.get("locale").and_then(Value::as_str);
                let mut single_input = json!({ surface.id_member: id.clone() });
                if let Some(locale) = locale {
                    single_input[String::from("locale")] = json!(locale);
                }
                let (status, single) = call(&router, surface.single, &single_input).await;
                if status == 200 {
                    let result = results
                        .iter()
                        .find(|result| text(result, surface.id_member) == id)
                        .unwrap_or_else(|| {
                            panic!("case {case}: {id} is held, so it must be reported: {body}")
                        });
                    assert_eq!(
                        result, &single,
                        "case {case} / {id} locale={locale:?}: a batch entry must report what \
                         the single read reports, got {result}"
                    );
                } else {
                    let error = errors
                        .iter()
                        .find(|error| text(error, "identifier") == id)
                        .unwrap_or_else(|| {
                            panic!("case {case}: {id} is held by nothing, so it must fail: {body}")
                        });
                    assert_eq!(
                        text(error, "code"),
                        "RESOURCE_NOT_FOUND",
                        "case {case} / {id}: a missing record is RESOURCE_NOT_FOUND, got {error}"
                    );
                    assert_eq!(
                        text(error, "message"),
                        surface.not_found,
                        "case {case} / {id}: a batch error must word the failure the way the \
                         single read does, got {error} against {single}"
                    );
                    assert_eq!(
                        text(error, "message"),
                        text(&single, "message"),
                        "case {case} / {id}: a batch error must word the failure the way the \
                         single read does, got {error} against {single}"
                    );
                }
            }
        }
    }
}

/// Every error code this suite expects is one the model declares.
#[test]
fn the_batch_error_code_is_a_modelled_one() {
    assert!(
        BATCH_GET_ERROR_CODE_VALUES.contains(&"RESOURCE_NOT_FOUND"),
        "case BatchGetErrorCode: RESOURCE_NOT_FOUND must be a modelled code, which are \
         {BATCH_GET_ERROR_CODE_VALUES:?}"
    );
}

/// RULE: an identifier named more than once in a request is refused with HTTP 400
/// `ValidationException` — one response cannot report one identifier twice, whatever locales
/// the repeated entries ask for.
#[tokio::test]
async fn a_repeated_identifier_in_one_batch_is_refused() {
    let router = router();
    for surface in SURFACES {
        let held = held_identifiers(&router, surface).await;
        // Rows: the same entry twice, the same identifier in two locales, the repeat far from
        // its first mention, and a repeat of an identifier the catalog does not hold.
        let rows: Vec<(String, Vec<Value>, String)> = vec![
            (
                "the same entry twice".to_string(),
                vec![
                    entry(surface.id_member, &held[0], None),
                    entry(surface.id_member, &held[0], None),
                ],
                held[0].clone(),
            ),
            (
                "one identifier in two locales".to_string(),
                vec![
                    entry(surface.id_member, &held[1], Some("fr")),
                    entry(surface.id_member, &held[1], Some("ja")),
                ],
                held[1].clone(),
            ),
            (
                "the repeat last of several".to_string(),
                vec![
                    entry(surface.id_member, &held[2], None),
                    entry(surface.id_member, &held[3], None),
                    entry(surface.id_member, &held[4], Some("fr")),
                    entry(surface.id_member, &held[2], Some("es")),
                ],
                held[2].clone(),
            ),
            (
                "a repeated identifier the catalog does not hold".to_string(),
                vec![
                    entry(surface.id_member, UNKNOWN[0], None),
                    entry(surface.id_member, UNKNOWN[0], Some("ko")),
                ],
                UNKNOWN[0].to_string(),
            ),
        ];
        for (row, requests, repeated) in rows {
            let case = format!("{} / {row}", surface.batch);
            let (status, body) = call(
                &router,
                surface.batch,
                &json!({ "requests": Value::Array(requests) }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: a repeated identifier must be refused, got {status} with {body}"
            );
            assert_eq!(
                text(&body, "__type"),
                "ValidationException",
                "case {case}: expected a ValidationException, got {body}"
            );
            assert_eq!(
                text(&body, "message"),
                format!(
                    "requests: {} must be unique within a request, got '{repeated}' more than \
                     once",
                    surface.id_member
                ),
                "case {case}: expected the refusal to name the repeated identifier, got {body}"
            );
        }
    }
}

/// RULE: a request outside the modelled bounds of `requests` is refused by the framework's own
/// walk rather than answered — an empty list and one longer than the maximum.
#[tokio::test]
async fn a_batch_outside_the_modelled_bounds_is_refused() {
    let router = router();
    for surface in SURFACES {
        let held = held_identifiers(&router, surface).await;
        let too_many: Vec<Value> = held
            .iter()
            .take(MAX_ENTRIES + 1)
            .map(|id| entry(surface.id_member, id, None))
            .collect();
        assert_eq!(
            too_many.len(),
            MAX_ENTRIES + 1,
            "case setup for {}: the catalog must hold one record more than a full batch",
            surface.batch
        );
        for (row, requests) in [
            ("no entries at all", Vec::new()),
            ("one entry more than the maximum", too_many),
        ] {
            let case = format!("{} / {row}", surface.batch);
            let (status, body) = call(
                &router,
                surface.batch,
                &json!({ "requests": Value::Array(requests) }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: a request outside the modelled bounds must be refused, got \
                 {status} with {body}"
            );
        }
    }
}
