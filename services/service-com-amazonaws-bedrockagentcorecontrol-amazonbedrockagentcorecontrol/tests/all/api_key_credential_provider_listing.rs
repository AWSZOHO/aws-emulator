// SPDX-License-Identifier: CC0-1.0

//! `ListApiKeyCredentialProviders` — what this account's token vault holds, reported
//! from the records the creates and deletes beside it wrote.
//!
//! THE RULE UNDER TEST: the listing reports exactly the API key credential providers
//! this account holds, each as the members its own item shape declares (the name, the
//! provider's ARN and the two instants — `smithy_query(query="shape",
//! shape="ApiKeyCredentialProviderItem")`) and off the same record every read of that
//! provider answers from, in ascending `name` order, at most `maxResults` per page —
//! the modelled range 1..100, defaulting to 10 — handing back an opaque `nextToken`
//! exactly while providers are left over, which resumes strictly after the one the
//! page ended on; a `nextToken` outside the codec this service issues is the modelled
//! HTTP 400 `ValidationException` carrying this plane's fixed sentence for an invalid
//! pagination token — the same sentence the OAuth2 credential-provider listing of the
//! same vault answers — rather than a page, and the
//! listing itself writes nothing, so what it reports changes only when a create or a
//! delete changes the store.
//!
//! The rows span what the rule generalises over: how many providers the account holds
//! (none, one, several), the shape of the names it holds them under (the shortest and
//! the longest `CredentialProviderName` admits, both letter cases, digits, hyphen and
//! underscore) and the order they were created in, the page size (each published bound
//! of `maxResults`, one past each, and sizes below, at and above the number held), the
//! form of the `nextToken` (none, one this service issued, several it never did), and
//! whether another credential-provider plane of the same vault holds a name too.
//!
//! Secrets Manager is mounted beside this service on ONE engine — the shape
//! `core/router/src/lib.rs` mounts them in — because a managed provider's API key is
//! stored in a real secret there, so a create only succeeds with it answering.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-west-2";

/// The published bounds of `maxResults` (`MaxResults`, range 1..100, default 10,
/// from `smithy_query(query="operation",
/// operation="ListApiKeyCredentialProviders")`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The longest name `CredentialProviderName` admits (length 1..128, pattern
/// `^[a-zA-Z0-9\-_]+$`).
const MAX_PROVIDER_NAME_LEN: usize = 128;

/// The members `ApiKeyCredentialProviderItem` declares, which are what one entry of a
/// page carries — and no more, the item shape declaring no secret member at all.
const ITEM_MEMBERS: [&str; 4] = [
    "name",
    "credentialProviderArn",
    "createdTime",
    "lastUpdatedTime",
];

/// The emulator the rows run against: this control plane and Secrets Manager beside it
/// on the one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// POST one `restJson1` operation of this service, signed for [`REGION`].
    async fn post(&self, uri: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("authorization", authorization)
            .header("host", "bedrock-agentcore-control.amazonaws.com")
            .header("content-type", "application/json")
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create one API key credential provider whose key the service manages, and
    /// assert the create was served — the rows below are about the LISTING, so a
    /// failed setup must not read as a listing defect.
    async fn given_provider(&self, name: &str) {
        let (status, created) = self
            .post(
                "/identities/CreateApiKeyCredentialProvider",
                &json!({"name": name, "apiKey": "a-key"}),
            )
            .await;
        assert_eq!(
            status, 201,
            "setup: the provider {name:?} must be created, got {status} ({created})"
        );
    }

    async fn get_provider(&self, name: &str) -> (u16, Value) {
        self.post(
            "/identities/GetApiKeyCredentialProvider",
            &json!({"name": name}),
        )
        .await
    }

    async fn delete_provider(&self, name: &str) -> (u16, Value) {
        self.post(
            "/identities/DeleteApiKeyCredentialProvider",
            &json!({"name": name}),
        )
        .await
    }

    /// `ListApiKeyCredentialProviders` with the page size and resume token the row
    /// names, both carried in the payload as the model binds them.
    async fn list(&self, max_results: Option<i64>, next_token: Option<&str>) -> (u16, Value) {
        let mut body = json!({});
        if let Some(max_results) = max_results {
            body["maxResults"] = json!(max_results);
        }
        if let Some(token) = next_token {
            body["nextToken"] = json!(token);
        }
        self.post("/identities/ListApiKeyCredentialProviders", &body)
            .await
    }
}

/// The error code `restJson1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The whole of the sentence a credential-provider listing of this token vault
/// answers for a pagination token it did not issue. Written out rather than
/// computed, so the expectation pins the words a caller reads.
const INVALID_PAGINATION_TOKEN: &str = "Pagination token is invalid";

