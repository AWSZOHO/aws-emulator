// SPDX-License-Identifier: CC0-1.0

//! The application-provider catalog's PUBLISHED icons, end to end over the `awsJson1_1`
//! wire: `ListApplicationProviders` and `DescribeApplicationProvider` report where a client
//! fetches an entry's portal icon, and this emulator answers that fetch.
//!
//! The rules under test:
//!
//! 1. EVERY entry of the published catalog reports a `DisplayData$IconUrl`, and it is the
//!    address of the icon of that entry's OWN asset on the endpoint THIS emulator answers
//!    requests at:
//!    `<endpoint>/_aws/sso-application-provider-icon/app-<asset id>/icons/default.png`, where
//!    everything but the asset segment is fixed text. The member's modelled bounds hold
//!    (`smithy_query(query="shape", shape="DisplayData")` — `DisplayName` 1..100, `IconUrl`
//!    1..768 matching `^(http|https)://.*$`, `Description` 1..128), and both provider reads
//!    report the same address for one entry.
//! 2. The published address is an address this emulator SERVES: a client that follows it with
//!    the credential every call of this service carries is answered the entry's own icon as a
//!    real `image/png`, the same image on every fetch — while an address naming an asset the
//!    catalog publishes no icon under, and a method this plane does not serve, are not served
//!    at all, and a fetch carrying NO credential is refused by the emulator's own front door,
//!    exactly as a modelled operation of this service is.
//! 3. Two entries differ in the asset segment alone, an entry whose asset id a recorded
//!    address names is published under THAT id, and an entry's address is the same on every
//!    read: the asset is the catalog's data, not something a read invents.
//! 4. The catalog is published in its OWN order, and the enumeration reports it in that
//!    order: the entry at a given position is the same entry on every call, and the
//!    discover-then-inspect flow — enumerate, then describe the ARN the enumeration
//!    reported — comes back with THAT entry, member for member, through the one projection
//!    both reads share.
//!
//! The tables span what the rules generalise over: every entry of the catalogue (read from
//! the crate so the test tracks it rather than restating it), entries whose asset id a
//! recorded address names and entries it does not, both id forms (`catalog/<Name>` and a
//! service slug), the positions a client picks an entry by (the head of the catalogue and the
//! last entry of a page), and entries the recorded cases cite (`custom`, `catalog/Statuspage`,
//! `glue`, `athena`) beside entries they do not (`catalog/Buildkite`, `catalog/Zoom`).
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so the modelled constraints and
//! the `X-Amz-Target` routing are exercised rather than bypassed. The harness is the one
//! `ssoadmin_permission_sets.rs` owns.

use serde_json::{json, Value};
use service_com_amazonaws_ssoadmin_swbexternalservice::state;
use smithy_server_runtime::{MultiServiceRouter, UNSERVED_URL_BASE};

use crate::ssoadmin_permission_sets::{call, router, TEST_REGION};

/// The members a listed entry and a described provider must agree on: one catalog, two
/// projections.
const PROVIDER_MEMBERS: &[&str] = &[
    "ApplicationProviderArn",
    "FederationProtocol",
    "DisplayData",
    "ResourceServerConfig",
];

/// The first eight bytes of every PNG file, so "an image" is the file format the address
/// names rather than any bytes at all.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// The HEAD of the published catalog: the ARN id of each entry, in the order IAM Identity
/// Center publishes them, with the asset id the RECORDED catalog publishes that entry's portal
/// icon under where a recorded address names one and `None` where none does.
///
/// SOURCE: recorded behavior — the model carries no catalog at all
/// (`smithy_query(query="shape",shape="ApplicationProviderArn")` is a pattern and
/// `ApplicationProvider` only the per-entry structure), so the membership, the order and
/// each entry's asset id are the service's own published data; these are the entries the
/// recorded `ListApplicationProviders` page reports first. Every entry publishes an icon, so
/// an entry no recorded address names is published under the asset this emulator derives from
/// the entry's own id.
const PUBLISHED_HEAD: &[(&str, Option<&str>)] = &[
    ("catalog/Statuspage", Some("d77638588eff9057")),
    ("catalog/DuoNetworkGateway", Some("d26e3c96d66ddb5c")),
    ("catalog/DruvaInSync", Some("8a46821382494630")),
    ("glue", Some("f6f06139684c6ff5")),
    ("catalog/AdobeConnect", Some("8169e7e8bc808e26")),
    ("catalog/CMNTY", Some("f30329fdb4bfce81")),
    ("catalog/Dmarcian", Some("e033e0abe6cf11d2")),
    ("catalog/Buildkite", None),
    ("athena", Some("ef2b73498322a6ec")),
    ("catalog/Jamf", Some("6609afc77952eb2a")),
    ("codewhisperer", Some("2c5d6d7f36b1cdfa")),
];

