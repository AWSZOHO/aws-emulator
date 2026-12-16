// SPDX-License-Identifier: CC0-1.0

//! Which filter LISTS `SearchAgreements` searches on, end to end over HTTP.
//!
//! `selector_values.rs` pins the rule about one filter's VALUE and
//! `validation_envelope.rs` the rules about one filter's shape. The rule here is
//! about the list as a whole, which `SearchAgreementsInput$filters` states
//! against the TYPE of agreement the search is about
//! (`smithy_query(query="doc", shape="SearchAgreementsInput",
//! member="filters")`):
//!
//! * "If you omit `AgreementType`, the search returns `PurchaseAgreement`
//!   agreements" — so a list that names no type is served as a search for that
//!   type, whatever else it names, rather than refused or answered with every
//!   type at once.
//! * `ResourceIdentifier` and `ResourceType` are each "supported for a
//!   `PurchaseAgreement`, not for a `PrincipalPurchaseAgreement`", and "when the
//!   `PartyType` is `Proposer`, you can use any combination of the preceding
//!   filters that the requested agreement type supports" — so the type decides
//!   those two whichever party type asks.
//! * "The following filter combinations are supported when the `PartyType` is
//!   `Acceptor` and the `AgreementType` is …" — so a search scoped to that party
//!   type may add only the names one of the combinations listed for the type it
//!   is about adds, each of them optionally with the end-time filters ("To filter
//!   by `EndTime`, you can use `BeforeEndTime`, `AfterEndTime`, or both").
//!
//! A list outside those rules is refused with HTTP 400 `ValidationException`
//! carrying the modelled `UNSUPPORTED_FILTERS` reason and the sentence that
//! states the combination rather than one bad member — and refused before any
//! agreement is scanned, so every row runs against a store holding an agreement
//! and against one holding nothing, where a rule applied only while scanning
//! would answer an empty page instead.
//!
//! The rows differ along what the rule generalises over: which names the list
//! carries, how many, in which order, which type of agreement the search is
//! about (named outright or left to the default), which party type the search is
//! scoped to (the acceptor, the proposer, and no scope at all), and whether the
//! end-time filters are added — so the same names that are refused under one
//! scope are shown to be SERVED under the others.
//!
//! The harness (`emulator`, `call`, `agreement_over`, `term`) is the one
//! `agreement_lifecycle` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::agreement_lifecycle::{agreement_over, call, emulator, term, Answer};

/// Every filter name `SearchAgreementsInput$filters` documents, in the order the
/// member lists them.
const DOCUMENTED_FILTER_NAMES: &[&str] = &[
    "ResourceIdentifier",
    "ResourceType",
    "PartyType",
    "AcceptorAccountId",
    "OfferId",
    "Status",
    "BeforeEndTime",
    "AfterEndTime",
    "BeforeStartTime",
    "AfterStartTime",
    "BeforeLastUpdateTime",
    "AfterLastUpdateTime",
    "AgreementType",
    "OfferSetId",
    "EndTimeBehaviorType",
    "EndTimeBehaviorReasonCode",
    "InitialAgreementId",
    "LicenseArn",
    "IncludesContactOfType",
];

/// The filter a search is scoped to a type of agreement by.
const AGREEMENT_TYPE: &str = "AgreementType";

/// The other type of agreement the model documents beside the one a search that
/// names no type is about.
const PRINCIPAL_PURCHASE_AGREEMENT: &str = "PrincipalPurchaseAgreement";

/// The filter names `SearchAgreementsInput$filters` documents as "supported for
/// a `PurchaseAgreement`, not for a `PrincipalPurchaseAgreement`".
const PURCHASE_ONLY_FILTERS: &[&str] = &["ResourceIdentifier", "ResourceType"];

/// The filter a search is scoped to a party type by.
const PARTY_TYPE: &str = "PartyType";

/// The two names the member writes `EndTime` in its combination list, which
/// every combination of that list admits with and without.
const END_TIME: &[&str] = &["BeforeEndTime", "AfterEndTime"];

/// The names one documented acceptor combination adds BESIDE the agreement type
/// it begins with, for a search about a `PurchaseAgreement` — the end-time
/// filters left to [`END_TIME`], since the member lists every combination both
/// with and without them.
const SUPPORTED_FOR_ACCEPTOR: &[&[&str]] = &[
    &[],
    &["Status"],
    &["ResourceIdentifier"],
    &["ResourceIdentifier", "Status"],
    &["ResourceType"],
    &["OfferId"],
    &["OfferId", "Status"],
    &["OfferSetId"],
    &["OfferSetId", "Status"],
];