/// The `message` a refusal carries.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The entries of one page.
fn items(body: &Value) -> Vec<Value> {
    body.get("credentialProviders")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The names one page reports, in the order it reported them.
fn listed_names(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Walk the listing from its first page to its last at `page_size`, following each
/// `nextToken`, and return the names in page order together with how many pages it
/// took.
async fn walk(emulator: &Emulator, case: &str, page_size: Option<i64>) -> (Vec<String>, usize) {
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let (status, page) = emulator.list(page_size, token.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {case:?} (page {pages}): expected HTTP 200, got {status} ({page})"
        );
        let names = listed_names(&page);
        if let Some(limit) = page_size {
            assert!(
                i64::try_from(names.len()).unwrap_or(i64::MAX) <= limit,
                "case {case:?} (page {pages}): a page holds at most {limit} entries, got {} \
                 ({page})",
                names.len()
            );
        }
        walked.extend(names);
        pages += 1;
        assert!(
            pages <= walked.len() + 2,
            "case {case:?}: the walk must terminate, got {pages} pages and {walked:?}"
        );
        match page["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    (walked, pages)
}

/// An account holding no providers lists an empty page: `credentialProviders` is
/// `@required`, so it is present and empty, and nothing is left over to resume from.
#[tokio::test]
async fn an_account_holding_no_providers_lists_an_empty_page() {
    let emulator = Emulator::new();

    for (case, max_results) in [
        ("no maxResults at all", None),
        ("the smallest page the model admits", Some(MAX_RESULTS_MIN)),
        ("the largest page the model admits", Some(MAX_RESULTS_MAX)),
    ] {
        let (status, listed) = emulator.list(max_results, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListApiKeyCredentialProviders, got {status} \
             ({listed})"
        );
        assert_eq!(
            listed["credentialProviders"],
            json!([]),
            "case {case:?}: expected the required credentialProviders present and empty, got {}",
            listed["credentialProviders"]
        );
        assert!(
            listed["nextToken"].is_null(),
            "case {case:?}: an empty listing carries no nextToken, got {}",
            listed["nextToken"]
        );
    }
}

/// Every held provider is reported once, in ascending `name` order whatever order the
/// creates came in, and each entry carries exactly the members the item shape declares
/// with the values the read of that same provider answers with.
#[tokio::test]
async fn the_listing_reports_every_held_provider_from_its_own_record() {
    let emulator = Emulator::new();

    // The names span what the rule generalises over: the shortest and the longest
    // `CredentialProviderName` admits, both letter cases, digits, hyphen and
    // underscore — created deliberately out of ascending order.
    let longest = "z".repeat(MAX_PROVIDER_NAME_LEN);
    let created_in_this_order: Vec<String> = vec![
        "zeta-provider".to_string(),
        "A".to_string(),
        longest.clone(),
        "alpha_provider_2".to_string(),
        "a".to_string(),
        "Provider-9".to_string(),
    ];
    for name in &created_in_this_order {
        emulator.given_provider(name).await;
    }
    assert_eq!(
        longest.len(),
        MAX_PROVIDER_NAME_LEN,
        "the longest-name row must be exactly the modelled maximum, got {}",
        longest.len()
    );

    let mut expected = created_in_this_order.clone();
    expected.sort();

    let (status, listed) = emulator.list(Some(MAX_RESULTS_MAX), None).await;
    assert_eq!(
        status, 200,
        "case \"every held provider\": expected HTTP 200, got {status} ({listed})"
    );
    assert_eq!(
        listed_names(&listed),
        expected,
        "case \"every held provider\": expected the held names in ascending order, got {}",
        listed["credentialProviders"]
    );
    assert!(
        listed["nextToken"].is_null(),
        "case \"every held provider\": a page holding every provider carries no nextToken, got {}",
        listed["nextToken"]
    );

    for item in items(&listed) {
        let name = item["name"].as_str().unwrap_or_default().to_string();
        let members: Vec<String> = item
            .as_object()
            .map(|entries| entries.keys().cloned().collect())
            .unwrap_or_default();
        for member in ITEM_MEMBERS {
            assert!(
                item.get(member).is_some_and(|value| !value.is_null()),
                "case {name:?}: expected the required {member} on the entry, got {item}"
            );
        }
        assert_eq!(
            members.len(),
            ITEM_MEMBERS.len(),
            "case {name:?}: the entry carries exactly the members the item shape declares \
             ({ITEM_MEMBERS:?}), got {item}"
        );

        let (status, fetched) = emulator.get_provider(&name).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 from GetApiKeyCredentialProvider, got {status} \
             ({fetched})"
        );
        for member in ITEM_MEMBERS {
            assert_eq!(
                item.get(member).cloned().unwrap_or(Value::Null),
                fetched.get(member).cloned().unwrap_or(Value::Null),
                "case {name:?}: the entry's {member} must be what the read of that provider \
                 reports ({}), got {}",
                fetched.get(member).cloned().unwrap_or(Value::Null),
                item.get(member).cloned().unwrap_or(Value::Null)
            );
        }
    }
}

/// A page holds at most `maxResults` entries and the `nextToken` it hands back resumes
/// exactly where it ended: for every page size, walking the pages reports each provider
/// once, in the order the single whole listing reports them.
#[tokio::test]
async fn pages_hold_at_most_max_results_entries_and_resume_where_they_ended() {
    let emulator = Emulator::new();

    let names = [
        "pagedA", "pagedB", "pagedC", "pagedD", "pagedE", "pagedF", "pagedG",
    ];
    for name in names {
        emulator.given_provider(name).await;
    }

    let (status, whole) = emulator.list(Some(MAX_RESULTS_MAX), None).await;
    assert_eq!(
        status, 200,
        "case \"the whole listing\": expected HTTP 200, got {status} ({whole})"
    );
    let expected = listed_names(&whole);
    assert_eq!(
        expected.len(),
        names.len(),
        "case \"the whole listing\": expected {} providers, got {} ({whole})",
        names.len(),
        expected.len()
    );

    // One row per page size: below, equal to and above the number of providers held, so
    // a page that leaves some over, one that ends exactly on the last provider and one
    // that holds them all are each walked — plus the published bounds themselves and the
    // size a request naming none asks for.
    for page_size in [
        None,
        Some(MAX_RESULTS_MIN),
        Some(2),
        Some(3),
        Some(6),
        Some(7),
        Some(8),
        Some(MAX_RESULTS_MAX),
    ] {
        let case = format!("maxResults={page_size:?}");
        let (walked, pages) = walk(&emulator, &case, page_size).await;
        assert_eq!(
            walked, expected,
            "case {case:?}: the pages must concatenate to the whole listing {expected:?}, got \
             {walked:?}"
        );
        assert!(
            pages >= 1,
            "case {case:?}: a walk answers at least one page, got {pages}"
        );
    }
}

/// `maxResults` outside its published range is refused at the boundary with the modelled
/// 400, and each published bound itself is served.
#[tokio::test]
async fn max_results_outside_the_published_range_is_refused() {
    let emulator = Emulator::new();
    emulator.given_provider("boundedProvider").await;

    // (case, maxResults, expected status)
    let rows: [(&str, i64, u16); 4] = [
        ("one below the published minimum", MAX_RESULTS_MIN - 1, 400),
        ("the published minimum", MAX_RESULTS_MIN, 200),
        ("the published maximum", MAX_RESULTS_MAX, 200),
        ("one above the published maximum", MAX_RESULTS_MAX + 1, 400),
    ];

    for (case, max_results, expected_status) in rows {
        let (status, answered) = emulator.list(Some(max_results), None).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for maxResults={max_results}, got \
             {status} ({answered})"
        );
        if expected_status == 200 {
            assert_eq!(
                listed_names(&answered),
                vec!["boundedProvider".to_string()],
                "case {case:?}: expected the one provider held, got {answered}"
            );
        } else {
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {} ({answered})",
                error_code(&answered)
            );
        }
    }
}