/// The access scopes the published catalog reports on an entry's resource server:
/// `(provider id, scope name, DetailedTitle, LongDescription)`.
///
/// SOURCE: recorded behavior — a scope's consent text is published per scope (the model
/// gives `ResourceServerScopeDetails` only the two 1..128 members:
/// `smithy_query(query="shape",shape="ResourceServerScopeDetails")`), and these are the
/// texts the recorded catalog reports for these two scopes.
const PUBLISHED_SCOPES: &[(&str, &str, &str, &str)] = &[
    (
        "athena",
        "athena:workgroup:read_write",
        "Details on make workgroup related request to Amazon Athena",
        "Read/Write action to the Amazon Athena WorkGroup",
    ),
    (
        "glue",
        "glue:read_write",
        "Permission to propagate trusted user-identity to Glue",
        "Enable trusted-identity propagation support in Glue",
    ),
];

/// The ARN of the built-in provider `id` in the partition the emulator serves.
fn provider_arn(id: &str) -> String {
    format!("arn:aws:sso::aws:applicationProvider/{id}")
}

/// The address the catalog publishes the icon of `asset_id` at, stated from the published
/// form's own fixed parts and the entry's asset — so the expectation is that form and not the
/// crate's builder compared against itself.
///
/// The authority is the endpoint a request that names no host of its own reaches: an emulator
/// served on no port, which is what `ctx.endpoint()` answers these in-process calls
/// (`smithy_server_runtime::UNSERVED_URL_BASE`).
pub(crate) fn published_icon_url(asset_id: &str) -> String {
    format!("{UNSERVED_URL_BASE}/_aws/sso-application-provider-icon/app-{asset_id}/icons/default.png")
}

/// Assert that `url` is that address, inside the member's modelled bounds.
pub(crate) fn assert_published_icon_address(case: &str, url: &str, asset_id: &str) {
    let expected = published_icon_url(asset_id);
    assert_eq!(
        url, expected,
        "case {case:?}: expected the icon of asset {asset_id:?} at {expected:?}, got {url:?}"
    );
    assert!(
        (1..=768).contains(&url.chars().count()) && url.starts_with("https://"),
        "case {case:?}: an IconUrl is 1..768 characters matching ^(http|https)://.*$, got \
         {url:?}"
    );
}

/// The same assertion over the address the entry `provider` published.
pub(crate) fn assert_entry_icon_address(
    case: &str,
    url: &str,
    provider: &state::BuiltInApplicationProvider,
) {
    assert_published_icon_address(case, url, &provider.icon_asset_id());
}