/// Name sets the member does NOT list for the acceptor: the one the issue
/// reported (an acceptor account id), the pairing of a resource type with a
/// status (every other identifying attribute is listed with `Status`, that one
/// is not), two identifying attributes at once, and each remaining documented
/// name — all of them names a PROPOSER may combine freely, which is what the
/// rows below check on the other two scopes.
const UNSUPPORTED_FOR_ACCEPTOR: &[&[&str]] = &[
    &["AcceptorAccountId"],
    &["ResourceType", "Status"],
    &["OfferId", "OfferSetId"],
    &["ResourceIdentifier", "ResourceType"],
    &["BeforeStartTime"],
    &["AfterStartTime"],
    &["BeforeLastUpdateTime"],
    &["AfterLastUpdateTime"],
    &["EndTimeBehaviorType"],
    &["EndTimeBehaviorReasonCode"],
    &["InitialAgreementId"],
    &["LicenseArn"],
    &["IncludesContactOfType"],
    &["Status", "LicenseArn"],
];

/// The sentence the service states a filter list it does not support with.
const UNSUPPORTED_MESSAGE: &str = "Provided combination of filters is not supported.";

/// A value `name` can select on that `FilterValue` admits (`@length(1, 256)`,
/// `^[A-Za-z0-9.,+:/_-]+$`), taken from the closed set its attribute publishes
/// where it has one. WHAT a filter selects is `agreement_lifecycle`'s rule; here
/// the value only has to be one the service would search on, so that a refusal
/// can come from the combination alone.
fn value_for(name: &str) -> &'static str {
    match name {
        "ResourceIdentifier" => "res-0000000000000001",
        "ResourceType" => "SaaSProduct",
        "PartyType" => "Proposer",
        "AcceptorAccountId" => "000000000000",
        "OfferId" => "ap-offer1",
        "OfferSetId" => "os-0000000000000001",
        "Status" => "ACTIVE",
        "AgreementType" => "PurchaseAgreement",
        "EndTimeBehaviorType" => "RENEW",
        "EndTimeBehaviorReasonCode" => "NO_RENEWAL_TERM",
        "InitialAgreementId" => "agmt-0000000000000001",
        "LicenseArn" => "arn:aws:license-manager:us-east-1:000000000000:license/l-1",
        // `ContactType`'s only value, which the member names as the supported
        // one for this filter.
        "IncludesContactOfType" => "ACCEPTOR",
        // Every `Before…`/`After…` filter selects on an instant. A list naming
        // BOTH bounds of one window bounds it from the far past upwards and
        // from the far future downwards, so the pair spans every instant and a
        // row is about the combination alone (`search_time_windows.rs` owns the
        // rule about a pair that spans none).
        instant if instant.starts_with("After") => "2000-01-01T00:00:00Z",
        _ => "2999-01-01T00:00:00Z",
    }
}

/// The filter list naming `names`, each with a value its attribute admits. A
/// `PartyType` entry carries `scope` instead, so one list builder serves every
/// scope the rows span.
fn filters_of(names: &[&str], scope: Option<&str>) -> Value {
    let mut filters: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "values": [value_for(name)]}))
        .collect();
    if let Some(scope) = scope {
        filters.push(json!({"name": PARTY_TYPE, "values": [scope]}));
    }
    Value::Array(filters)
}

/// The same list with its `AgreementType` filter carrying `agreement_type`, so a
/// row can name either documented type.
fn filters_for_type(names: &[&str], scope: Option<&str>, agreement_type: &str) -> Value {
    let mut filters: Vec<Value> = filters_of(names, scope)
        .as_array()
        .cloned()
        .unwrap_or_default();
    for filter in &mut filters {
        if filter["name"] == json!(AGREEMENT_TYPE) {
            filter["values"] = json!([agreement_type]);
        }
    }
    Value::Array(filters)
}

/// The agreement ids a served search selected, in the order it reported them.
fn selected(answer: &Answer) -> Vec<String> {
    answer.body["agreementViewSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| summary["agreementId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Two stores, so a rule applied only while scanning cannot pass: one holding an
/// agreement, and one holding nothing at all.
async fn stores() -> Vec<(&'static str, MultiServiceRouter)> {
    let held = emulator();
    agreement_over(&held, "ap-offer1", vec![term("eula.v1")]).await;
    vec![
        ("a store holding an agreement", held),
        ("an empty store", emulator()),
    ]
}

/// The search `filters` asks for, sent with nothing else that could be refused.
async fn search(router: &MultiServiceRouter, filters: &Value) -> Answer {
    call(router, "SearchAgreements", json!({"filters": filters})).await
}

/// Assert `answer` is the modelled refusal of a filter list the service does not
/// support, naming the list rather than one of its elements.
fn assert_unsupported(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.reason(),
        "UNSUPPORTED_FILTERS",
        "case {case:?}: expected reason UNSUPPORTED_FILTERS, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.str_at("/message"),
        UNSUPPORTED_MESSAGE,
        "case {case:?}: expected {UNSUPPORTED_MESSAGE:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.str_at("/fields/0/name"),
        "filters",
        "case {case:?}: no single element of the list is the wrong one, so the entry names \
         the list, got {:?}",
        answer.body
    );
    assert!(
        answer.body.get("agreementViewSummaries").is_none(),
        "case {case:?}: a refused search reports nothing, got {:?}",
        answer.body
    );
}

/// Assert `answer` is a served search: a page, whatever it selected.
fn assert_served(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: a supported combination must be searched on, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.body.get("agreementViewSummaries").is_some(),
        "case {case:?}: a served search answers a page, got {:?}",
        answer.body
    );
}

