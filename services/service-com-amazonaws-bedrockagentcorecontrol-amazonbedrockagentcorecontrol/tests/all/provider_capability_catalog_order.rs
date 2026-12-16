// SPDX-License-Identifier: CC0-1.0

//! The ORDER in which a policy engine reports the field names of a guardrail provider's
//! capability, read where a client reads it: off the `restJson1` wire.
//!
//! The rule under test: **a capability's `outputType.required` is a modelled LIST
//! (`PolicyInformationProviderRequiredFields`, `list` of `String`, no `@uniqueItems`,
//! `smithy_query(query="shape",shape="PolicyInformationProviderRequiredFields")`), so its
//! element POSITIONS are part of the value a client deserializes: every read reports the
//! field names of a built-in provider's capability in the order that provider publishes
//! them, identically on every face of the engine and on every element of a page, and never
//! in an order derived from a sorted or keyed container.**
//!
//! A sorted rendering of the right NAMES is still the wrong value: index 0 of a capability's
//! required fields is then a different field name than the provider publishes there, so
//! anything positional — a client reading `required[0]`, a generated schema, a snapshot, a
//! signature over the catalogue — disagrees with the same capability read from a real
//! account even though the name set matches.
//!
//! The rows differ along what the rule generalises over:
//!
//! * the CAPABILITY, since each check publishes its own sequence — a five-name one whose
//!   published order is not the ascending one, a three-name one whose published order happens
//!   to be ascending, and a thirty-one-name one;
//! * the FACE that reports the engine — the create, the read, a listing entry, the delete and
//!   the update — all of which project the same provider catalogue;
//! * the PAGE SHAPE, since the fault this pins showed on every element of a multi-engine page:
//!   a page holding one engine and a page holding three, and a listing walked one engine per
//!   page so that an engine is read off a continuation page as well as off the first one;
//! * the REGION the engine was created in, which the catalogue does not vary with;
//! * what ELSE the engine carries, since the provider map a read reports is a keyed container
//!   holding the built-in provider beside every third-party one the engine's own requests
//!   registered: an engine with no third-party provider, one keyed before the built-in key,
//!   one keyed after it, and three at once;
//! * how many times the engine is READ, since a sequence derived from an unordered container
//!   can differ between two reads of one engine even when a single read looks right;
//! * WHERE in a capability the record carrying the sequence sits, since a capability's result
//!   record reaches the wire as the capability's own `outputType` and again as the `inputType` of
//!   each method offered on that result;
//! * the PAGE SIZE a listing is walked with — both bounds of the modelled `maxResults` range and
//!   one inside it — against the single-engine read of the same engine.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

// The credential a third-party provider is registered with, in the one copy this test binary
// holds (only the built-in provider uses IAM credentials,
// `smithy_query(query="shape",shape="PolicyInformationProviderCredentialProvider")`).
use crate::list_projection_wire_form::api_key_credential_provider;

/// The provider ID the built-in guardrail provider is keyed by in the map every read of a
/// policy engine reports.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";