/// What a fetch of a published address answered: the status, the media type and the bytes.
struct Fetched {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

/// Follow a published icon address the way a CLIENT of this service does: the method on the
/// URL exactly as the catalog published it, carrying the same SigV4 credential scope every
/// other call of this harness carries — the address is an unsigned address of this emulator,
/// so a client sends a normally signed request to it and the framework verifies its caller
/// before the route runs.
async fn fetch(router: &MultiServiceRouter, method: &str, url: &str) -> Fetched {
    let request = http::Request::builder()
        .method(method)
        .uri(url)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{TEST_REGION}/sso/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    Fetched {
        status: response.status().as_u16(),
        content_type: header("content-type"),
        body: response.body().to_vec(),
    }
}

/// The same fetch with NO credential of any kind — the request a caller that holds none makes.
///
/// The `Host` header is the endpoint this service is addressed at, which is what routes a
/// request that carries no credential scope to this service at all: without it such a request
/// names no service and is refused for that reason instead of for want of a credential, which
/// is not what the case is about.
async fn fetch_unsigned(router: &MultiServiceRouter, method: &str, url: &str) -> Fetched {
    let request = http::Request::builder()
        .method(method)
        .uri(url)
        .header("host", format!("sso.{TEST_REGION}.amazonaws.com"))
        .body(bytes::Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    Fetched {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: response.body().to_vec(),
    }
}

/// One `DescribeApplicationProvider` call: `(status, body)`.
async fn describe(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "DescribeApplicationProvider",
        &json!({"ApplicationProviderArn": arn}),
    )
    .await
}

/// One page of `ListApplicationProviders`, `MaxResults` entries at a time when one is
/// named.
async fn list_page(router: &MultiServiceRouter, max_results: Option<i64>) -> Vec<Value> {
    let mut request = json!({});
    if let Some(size) = max_results {
        request["MaxResults"] = json!(size);
    }
    let (status, body) = call(router, "ListApplicationProviders", &request).await;
    assert_eq!(
        status, 200,
        "case {max_results:?}: ListApplicationProviders expected 200, got {status} {body}"
    );
    body["ApplicationProviders"]
        .as_array()
        .unwrap_or_else(|| panic!("case {max_results:?}: no ApplicationProviders in {body}"))
        .clone()
}

/// Every entry of the catalog, by paging the enumeration to its end.
async fn list_all(router: &MultiServiceRouter) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(token) = next_token.as_deref() {
            request["NextToken"] = json!(token);
        }
        let (status, body) = call(router, "ListApplicationProviders", &request).await;
        assert_eq!(
            status, 200,
            "ListApplicationProviders expected 200, got {status} {body}"
        );
        entries.extend(
            body["ApplicationProviders"]
                .as_array()
                .unwrap_or_else(|| panic!("no ApplicationProviders in {body}"))
                .iter()
                .cloned(),
        );
        assert!(
            entries.len() <= state::BUILT_IN_APPLICATION_PROVIDERS.len(),
            "paging must not report more than the catalog, got {} entries",
            entries.len()
        );
        match body["NextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }
    entries
}

/// RULE 1 — over EVERY entry of the catalog, on both reads: `IconUrl` is the address of the
/// icon of the entry's own asset on the endpoint this emulator answers requests at, inside the
/// member's modelled bounds.
#[tokio::test]
async fn every_entry_reports_the_icon_of_its_own_asset() {
    let router = router();
    let listed = list_all(&router).await;
    let mut recorded_asset_ids = 0usize;
    let mut derived_asset_ids = 0usize;

    for provider in state::BUILT_IN_APPLICATION_PROVIDERS {
        let case = provider.id;
        let arn = provider_arn(case);
        let entry = listed
            .iter()
            .find(|entry| entry["ApplicationProviderArn"].as_str() == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the enumeration must list {arn}"));
        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeApplicationProvider expected 200, got {status} {described}"
        );

        match provider.recorded_icon_asset_id {
            Some(_) => recorded_asset_ids += 1,
            None => derived_asset_ids += 1,
        }
        for (read, display_data) in [
            ("listed", &entry["DisplayData"]),
            ("described", &described["DisplayData"]),
        ] {
            let case = format!("{case} {read}");
            let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
            });
            assert_entry_icon_address(&case, icon_url, provider);
            // Whatever the icon, the rest of the display data is the record's own.
            assert_eq!(
                display_data["DisplayName"].as_str(),
                Some(provider.display_name),
                "case {case:?}: expected DisplayName {:?}, got {display_data}",
                provider.display_name
            );
            assert_eq!(
                display_data["Description"].as_str(),
                Some(provider.description().as_str()),
                "case {case:?}: expected Description {:?}, got {display_data}",
                provider.description()
            );
        }
    }

    // The table really did span both kinds of entry.
    for (case, covered) in [
        ("a recorded asset id", recorded_asset_ids),
        ("a derived asset id", derived_asset_ids),
    ] {
        assert!(
            covered > 0,
            "case {case:?}: the catalog must hold at least one such entry for the rule to be \
             observable, got {covered}"
        );
    }
}