/// A `nextToken` this service did not issue is the modelled 400 naming that member,
/// while one it DID issue resumes the walk, and one that resumes past every stored
/// provider is an empty page rather than a refusal.
#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    emulator.given_provider("tokenProviderA").await;
    emulator.given_provider("tokenProviderB").await;

    for (case, token) in [
        ("a word outside the token's alphabet", "notatoken"),
        ("a pair of characters outside it", "zz"),
        ("a token truncated to an odd length", "616"),
    ] {
        let (status, answered) = emulator.list(None, Some(token)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for nextToken={token:?}, got {status} ({answered})"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {} ({answered})",
            error_code(&answered)
        );
        assert_eq!(
            message(&answered),
            INVALID_PAGINATION_TOKEN,
            "case {case:?}: expected the plane's fixed sentence, got {answered}"
        );
        assert!(
            !message(&answered).contains(token),
            "case {case:?}: nothing of the token is echoed back, got {answered}"
        );
        assert_eq!(
            answered["fieldList"][0]["name"],
            json!("nextToken"),
            "case {case:?}: expected the refusal to name nextToken, got {}",
            answered["fieldList"]
        );

        // The OAuth2 credential-provider listing of the same vault refuses such a
        // token in the same sentence: the plane words it once.
        let (status, oauth2) = emulator
            .post(
                "/identities/ListOauth2CredentialProviders",
                &json!({"nextToken": token}),
            )
            .await;
        assert_eq!(
            (status, error_code(&oauth2), message(&oauth2)),
            (
                400,
                "ValidationException".to_string(),
                INVALID_PAGINATION_TOKEN.to_string()
            ),
            "case {case:?} on the OAuth2 listing of the same vault: expected the same refusal, \
             got {status} ({oauth2})"
        );
    }

    // The token the first page hands back resumes strictly after the provider that page
    // ended on, so the two providers are reported once each across the two pages.
    let (status, page) = emulator.list(Some(1), None).await;
    assert_eq!(
        status, 200,
        "case \"the first page\": expected HTTP 200, got {status} ({page})"
    );
    let token = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"the first page\": expected a nextToken, got {page}"))
        .to_string();
    let (status, resumed) = emulator.list(Some(1), Some(&token)).await;
    assert_eq!(
        status, 200,
        "case \"the resumed page\": expected HTTP 200, got {status} ({resumed})"
    );
    let mut walked = listed_names(&page);
    walked.extend(listed_names(&resumed));
    assert_eq!(
        walked,
        vec!["tokenProviderA".to_string(), "tokenProviderB".to_string()],
        "case \"the resumed page\": expected the two providers once each, got {walked:?}"
    );
    assert!(
        resumed["nextToken"].is_null(),
        "case \"the resumed page\": nothing is left over, so no nextToken, got {}",
        resumed["nextToken"]
    );

    // A token of the codec this service issues that resumes past every stored provider
    // is served as the empty page it describes: `7a` is "z", which sorts after both.
    let (status, beyond) = emulator.list(None, Some("7a")).await;
    assert_eq!(
        (status, listed_names(&beyond), beyond["nextToken"].clone()),
        (200, Vec::new(), Value::Null),
        "case \"a token that resumes past every stored provider\": expected an empty page, got \
         {status} ({beyond})"
    );
}