/// A search that names no `AgreementType` filter is SERVED, as a search for the
/// type the member names for it: "if you omit `AgreementType`, the search
/// returns `PurchaseAgreement` agreements". Every documented filter name is
/// searched on with and without it, and the type the search is about decides
/// which agreements it selects rather than being an answer of every type at
/// once.
#[tokio::test]
async fn a_search_that_omits_the_agreement_type_searches_purchase_agreements() {
    for (store, router) in stores().await {
        // A search carrying no filter at all is a search for the default type.
        let answer = call(&router, "SearchAgreements", json!({})).await;
        assert_served(&format!("no filters at all ({store})"), &answer);

        let answer = search(&router, &filters_of(&[AGREEMENT_TYPE], None)).await;
        assert_served(&format!("the agreement type alone ({store})"), &answer);

        for name in DOCUMENTED_FILTER_NAMES {
            if *name == AGREEMENT_TYPE {
                continue;
            }
            let without = search(&router, &filters_of(&[*name], None)).await;
            assert_served(&format!("only the {name} filter ({store})"), &without);

            let with = search(&router, &filters_of(&[*name, AGREEMENT_TYPE], None)).await;
            assert_served(
                &format!("the {name} filter beside the agreement type ({store})"),
                &with,
            );
        }

        // Several documented names at once, still without the type.
        let many: Vec<&str> = DOCUMENTED_FILTER_NAMES
            .iter()
            .copied()
            .filter(|name| *name != AGREEMENT_TYPE)
            .take(4)
            .collect();
        let answer = search(&router, &filters_of(&many, None)).await;
        assert_served(
            &format!("four documented filters, none of them the type ({store})"),
            &answer,
        );
    }

    // Which agreements each scope selects, on a store holding one agreement of
    // each type.
    let router = emulator();
    let purchase = agreement_over(&router, "ap-combinationpurchase", vec![term("eula.v1")]).await;
    let principal = agreement_over(
        &router,
        "ap-combinationprincipal",
        vec![term("DiscountPricingTerm")],
    )
    .await;
    let scopes: Vec<(&str, Value, Vec<&String>)> = vec![
        (
            "a filter that is not the type",
            filters_of(&["Status"], None),
            vec![&purchase],
        ),
        (
            "the purchase type named outright",
            filters_of(&[AGREEMENT_TYPE], None),
            vec![&purchase],
        ),
        (
            "the principal purchase type",
            filters_for_type(&[AGREEMENT_TYPE], None, PRINCIPAL_PURCHASE_AGREEMENT),
            vec![&principal],
        ),
    ];
    // A call that carries no `filters` member at all: the list is modelled
    // `@length(min: 1)`, so an EMPTY list is refused by the boundary validator
    // rather than being a search that names no filter.
    let answer = call(&router, "SearchAgreements", json!({})).await;
    assert_served("no filters at all", &answer);
    assert_eq!(
        selected(&answer),
        vec![purchase.clone()],
        "case {:?}: expected the agreements of the type such a search returns, got {:?}",
        "no filters at all",
        answer.body
    );
    for (case, filters, expected) in scopes {
        let answer = search(&router, &filters).await;
        assert_served(case, &answer);
        let expected: Vec<String> = expected.into_iter().cloned().collect();
        assert_eq!(
            selected(&answer),
            expected,
            "case {case:?}: expected the agreements of the type the search is about, got {:?}",
            answer.body
        );
    }
}

/// The two filters that select on a resource are "supported for a
/// `PurchaseAgreement`, not for a `PrincipalPurchaseAgreement`" — the type that
/// covers no resources — so a search for that type carrying either is refused,
/// whichever party type asks for it, while the same list for a purchase
/// agreement is served.
#[tokio::test]
async fn the_resource_filters_are_refused_for_an_agreement_type_that_covers_none() {
    for (store, router) in stores().await {
        for name in PURCHASE_ONLY_FILTERS {
            for scope in [Some("Acceptor"), Some("Proposer"), None] {
                let refused = search(
                    &router,
                    &filters_for_type(
                        &[AGREEMENT_TYPE, name],
                        scope,
                        PRINCIPAL_PURCHASE_AGREEMENT,
                    ),
                )
                .await;
                assert_unsupported(
                    &format!("{scope:?}-scoped {name} for a principal purchase agreement ({store})"),
                    &refused,
                );

                let served = search(
                    &router,
                    &filters_for_type(&[AGREEMENT_TYPE, name], scope, "PurchaseAgreement"),
                )
                .await;
                assert_served(
                    &format!("{scope:?}-scoped {name} for a purchase agreement ({store})"),
                    &served,
                );
            }
        }
    }
}