/// RULE 2 — the address every entry publishes is one this emulator SERVES: a fetch of it
/// carrying this service's own credential answers that entry's own icon as a real PNG, while an
/// address this emulator did not publish is not served at all.
///
/// The rows are the entries the recorded cases cite and entries they do not, both id forms,
/// and entries with a recorded and with a derived asset id — plus the fetches a client can
/// make of one published address: the address as published, twice, the same path with an asset
/// no entry publishes, and a method the plane does not serve.
#[tokio::test]
async fn a_published_icon_address_is_served_by_this_emulator() {
    let router = router();
    let mut images: Vec<Vec<u8>> = Vec::new();

    for id in [
        "custom",
        "catalog/Statuspage",
        "glue",
        "athena",
        "catalog/AdobeConnect",
        "catalog/Zoom",
    ] {
        let arn = provider_arn(id);
        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {id:?}: DescribeApplicationProvider expected 200, got {status} {described}"
        );
        let url = described["DisplayData"]["IconUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {id:?}: expected a reported IconUrl, got {described}"))
            .to_string();

        let fetched = fetch(&router, "GET", &url).await;
        assert_eq!(
            fetched.status, 200,
            "case {id:?}: following {url:?} expected HTTP 200, got {} {:?}",
            fetched.status,
            String::from_utf8_lossy(&fetched.body)
        );
        assert_eq!(
            fetched.content_type, "image/png",
            "case {id:?}: expected the icon served as image/png, got {:?}",
            fetched.content_type
        );
        assert!(
            fetched.body.starts_with(&PNG_SIGNATURE),
            "case {id:?}: expected PNG bytes at {url:?}, got {} bytes starting {:?}",
            fetched.body.len(),
            fetched.body.get(..PNG_SIGNATURE.len())
        );
        assert!(
            !images.contains(&fetched.body),
            "case {id:?}: every entry must serve an icon of its own, got the same image twice"
        );
        // The same address serves the same image on every fetch: nothing about the image
        // depends on the request or the clock.
        let again = fetch(&router, "GET", &url).await;
        assert_eq!(
            again.body, fetched.body,
            "case {id:?}: two fetches of {url:?} must serve the identical image"
        );
        images.push(fetched.body.clone());

        // The same path with an ASSET no entry of the catalog publishes an icon under is not
        // served: only an address this service published names anything.
        let unpublished = url.replacen(
            &format!("app-{}", state::built_in_application_provider(&arn)
                .unwrap_or_else(|| panic!("case {id:?}: the catalog must hold {id}"))
                .icon_asset_id()),
            "app-00000000000000ff",
            1,
        );
        let refused = fetch(&router, "GET", &unpublished).await;
        assert_ne!(
            refused.status, 200,
            "case {id:?}: {unpublished:?} names an asset the catalog publishes no icon under \
             and must not be served, got {} {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            !refused.body.starts_with(&PNG_SIGNATURE),
            "case {id:?}: {unpublished:?} must serve no image, got {} bytes",
            refused.body.len()
        );

        // The published address on a method this plane does not serve is not served either.
        let other_method = fetch(&router, "DELETE", &url).await;
        assert_ne!(
            other_method.status, 200,
            "case {id:?}: DELETE {url:?} must not be served, got {}",
            other_method.status
        );
        assert!(
            !other_method.body.starts_with(&PNG_SIGNATURE),
            "case {id:?}: DELETE {url:?} must serve no image"
        );
    }
}