/// The listing is a report of the store: it tracks what the creates and the deletes
/// beside it wrote, reports nothing of the OAuth2 plane of the same vault, and changes
/// nothing itself — two successive listings of an untouched account answer alike.
#[tokio::test]
async fn the_listing_tracks_creates_and_deletes_and_writes_nothing() {
    let emulator = Emulator::new();

    let (status, empty) = emulator.list(None, None).await;
    assert_eq!(
        (status, listed_names(&empty)),
        (200, Vec::new()),
        "case \"before any create\": expected an empty page, got {status} ({empty})"
    );

    for name in ["trackedA", "trackedB", "trackedC"] {
        emulator.given_provider(name).await;
    }

    // A provider of ANOTHER credential-provider plane of the same token vault, which
    // this listing reports nothing of: each plane lists its own.
    let (status, created) = emulator
        .post(
            "/identities/CreateOauth2CredentialProvider",
            &json!({
                "name": "trackedOauth2",
                "credentialProviderVendor": "CustomOauth2",
                "oauth2ProviderConfigInput": {"customOauth2ProviderConfig": {
                    "oauthDiscovery": {"discoveryUrl":
                        "https://auth.example.com/.well-known/openid-configuration"},
                    "clientId": "a-client",
                    "clientSecret": "a-secret",
                }},
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "setup: the OAuth2 provider the isolation row needs must be created, got {status} \
         ({created})"
    );

    let after_creates = vec![
        "trackedA".to_string(),
        "trackedB".to_string(),
        "trackedC".to_string(),
    ];
    let (status, listed) = emulator.list(None, None).await;
    assert_eq!(
        (status, listed_names(&listed)),
        (200, after_creates.clone()),
        "case \"after the creates\": expected the three API key providers alone, got {status} \
         ({listed})"
    );

    // Reading the listing again changes nothing a later caller sees.
    let (status, again) = emulator.list(None, None).await;
    assert_eq!(
        (status, listed_names(&again)),
        (200, after_creates),
        "case \"a second listing of an untouched account\": expected the same page, got {status} \
         ({again})"
    );

    let (status, deleted) = emulator.delete_provider("trackedB").await;
    assert_eq!(
        status, 204,
        "case \"the delete\": expected HTTP 204, got {status} ({deleted})"
    );

    let (status, listed) = emulator.list(None, None).await;
    assert_eq!(
        (status, listed_names(&listed)),
        (200, vec!["trackedA".to_string(), "trackedC".to_string()]),
        "case \"after the delete\": expected the retired provider gone, got {status} ({listed})"
    );

    // The OAuth2 plane still holds its own, which is what makes the absence above an
    // isolation of the planes rather than an empty vault.
    let (status, oauth2) = emulator
        .post("/identities/ListOauth2CredentialProviders", &json!({}))
        .await;
    assert_eq!(
        (status, oauth2["credentialProviders"][0]["name"].clone()),
        (200, json!("trackedOauth2")),
        "case \"the other plane\": expected its own provider still listed, got {status} \
         ({oauth2})"
    );
}