/// An acceptor-scoped search for a principal purchase agreement is served only
/// for the combinations the member lists for THAT type: the type alone and the
/// type with a status, each with and without the end-time filters. Every
/// identifying attribute the purchase type supports is refused there, and the
/// same names are served for a purchase agreement.
#[tokio::test]
async fn an_acceptor_scoped_search_for_a_principal_agreement_serves_its_own_combinations() {
    let end_time_variants: Vec<Vec<&str>> = vec![
        vec![],
        vec![END_TIME[0]],
        vec![END_TIME[1]],
        vec![END_TIME[0], END_TIME[1]],
    ];
    // The names the member lists for the principal type, and the identifying
    // attributes it lists only for the purchase one.
    let supported: &[&[&str]] = &[&[], &["Status"]];
    let unsupported: &[&[&str]] = &[
        &["ResourceIdentifier"],
        &["ResourceType"],
        &["OfferId"],
        &["OfferSetId"],
        &["OfferId", "Status"],
    ];

    for (store, router) in stores().await {
        for added in supported {
            for end_time in &end_time_variants {
                let mut names = vec![AGREEMENT_TYPE];
                names.extend_from_slice(added);
                names.extend_from_slice(end_time);
                let answer = search(
                    &router,
                    &filters_for_type(&names, Some("Acceptor"), PRINCIPAL_PURCHASE_AGREEMENT),
                )
                .await;
                assert_served(
                    &format!("acceptor-scoped {names:?} for a principal agreement ({store})"),
                    &answer,
                );
            }
        }
        for added in unsupported {
            let mut names = vec![AGREEMENT_TYPE];
            names.extend_from_slice(added);
            let refused = search(
                &router,
                &filters_for_type(&names, Some("Acceptor"), PRINCIPAL_PURCHASE_AGREEMENT),
            )
            .await;
            assert_unsupported(
                &format!("acceptor-scoped {names:?} for a principal agreement ({store})"),
                &refused,
            );

            let served = search(&router, &filters_of(&names, Some("Acceptor"))).await;
            assert_served(
                &format!("acceptor-scoped {names:?} for a purchase agreement ({store})"),
                &served,
            );
        }
    }
}

/// A search scoped to the acceptor party type is served only for the
/// combinations the model lists for it, each with and without the end-time
/// filters — and the lists it refuses there are served under the proposer scope
/// and under no scope at all, so the rule is keyed to the scope rather than to
/// the names.
#[tokio::test]
async fn an_acceptor_scoped_search_serves_only_the_documented_combinations() {
    // Every way the member's note lets a combination name `EndTime`.
    let end_time_variants: Vec<Vec<&str>> = vec![
        vec![],
        vec![END_TIME[0]],
        vec![END_TIME[1]],
        vec![END_TIME[0], END_TIME[1]],
    ];

    for (store, router) in stores().await {
        for added in SUPPORTED_FOR_ACCEPTOR {
            for end_time in &end_time_variants {
                let mut names = vec![AGREEMENT_TYPE];
                names.extend_from_slice(added);
                names.extend_from_slice(end_time);
                let case = format!("acceptor-scoped {names:?} ({store})");
                let answer = search(&router, &filters_of(&names, Some("Acceptor"))).await;
                assert_served(&case, &answer);

                // The same names in the reverse order are the same
                // combination: the rule is about which names the list
                // carries, not where they sit.
                let reversed: Vec<&str> = names.iter().rev().copied().collect();
                let answer = search(&router, &filters_of(&reversed, Some("Acceptor"))).await;
                assert_served(&format!("{case}, in reverse order"), &answer);
            }
        }

        for added in UNSUPPORTED_FOR_ACCEPTOR {
            let mut names = vec![AGREEMENT_TYPE];
            names.extend_from_slice(added);
            let refused = search(&router, &filters_of(&names, Some("Acceptor"))).await;
            assert_unsupported(&format!("acceptor-scoped {names:?} ({store})"), &refused);

            // The proposer may combine the preceding filters freely, and a
            // search naming no party type is scoped to neither: the same names
            // are served there.
            for scope in [Some("Proposer"), None] {
                let served = search(&router, &filters_of(&names, scope)).await;
                assert_served(&format!("{scope:?}-scoped {names:?} ({store})"), &served);
            }
        }
    }
}