/// The checks the built-in provider offers, each with the field names its result carries, in
/// the order the provider publishes them.
///
/// Source: `src/state/policy_information_providers.rs`, which holds this service's one
/// reading of the built-in provider's published catalogue (the content-filter types, the
/// prompt-attack categories and the sensitive-information entity types of Amazon Bedrock
/// Guardrails). The rows below are that catalogue written out, so a projection that re-orders
/// it — alphabetically, by any other key, or by a grouping of its own — fails here whatever
/// the name set is. Every row names entity types the issues this suite answers did not cite
/// (their accounts quote only some of the positions), so a catalogue that reproduced the cited
/// positions and re-grouped the rest would fail here too.
const PUBLISHED_CATALOGUE: [(&str, &[&str]); 3] = [
    (
        "BedrockGuardrails::ContentFilter",
        &[
            "VIOLENCE",
            "HATE",
            "SEXUAL",
            "MISCONDUCT",
            "INSULTS",
        ],
    ),
    (
        "BedrockGuardrails::PromptAttack",
        &["JAILBREAK", "PROMPT_INJECTION", "PROMPT_LEAKAGE"],
    ),
    (
        "BedrockGuardrails::SensitiveInformation",
        &[
            "ADDRESS",
            "AGE",
            "CREDIT_DEBIT_CARD_NUMBER",
            "EMAIL",
            "NAME",
            "PHONE",
            "US_SOCIAL_SECURITY_NUMBER",
            "IP_ADDRESS",
            "URL",
            "PASSWORD",
            "USERNAME",
            "DRIVER_ID",
            "PIN",
            "AWS_ACCESS_KEY",
            "AWS_SECRET_KEY",
            "LICENSE_PLATE",
            "MAC_ADDRESS",
            "SWIFT_CODE",
            "CREDIT_DEBIT_CARD_CVV",
            "CREDIT_DEBIT_CARD_EXPIRY",
            "INTERNATIONAL_BANK_ACCOUNT_NUMBER",
            "US_BANK_ACCOUNT_NUMBER",
            "US_BANK_ROUTING_NUMBER",
            "US_INDIVIDUAL_TAX_IDENTIFICATION_NUMBER",
            "US_PASSPORT_NUMBER",
            "VEHICLE_IDENTIFICATION_NUMBER",
            "UK_NATIONAL_HEALTH_SERVICE_NUMBER",
            "UK_NATIONAL_INSURANCE_NUMBER",
            "UK_UNIQUE_TAXPAYER_REFERENCE_NUMBER",
            "CA_HEALTH_NUMBER",
            "CA_SOCIAL_INSURANCE_NUMBER",
        ],
    ),
];