/// RULE 2's other half — the icon is served through the emulator's own FRONT DOOR: with request
/// authentication on (what the emulator serves with), a fetch of a published icon address that
/// carries no credential is refused `403 AccessDenied` by the framework before the route runs,
/// and serves no image — the icon path is no more reachable than any other surface of this
/// service.
#[tokio::test]
async fn an_unauthenticated_fetch_of_a_published_icon_address_is_refused() {
    // The address a read publishes, taken from the harness router (whose authentication is off
    // so the read itself can be made), and then fetched at the SAME address on a router that
    // authenticates every request, which is what the emulator does by default.
    let published = describe(&router(), &provider_arn("custom")).await.1["DisplayData"]
        ["IconUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("custom: expected a reported IconUrl"))
        .to_string();

    let mut guarded = MultiServiceRouter::new();
    // Request authentication ON — what the emulator serves with by default — so every surface
    // of this service, the published icon address included, is admitted only to a caller the
    // framework verifies.
    guarded.set_request_authentication(true);
    guarded.register_service(
        service_com_amazonaws_ssoadmin_swbexternalservice::EmulatedService::new(
            std::sync::Arc::new(engine::InMemoryEngine::new()),
        ),
    );

    // A fetch carrying NO credential is refused by the framework's own front door, before the
    // route that serves the icon runs: the status and code the emulator refuses an unsigned
    // caller with, not this service's own.
    let refused = fetch_unsigned(&guarded, "GET", &published).await;
    assert_eq!(
        refused.status, 403,
        "case \"the published icon address\": a fetch carrying no credential must be refused \
         403, got {} {:?}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );
    assert!(
        String::from_utf8_lossy(&refused.body).contains("AccessDenied"),
        "case \"the published icon address\": expected the framework's refusal of an unsigned \
         caller, got {:?}",
        String::from_utf8_lossy(&refused.body)
    );
    assert!(
        !refused.body.starts_with(&PNG_SIGNATURE),
        "case \"the published icon address\": a refused request must be served no image"
    );
    assert_ne!(
        refused.content_type, "image/png",
        "case \"the published icon address\": a refused request must be served no image"
    );
}

/// RULE 3 — the asset segment is the only part of an icon address that differs between two
/// entries, an entry whose asset id a recorded address names is published under THAT id, and
/// two reads report the identical addresses.
///
/// The rows are every entry of the catalogue, over the addresses the enumeration reports.
#[tokio::test]
async fn an_icon_address_differs_between_entries_in_its_asset_segment_alone() {
    let router = router();
    let listed = list_all(&router).await;
    let mut asset_ids: Vec<String> = Vec::new();

    for entry in &listed {
        let arn = entry["ApplicationProviderArn"].as_str().unwrap_or_default();
        let record = state::built_in_application_provider(arn)
            .unwrap_or_else(|| panic!("case {arn:?}: the catalog must hold {arn}"));
        let asset_id = record.icon_asset_id();
        let icon_url = entry["DisplayData"]["IconUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {arn:?}: expected a reported IconUrl, got {entry}"));
        assert_published_icon_address(arn, icon_url, &asset_id);
        assert!(
            icon_url.contains(&asset_id),
            "case {arn:?}: an entry must be published under its own asset, got {icon_url:?}"
        );
        // An entry whose asset a recorded address names is published under THAT asset.
        if let Some(recorded) = record.recorded_icon_asset_id {
            assert_eq!(
                asset_id, recorded,
                "case {arn:?}: expected the recorded asset id {recorded:?}, got {asset_id:?}"
            );
        }
        assert!(
            !asset_ids.contains(&asset_id),
            "case {arn:?}: every entry must be published under an asset of its own, got \
             {asset_id:?} twice"
        );
        asset_ids.push(asset_id);
    }

    assert!(
        asset_ids.len() > 1,
        "the catalogue must report more than one icon address for this rule to be observable, \
         got {}",
        asset_ids.len()
    );
    // Two reads report the identical addresses: the asset is the catalogue's data, not
    // something a read invents or composes from the request it answers.
    let again = list_all(&router).await;
    assert_eq!(
        listed, again,
        "two reads of the catalogue must report the identical icon addresses"
    );
}

/// RULE 1 + RULE 3 — the entries the recorded cases cite and entries they do not, described
/// one by one: each comes back with its own address, and a second describe of the same entry
/// reports the same thing.
///
/// The rows span both id forms, an Amazon Web Services managed provider, the custom provider
/// and pre-integrated catalog applications, and entries with a recorded and with a derived
/// asset id.
#[tokio::test]
async fn a_described_entry_reports_its_own_icon_address() {
    let router = router();
    let mut addresses: Vec<String> = Vec::new();
    let mut recorded = 0usize;
    let mut derived = 0usize;

    for id in [
        "custom",
        "catalog/Statuspage",
        "glue",
        "athena",
        "catalog/AdobeConnect",
        "catalog/Zoom",
    ] {
        let arn = provider_arn(id);
        let record = state::built_in_application_provider(&arn)
            .unwrap_or_else(|| panic!("case {id:?}: the catalog must hold {id}"));
        match record.recorded_icon_asset_id {
            Some(_) => recorded += 1,
            None => derived += 1,
        }

        let mut reported: Vec<String> = Vec::new();
        for read in ["first read", "second read"] {
            let (status, described) = describe(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {id:?} {read}: DescribeApplicationProvider expected 200, got {status} \
                 {described}"
            );
            for display_data in [
                &described["DisplayData"],
                &described["ApplicationProvider"]["DisplayData"],
            ] {
                let case = format!("{id} {read}");
                let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
                });
                assert_entry_icon_address(&case, icon_url, record);
                reported.push(icon_url.to_string());
            }
        }
        // Every projection of every read reported ONE address for this entry.
        assert!(
            reported.windows(2).all(|pair| pair[0] == pair[1]),
            "case {id:?}: every read must report the same address for one entry, got \
             {reported:?}"
        );
        let expected = reported
            .first()
            .unwrap_or_else(|| panic!("case {id:?}: expected a reported address"))
            .clone();

        assert!(
            !addresses.contains(&expected),
            "case {id:?}: each entry must report an address of its own, got {expected:?} twice"
        );
        addresses.push(expected);
    }

    for (case, covered) in [("a recorded asset id", recorded), ("a derived asset id", derived)] {
        assert!(
            covered > 0,
            "case {case:?}: the rows must cover at least one such entry, got {covered}"
        );
    }
}

/// RULE 4 — the enumeration reports the catalog in the catalog's own published order, and
/// describing the ARN a position reported comes back with THAT entry: the
/// discover-then-inspect flow. The rows are the positions a client picks an entry by.
#[tokio::test]
async fn a_listed_position_round_trips_through_describe() {
    let router = router();
    let catalog = state::BUILT_IN_APPLICATION_PROVIDERS;
    assert!(
        catalog.len() > 3,
        "the catalog must hold more than three entries for the position rows to differ"
    );

    // A page of the first entries, and a page of one: the position a client reads an entry
    // from must name the same entry whatever the page size.
    let head = list_page(&router, Some(6)).await;
    let single = list_page(&router, Some(1)).await;
    assert_eq!(
        single.first(),
        head.first(),
        "the first entry of the catalog is the same entry whatever the page size, got {:?} \
         vs {:?}",
        single.first(),
        head.first()
    );

    for (index, entry) in head.iter().enumerate() {
        let expected = &catalog[index];
        let arn = provider_arn(expected.id);
        assert_eq!(
            entry["ApplicationProviderArn"].as_str(),
            Some(arn.as_str()),
            "case {index}: the enumeration reports the catalog's own order, so position \
             {index} is {arn}, got {entry}"
        );

        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {index}: DescribeApplicationProvider expected 200, got {status} {described}"
        );
        for member in PROVIDER_MEMBERS {
            assert_eq!(
                entry[*member], described[*member],
                "case {index}: member {member} of the listed entry must be the described \
                 one, got {:?} vs {:?}",
                entry[*member], described[*member]
            );
        }
        assert_eq!(
            described["FederationProtocol"].as_str(),
            Some(expected.federation_protocol),
            "case {index}: expected the record's FederationProtocol {:?}, got {described}",
            expected.federation_protocol
        );
    }

    // Reading the catalog twice reports the identical order: the order is data, not
    // something a read imposes.
    let again = list_page(&router, Some(6)).await;
    assert_eq!(
        head, again,
        "two reads of the catalog must report the identical entries in the identical order"
    );
}