/// The status a policy engine settles to, and how long a row waits for it. Generous: the
/// CONDITION is polled, never timed, so a loaded host only takes more turns of the loop.
const ACTIVE: &str = "ACTIVE";
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`: what the router routes on, and
/// what the handlers read the Region from.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(region))
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request and require it to have succeeded: a row says nothing about a wire form the
/// service never produced.
async fn ok(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> Value {
    let (status, answer) = send(router, method, uri, region, body).await;
    assert!(
        (200..300).contains(&status),
        "{method} {uri}: expected a success for this row to say anything, got {status} with \
         {answer}"
    );
    answer
}

/// Create one policy engine and report its id.
async fn create_engine(router: &MultiServiceRouter, region: &str, name: &str) -> (String, Value) {
    let created = ok(
        router,
        "POST",
        "/policy-engines",
        region,
        Some(&json!({ "name": name })),
    )
    .await;
    let id = created
        .get("policyEngineId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the create reports no id, got {created}"))
        .to_string();
    (id, created)
}

/// Read the engine back until the clock has settled it, then report that read: a row about the
/// update path has to reach an engine whose own asynchronous work is done.
async fn settled(router: &MultiServiceRouter, region: &str, id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = ok(
            router,
            "GET",
            &format!("/policy-engines/{id}"),
            region,
            None,
        )
        .await;
        if read.get("status").and_then(Value::as_str) == Some(ACTIVE) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {id:?}: the engine never reached {ACTIVE}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The field names `body` reports for `capability` of the built-in provider, in the order they
/// are on the wire.
fn reported_required(case: &str, body: &Value, capability: &str) -> Vec<String> {
    let pointer = format!(
        "/policyInformationProviderConfiguration/{BUILT_IN_PROVIDER}/providerCapabilities/\
         {capability}/outputType/required"
    );
    body.pointer(&pointer)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no {pointer} in {body}"))
        .iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: {pointer} holds {name}, not a name"))
                .to_string()
        })
        .collect()
}

/// The names `body` keys `capability`'s result record by: the MAP beside the list, which has to
/// name exactly the same fields.
fn reported_fields(case: &str, body: &Value, capability: &str) -> BTreeSet<String> {
    let pointer = format!(
        "/policyInformationProviderConfiguration/{BUILT_IN_PROVIDER}/providerCapabilities/\
         {capability}/outputType/fields"
    );
    body.pointer(&pointer)
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case:?}: no {pointer} in {body}"))
        .keys()
        .cloned()
        .collect()
}

/// Hold one projection of an engine to the published catalogue: the sequence, the set beside it,
/// and the fact that the sequence is the published one rather than a sorted rendering of it.
fn assert_published_order(case: &str, body: &Value) {
    for (capability, published) in PUBLISHED_CATALOGUE {
        let case = format!("{case} / {capability}");
        let reported = reported_required(&case, body, capability);
        assert_eq!(
            reported, published,
            "case {case:?}: expected the published field order {published:?}, got {reported:?}"
        );

        let fields = reported_fields(&case, body, capability);
        let named: BTreeSet<String> = reported.iter().cloned().collect();
        assert_eq!(
            named, fields,
            "case {case:?}: expected the required names to be exactly the record's fields \
             {fields:?}, got {named:?}"
        );

        // The fault this pins was a sorted rendering, so a capability whose published order is
        // NOT the ascending one states that difference here too.
        let mut ascending = reported.clone();
        ascending.sort_unstable();
        let published_is_ascending = published.windows(2).all(|pair| pair[0] <= pair[1]);
        if !published_is_ascending {
            assert_ne!(
                reported, ascending,
                "case {case:?}: expected the published order, got the ascending one {ascending:?}"
            );
        }
    }
}

/// The create, the read, a listing entry and the delete all report the published order, in more
/// than one Region.
#[tokio::test]
async fn every_face_of_an_engine_reports_the_published_field_order() {
    for region in ["us-east-1", "eu-west-1"] {
        let router = router();
        let (id, created) = create_engine(&router, region, "CatalogueOrderEngine").await;

        let read = ok(
            &router,
            "GET",
            &format!("/policy-engines/{id}"),
            region,
            None,
        )
        .await;
        let listed = ok(&router, "GET", "/policy-engines?maxResults=100", region, None).await;
        let entry = listed
            .pointer("/policyEngines")
            .and_then(Value::as_array)
            .and_then(|engines| {
                engines
                    .iter()
                    .find(|entry| entry.get("policyEngineId").and_then(Value::as_str) == Some(&id))
            })
            .cloned()
            .unwrap_or_else(|| panic!("case {region:?}: the page holds no engine, got {listed}"));
        let deleted = ok(
            &router,
            "DELETE",
            &format!("/policy-engines/{id}"),
            region,
            None,
        )
        .await;

        for (face, body) in [
            ("CreatePolicyEngine", &created),
            ("GetPolicyEngine", &read),
            ("ListPolicyEngines entry", &entry),
            ("DeletePolicyEngine", &deleted),
        ] {
            assert_published_order(&format!("{face} in {region}"), body);
        }
    }
}

/// Every element of a page reports the published order, whatever else the page holds: the fault
/// this pins showed on each engine of a multi-engine page, so a one-engine page and a
/// three-engine page are both rows.
#[tokio::test]
async fn every_element_of_a_page_reports_the_published_field_order() {
    let region = "us-west-2";
    for count in [1_usize, 3] {
        let router = router();
        let mut ids = Vec::new();
        for index in 0..count {
            let (id, _) = create_engine(&router, region, &format!("PageOrderEngine{index}")).await;
            ids.push(id);
        }

        let listed = ok(&router, "GET", "/policy-engines?maxResults=100", region, None).await;
        let engines = listed
            .pointer("/policyEngines")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {count}: the listing reports no page, got {listed}"));
        assert_eq!(
            engines.len(),
            count,
            "case {count}: expected a page of {count}, got {}",
            engines.len()
        );
        for (position, entry) in engines.iter().enumerate() {
            assert_published_order(&format!("a page of {count}, element {position}"), entry);
        }
    }
}

/// A listing walked page by page reports the published order on every element of every page:
/// the sequence is the provider's, so it cannot depend on which page an engine lands on, on
/// how many engines share the page, or on the continuation token the previous page handed out.
#[tokio::test]
async fn every_page_of_a_walked_listing_reports_the_published_field_order() {
    let region = "ap-southeast-2";
    let router = router();
    let engines = 3_usize;
    for index in 0..engines {
        create_engine(&router, region, &format!("WalkedPageEngine{index}")).await;
    }

    // One engine per page, so every engine but the first is read off a continuation page.
    let mut uri = "/policy-engines?maxResults=1".to_string();
    let mut seen = 0_usize;
    loop {
        let page = ok(&router, "GET", &uri, region, None).await;
        let entries = page
            .pointer("/policyEngines")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case page {seen}: the listing reports no page, got {page}"));
        assert!(
            entries.len() <= 1,
            "case page {seen}: expected at most one engine per page, got {}",
            entries.len()
        );
        for entry in &entries {
            assert_published_order(&format!("page {seen} of a walked listing"), entry);
            seen += 1;
        }
        match page.get("nextToken").and_then(Value::as_str) {
            Some(token) => uri = format!("/policy-engines?maxResults=1&nextToken={token}"),
            None => break,
        }
    }
    assert_eq!(
        seen, engines,
        "case walked listing: expected {engines} engines across the pages, got {seen}"
    );
}

/// Every node under `value` that is a parameter type of kind `record` (keyed `paramType` on the
/// wire) whose fields are exactly `names`, each with the JSON pointer (relative to `value`) it was
/// found at.
///
/// A capability's result record reaches the wire more than once: as the capability's own
/// `outputType`, and again as the `inputType` of every method offered on that result
/// (`smithy_query(query="shape",shape="PolicyInformationProviderMethod")` — a method is called ON
/// the result). Every one of those copies carries the same `required` LIST, so the published
/// sequence has to hold at each of them and not only at the one a replay happened to read.
fn result_records<'a>(
    value: &'a Value,
    pointer: &str,
    names: &BTreeSet<String>,
    found: &mut Vec<(String, &'a Value)>,
) {
    match value {
        Value::Object(map) => {
            let fields: Option<BTreeSet<String>> = map
                .get("fields")
                .and_then(Value::as_object)
                .map(|fields| fields.keys().cloned().collect());
            // The kind is keyed `paramType` on the wire: `parameterType` carries
            // `@jsonName("paramType")`
            // (`smithy_query(query="shape",shape="PolicyInformationProviderParameterType")`).
            if map.get("paramType").and_then(Value::as_str) == Some("record")
                && fields.as_ref() == Some(names)
            {
                found.push((pointer.to_string(), value));
            }
            for (key, child) in map {
                result_records(child, &format!("{pointer}/{key}"), names, found);
            }
        }
        Value::Array(items) => {
            for (position, child) in items.iter().enumerate() {
                result_records(child, &format!("{pointer}/{position}"), names, found);
            }
        }
        _ => {}
    }
}

/// The published order holds at EVERY copy of a capability's result record a read reports — the
/// capability's own `outputType` and the `inputType` of each method offered on that result — so a
/// client that reads the catalogue through a method's signature sees the same sequence as one that
/// reads it off `outputType`.
#[tokio::test]
async fn every_copy_of_a_capability_result_record_carries_the_published_field_order() {
    let region = "us-east-1";
    let router = router();
    let (id, created) = create_engine(&router, region, "MethodRecordOrderEngine").await;
    let read = ok(
        &router,
        "GET",
        &format!("/policy-engines/{id}"),
        region,
        None,
    )
    .await;

    for (face, body) in [("CreatePolicyEngine", &created), ("GetPolicyEngine", &read)] {
        for (capability, published) in PUBLISHED_CATALOGUE {
            let case = format!("{face} / {capability}");
            let pointer = format!(
                "/policyInformationProviderConfiguration/{BUILT_IN_PROVIDER}/providerCapabilities/\
                 {capability}"
            );
            let node = body
                .pointer(&pointer)
                .unwrap_or_else(|| panic!("case {case:?}: no {pointer} in {body}"));

            let names: BTreeSet<String> =
                published.iter().map(|name| (*name).to_string()).collect();
            let mut found = Vec::new();
            result_records(node, "", &names, &mut found);

            // The copies a read has to carry: the capability's own result, and one per method.
            let mut expected: BTreeSet<String> = BTreeSet::from(["/outputType".to_string()]);
            for method in node
                .get("availableMethods")
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("case {case:?}: no availableMethods in {node}"))
                .keys()
            {
                expected.insert(format!("/availableMethods/{method}/inputType"));
            }
            let at: BTreeSet<String> = found.iter().map(|(at, _)| at.clone()).collect();
            assert!(
                expected.is_subset(&at),
                "case {case:?}: expected the result record at {expected:?}, found it at {at:?}"
            );

            for (at, record) in &found {
                let reported: Vec<&str> = record
                    .get("required")
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| panic!("case {case:?}: no required at {at} in {record}"))
                    .iter()
                    .map(|name| {
                        name.as_str().unwrap_or_else(|| {
                            panic!("case {case:?}: required at {at} holds {name}, not a name")
                        })
                    })
                    .collect();
                assert_eq!(
                    reported, published,
                    "case {case:?}: at {at} expected the published field order {published:?}, got \
                     {reported:?}"
                );
            }
        }
    }
}

/// The page size a listing is walked with does not move the sequence, and a listing entry agrees
/// element-by-element with the single-engine read of the same engine.
///
/// `maxResults` is modelled `@range(1, 100)`
/// (`smithy_query(query="shape",shape="MaxResults")`), so the rows are both published bounds and
/// one inside them, each walked to the end of the listing.
#[tokio::test]
async fn the_page_size_a_listing_is_walked_with_does_not_move_the_sequence() {
    let region = "eu-central-1";
    let router = router();
    let mut ids = Vec::new();
    for index in 0..2 {
        let (id, _) = create_engine(&router, region, &format!("PageSizeOrderEngine{index}")).await;
        ids.push(id);
    }

    for max_results in [1_i32, 2, 100] {
        let mut uri = format!("/policy-engines?maxResults={max_results}");
        let mut entries: Vec<Value> = Vec::new();
        loop {
            let page = ok(&router, "GET", &uri, region, None).await;
            let listed = page
                .pointer("/policyEngines")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case maxResults={max_results}: the listing reports no page, got {page}")
                });
            assert!(
                listed.len() as i32 <= max_results,
                "case maxResults={max_results}: expected at most {max_results} per page, got {}",
                listed.len()
            );
            entries.extend(listed);
            match page.get("nextToken").and_then(Value::as_str) {
                Some(token) => {
                    uri = format!("/policy-engines?maxResults={max_results}&nextToken={token}");
                }
                None => break,
            }
        }
        assert_eq!(
            entries.len(),
            ids.len(),
            "case maxResults={max_results}: expected every engine across the pages, got {}",
            entries.len()
        );

        for id in &ids {
            let case = format!("maxResults={max_results}, engine {id}");
            let entry = entries
                .iter()
                .find(|entry| entry.get("policyEngineId").and_then(Value::as_str) == Some(id))
                .unwrap_or_else(|| panic!("case {case:?}: the pages hold no such engine"));
            let read = ok(
                &router,
                "GET",
                &format!("/policy-engines/{id}"),
                region,
                None,
            )
            .await;
            for (capability, published) in PUBLISHED_CATALOGUE {
                let case = format!("{case} / {capability}");
                let listed = reported_required(&case, entry, capability);
                let single = reported_required(&case, &read, capability);
                assert_eq!(
                    listed, single,
                    "case {case:?}: expected the listing entry and the read of the same engine to \
                     agree, got {listed:?} and {single:?}"
                );
                assert_eq!(
                    listed, published,
                    "case {case:?}: expected the published field order {published:?}, got \
                     {listed:?}"
                );
            }
        }
    }
}

/// The third-party providers one row registers on its engine, each with the URL the engine will
/// call it at, or `None` where the provider publishes a default.
///
/// Source: `smithy_query(query="doc",
/// shape="CreatePolicyInformationProviderConfiguration",member="url")` — "If you omit it,
/// `CheckPoint`, `PromptSecurity`, and `Zscaler` use their default URL", so those may be
/// registered with no URL while any other id must carry one. A provider id is any
/// `PolicyInformationProviderTemplateId` (`^[A-Za-z][A-Za-z0-9_]*$`,
/// `smithy_query(query="shape",shape="PolicyInformationProviderTemplateId")`), so the rows
/// below key one provider BEFORE the built-in `BedrockGuardrails` key and one after it: a
/// catalogue whose positions came from the provider map's own keying would move with them.
const OTHER_PROVIDER_ROWS: [&[(&str, Option<&str>)]; 4] = [
    &[],
    &[("Acme", Some("https://guardrails.acme.example"))],
    &[("Zscaler", None)],
    &[
        ("Acme", Some("https://guardrails.acme.example")),
        ("CheckPoint", None),
        ("Zscaler", None),
    ],
];

/// The published order does not vary with what else the engine carries, nor between two reads
/// of one engine: the sequence is the provider's own property, so neither the third-party
/// providers keyed beside the built-in one nor the order a keyed container happens to yield
/// them in can reach it.
#[tokio::test]
async fn the_published_field_order_does_not_vary_with_the_engines_other_providers() {
    let region = "us-east-1";
    for (row, others) in OTHER_PROVIDER_ROWS.iter().enumerate() {
        let case = format!(
            "an engine carrying the provider(s) {:?}",
            others
                .iter()
                .map(|(provider, _)| *provider)
                .collect::<Vec<&str>>()
        );
        let router = router();

        let mut registered = Map::new();
        for (provider, url) in others.iter() {
            let mut entry = json!({ "credentialProvider": api_key_credential_provider(region) });
            if let Some(url) = url {
                entry["url"] = json!(url);
            }
            registered.insert((*provider).to_string(), entry);
        }
        // A request that registers none omits the member rather than carrying an empty map,
        // which the modelled length of the request's own map refuses.
        let mut body = json!({ "name": format!("OtherProvidersEngine{row}") });
        if !registered.is_empty() {
            body["policyInformationProviderConfiguration"] = Value::Object(registered);
        }
        let created = ok(&router, "POST", "/policy-engines", region, Some(&body)).await;
        let id = created
            .get("policyEngineId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the create reports no id, got {created}"))
            .to_string();

        // The row says nothing unless the providers really were registered beside the built-in
        // one, so the map the create answers with has to name each of them.
        let reported: BTreeSet<String> = created
            .pointer("/policyInformationProviderConfiguration")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {case:?}: no provider map in {created}"))
            .keys()
            .cloned()
            .collect();
        let mut expected: BTreeSet<String> = others
            .iter()
            .map(|(provider, _)| (*provider).to_string())
            .collect();
        expected.insert(BUILT_IN_PROVIDER.to_string());
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the built-in provider beside every registered one \
             {expected:?}, got {reported:?}"
        );

        assert_published_order(&format!("CreatePolicyEngine, {case}"), &created);

        let read = ok(
            &router,
            "GET",
            &format!("/policy-engines/{id}"),
            region,
            None,
        )
        .await;
        assert_published_order(&format!("GetPolicyEngine, {case}"), &read);

        // Read a second time: the sequence is the provider's own, so it holds on every read
        // of one engine and not only on the first.
        let again = ok(
            &router,
            "GET",
            &format!("/policy-engines/{id}"),
            region,
            None,
        )
        .await;
        assert_published_order(&format!("GetPolicyEngine read again, {case}"), &again);
    }
}