/// RULE 1 + RULE 4 over the PUBLISHED HEAD of the catalog: the enumeration reports those
/// entries first, in the published order, each under its own icon address — the recorded asset
/// id where a recorded address names one — and the describe of the same ARN reports the
/// identical display data.
///
/// The rows are [`PUBLISHED_HEAD`] — entries of both id forms, with a recorded and with a
/// derived asset id, including entries no recorded case of this fix cites
/// (`catalog/Statuspage`, `glue`, `catalog/Buildkite`) — plus the custom provider, which the
/// head does not hold and whose asset a recorded address names.
#[tokio::test]
async fn the_published_head_of_the_catalog_is_served_in_its_published_order() {
    let router = router();
    let listed = list_page(&router, Some(PUBLISHED_HEAD.len() as i64)).await;
    assert_eq!(
        listed.len(),
        PUBLISHED_HEAD.len(),
        "a page of {} must report that many entries, got {}",
        PUBLISHED_HEAD.len(),
        listed.len()
    );

    for (index, (id, recorded_asset_id)) in PUBLISHED_HEAD.iter().enumerate() {
        let case = format!("position {index} ({id})");
        let arn = provider_arn(id);
        assert_eq!(
            listed[index]["ApplicationProviderArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the published entry {arn}, got {}",
            listed[index]
        );
        let record = state::built_in_application_provider(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must hold {arn}"));
        assert_eq!(
            record.recorded_icon_asset_id, *recorded_asset_id,
            "case {case:?}: expected the recorded asset id {recorded_asset_id:?}, got {:?}",
            record.recorded_icon_asset_id
        );
        let expected_asset = match recorded_asset_id {
            // Where a recorded address names the entry's asset, the entry is published under
            // THAT asset.
            Some(asset_id) => (*asset_id).to_string(),
            None => record.icon_asset_id(),
        };
        for (read, display_data) in [
            ("listed", &listed[index]["DisplayData"]),
            ("described", &describe(&router, &arn).await.1["DisplayData"]),
        ] {
            let case = format!("{case} {read}");
            let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
            });
            assert_published_icon_address(&case, icon_url, &expected_asset);
        }
    }

    // The custom provider is not in the head and its asset a recorded address names: the rule
    // is the record's, not the position's.
    let arn = provider_arn("custom");
    let (status, described) = describe(&router, &arn).await;
    assert_eq!(status, 200, "custom: expected 200, got {status} {described}");
    let custom = state::built_in_application_provider(&arn)
        .expect("the catalog must hold the custom provider");
    assert_eq!(
        custom.recorded_icon_asset_id,
        Some("efbe0dd582ec4f87"),
        "custom: expected its recorded asset id, got {:?}",
        custom.recorded_icon_asset_id
    );
    assert_entry_icon_address(
        "custom",
        described["DisplayData"]["IconUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("custom: expected a reported IconUrl, got {described}")),
        custom,
    );
    assert_eq!(
        described["ApplicationProvider"]["DisplayData"]["IconUrl"],
        described["DisplayData"]["IconUrl"],
        "custom: the whole-provider structure must report the same address, got {described}"
    );
}

/// RULE — an entry's `ResourceServerConfig` reports the access scopes the catalog publishes
/// for it, each under the consent text the published catalog carries for that scope, on both
/// reads.
///
/// The rows are [`PUBLISHED_SCOPES`]: the Athena WorkGroup scope, whose published text is its
/// own, and the Glue propagation scope — an entry this fix's recorded cases do not cite —
/// whose text is the trusted identity propagation sentence.
#[tokio::test]
async fn a_published_access_scope_is_reported_with_its_published_consent_text() {
    let router = router();
    let listed = list_page(&router, Some(PUBLISHED_HEAD.len() as i64)).await;

    for (id, scope_name, detailed_title, long_description) in PUBLISHED_SCOPES {
        let arn = provider_arn(id);
        let entry = listed
            .iter()
            .find(|entry| entry["ApplicationProviderArn"].as_str() == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {id:?}: the head of the catalog must list {arn}"));
        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {id:?}: DescribeApplicationProvider expected 200, got {status} {described}"
        );

        let case = format!("{id} {scope_name}");
        for (read, config) in [
            ("listed", &entry["ResourceServerConfig"]),
            ("described", &described["ResourceServerConfig"]),
        ] {
            let details = &config["Scopes"][scope_name];
            for (member, expected) in [
                ("DetailedTitle", detailed_title),
                ("LongDescription", long_description),
            ] {
                assert_eq!(
                    details[member].as_str(),
                    Some(*expected),
                    "case {case:?} {read}: expected the scope's published {member} \
                     {expected:?}, got {config}"
                );
                assert!(
                    (1..=128).contains(&expected.chars().count()),
                    "case {case:?}: {member} is 1..128 characters, got {expected:?}"
                );
            }
        }
    }
}