/// The update answers with the published order too, so the catalogue a client read before a
/// change and the one it reads after are the same value.
#[tokio::test]
async fn the_update_reports_the_published_field_order() {
    let region = "us-east-1";
    let router = router();
    let (id, _) = create_engine(&router, region, "UpdatedOrderEngine").await;
    settled(&router, region, &id).await;

    let updated = ok(
        &router,
        "PATCH",
        &format!("/policy-engines/{id}"),
        region,
        // `UpdatedDescription` is the wrapper a change to the member carries
        // (`smithy_query(query="shape",shape="UpdatedDescription")`).
        Some(&json!({
            "description": { "optionalValue": "the catalogue does not move with the description" }
        })),
    )
    .await;
    assert_published_order("UpdatePolicyEngine", &updated);

    let read = settled(&router, region, &id).await;
    assert_published_order("GetPolicyEngine after the update", &read);
}

/// The published order does not move with a third-party registry a LATER request changes, as
/// opposed to one a create wrote: an update that registers a provider keyed either side of the
/// built-in key, and one that removes the provider keyed before it, leave every capability's
/// sequence where the provider publishes it — on the update's own answer, on the read after it
/// and on the listing entry for the same engine.
///
/// The rows differ along the registry state the update leaves behind, since the map a read
/// reports keys the built-in provider beside every third-party one the engine holds: a
/// catalogue whose positions came from that container would move when an update adds to it or
/// takes from it, even where the catalogue a create answered with was right.
///
/// "To register the provider or change its configuration, set the `providerConfiguration`
/// field of this object. To remove the provider from the policy engine, send an empty object"
/// (`smithy_query(query="shape",shape="UpdatedPolicyInformationProviderConfiguration")`), and
/// a URL a change carries is the `UpdatedPolicyInformationProviderUrl` wrapper
/// (`smithy_query(query="shape",shape="UpdatePolicyInformationProviderConfiguration")`).
#[tokio::test]
async fn the_published_field_order_does_not_vary_with_a_registry_an_update_changes() {
    let region = "ca-central-1";
    let router = router();
    let (id, created) = create_engine(&router, region, "UpdatedRegistryOrderEngine").await;
    assert_published_order("CreatePolicyEngine before any registration", &created);
    settled(&router, region, &id).await;

    // `Acme` keys BEFORE the built-in provider and `Zscaler` after it, so one row sits on each
    // side of the key a sorted container would order the map by; `Zscaler` publishes a default
    // URL while any other id must carry one (`smithy_query(query="doc",
    // shape="CreatePolicyInformationProviderConfiguration",member="url")`).
    let rows: [(&str, Value, &[&str]); 2] = [
        (
            "an update registering a provider either side of the built-in key",
            json!({
                "Acme": {"providerConfiguration": {
                    "credentialProvider": api_key_credential_provider(region),
                    "url": {"optionalValue": "https://guardrails.acme.example"},
                }},
                "Zscaler": {"providerConfiguration": {
                    "credentialProvider": api_key_credential_provider(region),
                }},
            }),
            &["Acme", "Zscaler"],
        ),
        (
            "an update removing the provider keyed before the built-in one",
            json!({ "Acme": {} }),
            &["Zscaler"],
        ),
    ];

    for (case, patch, others) in rows {
        let updated = ok(
            &router,
            "PATCH",
            &format!("/policy-engines/{id}"),
            region,
            Some(&json!({ "policyInformationProviderConfiguration": patch })),
        )
        .await;

        // The row says nothing unless the registry really is the one it names, so the map the
        // update answers with has to hold exactly the built-in provider and that row's own.
        let reported: BTreeSet<String> = updated
            .pointer("/policyInformationProviderConfiguration")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {case:?}: no provider map in {updated}"))
            .keys()
            .cloned()
            .collect();
        let mut expected: BTreeSet<String> =
            others.iter().map(|provider| (*provider).to_string()).collect();
        expected.insert(BUILT_IN_PROVIDER.to_string());
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the built-in provider beside {expected:?}, got {reported:?}"
        );

        assert_published_order(&format!("UpdatePolicyEngine, {case}"), &updated);

        let read = settled(&router, region, &id).await;
        assert_published_order(&format!("GetPolicyEngine after {case}"), &read);

        let listed = ok(&router, "GET", "/policy-engines?maxResults=100", region, None).await;
        let entry = listed
            .pointer("/policyEngines")
            .and_then(Value::as_array)
            .and_then(|engines| {
                engines
                    .iter()
                    .find(|entry| entry.get("policyEngineId").and_then(Value::as_str) == Some(&id))
            })
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the page holds no such engine, got {listed}"));
        for (capability, published) in PUBLISHED_CATALOGUE {
            let case = format!("{case} / {capability}");
            let in_page = reported_required(&case, &entry, capability);
            let single = reported_required(&case, &read, capability);
            assert_eq!(
                in_page, single,
                "case {case:?}: expected the listing entry and the read of the same engine to \
                 agree, got {in_page:?} and {single:?}"
            );
            assert_eq!(
                in_page, published,
                "case {case:?}: expected the published field order {published:?}, got {in_page:?}"
            );
        }
    }
}
