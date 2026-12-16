// SPDX-License-Identifier: CC0-1.0

//! What a `ListConfigurationSets` `NextToken` puts on the wire about the records it pages
//! over, driven end to end over the real `restJson1` router.
//!
//! RULE: where the position a continuation token resumes at is spelled as the NAME of a
//! stored record, the token carries that position sealed, so no stored name — and nothing
//! else of the record the position names — can be read out of a paging cursor by whoever
//! sees one, while the token still resumes the listing exactly after the page it was issued
//! for. (`service_common::page_tokens` states that rule and ships
//! `PageTokenKey::seal` for it; its `PageTokenKey::mint`, which authenticates a cursor
//! travelling in the clear, is what a position that is a number or an instant needs.)
//!
//! This listing's position is such a name: a page ends on a configuration set this store
//! holds and the next page resumes after it. So the suites below walk EVERY page boundary of
//! a collection and read each issued token back as bytes, asserting that neither the name the
//! page ended on nor any other stored name, nor the cursor layout declared in the source, is
//! in them — and, as the positive control in the same loop, that those same tokens walk the
//! whole collection.
//!
//! The rows differ along what the rule generalises over: the TEXT of the stored names (the
//! character classes the name shape admits, their length, names sharing a long prefix) and
//! the PAGE BOUND, which decides at which name each token is issued.
//!
//! The answer reader is the sibling `next_token_authentication` suite's, so every `NextToken`
//! suite drives the service through one front door.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

use crate::next_token_authentication::Answer;

/// The cursor layout declared in the handler's source (its `TOKEN_SCOPE` constant, without
/// the version digit): a label every cursor of this listing carries, which a token must
/// therefore not disclose either — a reader who finds it knows where the position begins.
const CURSOR_LABEL: &str = "pinpointsmsvoice:configuration-sets:";

/// The fewest characters a name in the table below is written in.
///
/// A sealed token is bytes no shorter run of which is distinguishable from any other, so a
/// one- or two-character name would turn up inside one by chance alone and the assertion
/// would be about luck rather than about disclosure. At this width the chance of a given
/// name appearing in a token of a few hundred bytes is below 2^-50, so finding one means the
/// token carries it.
const MIN_NAME_CHARACTERS: usize = 8;

/// The collections these suites page over, each named by what its names vary in.
///
/// Every row spans more than one page at the bounds driven below, so a token is issued at
/// each of its interior names; the names walk the classes
/// `WordCharactersWithDelimiters` admits
/// (`smithy_query(query="shape",shape="WordCharactersWithDelimiters",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`,
/// the shape `CreateConfigurationSetRequest$ConfigurationSetName` targets) rather than one
/// example of them.
const COLLECTIONS: &[(&str, &[&str])] = &[
    ("lowercase words", &["alpha-one", "bravo-two", "charlie-three"]),
    (
        "mixed case and digits",
        &["Config0001", "Config0002", "Config0003", "Config0004"],
    ),
    (
        "the delimiters the name shape admits",
        &["voice.events_2026", "voice-events.2027", "voice_events-2028"],
    ),
    (
        "a long name beside short ones",
        &[
            "aaaaaaaa",
            "a-very-long-configuration-set-name-for-voice-events-2026",
            "zzzzzzzz",
        ],
    ),
    (
        "names sharing a long prefix",
        &[
            "shared-prefix-alpha",
            "shared-prefix-beta",
            "shared-prefix-gamma",
        ],
    ),
];

/// The page bounds each collection is walked under, so a token is read back from every page
/// boundary a bound can put in it.
const PAGE_BOUNDS: &[usize] = &[1, 2];

/// The emulator under test: the service mounted on the production router over one engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    /// A fresh emulator holding `names`, each configuration set created over the wire.
    async fn with_stored_sets(case: &str, names: &[&str]) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Unsigned requests: signature verification is the framework's own concern and is
        // covered where it lives.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // These suites are about what the listing REPORTS, so the account holds the
        // entitlement this API's resource-scoped actions need; the entitlement itself is
        // pinned in `legacy_surface_authorization.rs`.
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        let harness = Self { router };
        for name in names {
            let answer = harness.create_set(name).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: creating {name:?} must answer 200, got {} {}",
                answer.status, answer.body
            );
        }
        harness
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://sms-voice.us-east-1.amazonaws.com{path}"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/sms-voice/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request must build");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer { status, body }
    }

    async fn create_set(&self, name: &str) -> Answer {
        self.call(
            "POST",
            "/v1/sms-voice/configuration-sets",
            Some(json!({ "ConfigurationSetName": name })),
        )
        .await
    }

    async fn list_sets(&self, query: &str) -> Answer {
        self.call(
            "GET",
            &format!("/v1/sms-voice/configuration-sets{query}"),
            None,
        )
        .await
    }
}

/// `names` in the order a listing reports them, which is the stored order of one region's
/// partition.
fn listing_order(names: &[&str]) -> Vec<String> {
    let mut ordered: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    ordered.sort();
    ordered
}

/// Where `needle` first occurs in `haystack`, if it does.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Assert that `token`, as issued for the page ending on `after`, discloses nothing of the
/// collection it pages over.
fn assert_token_discloses_nothing(case: &str, token: &str, after: &str, names: &[String]) {
    let bytes = ::hex::decode(token)
        .unwrap_or_else(|error| panic!("case {case:?}: an issued token is hexadecimal ({error})"));

    // The name the page ended on, every other stored name, and the cursor layout written
    // in the source: none of them is a run of bytes in the token, and none of them is text
    // in the token's own rendering either.
    let mut disclosable: Vec<(&str, &str)> = vec![("the name the page ended on", after)];
    for name in names {
        disclosable.push(("a stored name", name.as_str()));
    }
    disclosable.push(("the cursor layout", CURSOR_LABEL));

    for (what, secret) in disclosable {
        assert!(
            find(&bytes, secret.as_bytes()).is_none(),
            "case {case:?}: {what} {secret:?} must not be readable in the {} bytes an \
             issued token carries, found it at offset {:?} of {bytes:?}",
            bytes.len(),
            find(&bytes, secret.as_bytes())
        );
        assert!(
            !token.contains(secret),
            "case {case:?}: {what} {secret:?} must not be readable in the token as issued, \
             got {token:?}"
        );
        assert!(
            !token.contains(&::hex::encode(secret.as_bytes())),
            "case {case:?}: {what} {secret:?} must not be readable in the token's rendering, \
             got {token:?}"
        );
    }
}

/// RULE: every `NextToken` this listing hands out carries its position — the name of a
/// stored configuration set — sealed, so no stored name and no part of the cursor layout can
/// be read out of a token, whatever the names are and whichever page boundary the token was
/// issued at; and those same tokens still walk the whole collection.
#[tokio::test]
async fn no_issued_next_token_carries_a_stored_name_readably() {
    for (collection, names) in COLLECTIONS {
        for name in *names {
            assert!(
                name.chars().count() >= MIN_NAME_CHARACTERS,
                "case {collection:?}: the table's names are at least \
                 {MIN_NAME_CHARACTERS} characters, got {name:?}"
            );
        }
        let ordered = listing_order(names);
        let harness = Harness::with_stored_sets(collection, names).await;

        for page_size in PAGE_BOUNDS {
            let case = format!("{collection} at a page bound of {page_size}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut tokens_read = 0_usize;
            loop {
                let query = match &token {
                    Some(next) => format!("?PageSize={page_size}&NextToken={next}"),
                    None => format!("?PageSize={page_size}"),
                };
                let answer = harness.list_sets(&query).await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected HTTP 200, got {} {}",
                    answer.status, answer.body
                );
                let page = answer.listed();
                assert!(
                    !page.is_empty(),
                    "case {case:?}: every page of a non-empty collection carries names"
                );
                walked.extend(page.iter().cloned());
                match answer.next_token() {
                    Some(next) => {
                        let after = page
                            .last()
                            .expect("a page a token follows carries a last name")
                            .clone();
                        assert_token_discloses_nothing(&case, &next, &after, &ordered);
                        tokens_read += 1;
                        token = Some(next);
                    }
                    None => break,
                }
                assert!(
                    tokens_read <= ordered.len(),
                    "case {case:?}: the listing did not terminate after {tokens_read} tokens"
                );
            }

            // The positive control: the sealed cursors are WORKING cursors, so following
            // them reported every stored name exactly once and in the stored order.
            assert_eq!(
                walked, ordered,
                "case {case:?}: following the issued tokens must report every name once, \
                 got {walked:?}"
            );
            assert!(
                tokens_read > 0,
                "case {case:?}: the collection must span more than one page, so a token is \
                 read back"
            );
        }
    }
}

/// RULE: a continuation token is a position, not an event — one position of one listing
/// always travels as the SAME token, so a read repeated answers the same way (and the
/// service's own check that a token is spelled exactly as it was issued has one spelling to
/// compare against).
#[tokio::test]
async fn one_position_of_one_listing_always_travels_as_the_same_token() {
    for (collection, names) in COLLECTIONS {
        let harness = Harness::with_stored_sets(collection, names).await;
        for page_size in PAGE_BOUNDS {
            let case = format!("{collection} at a page bound of {page_size}");
            let query = format!("?PageSize={page_size}");
            let first = harness
                .list_sets(&query)
                .await
                .next_token()
                .unwrap_or_else(|| panic!("case {case:?}: the first page must carry a NextToken"));
            let again = harness
                .list_sets(&query)
                .await
                .next_token()
                .unwrap_or_else(|| panic!("case {case:?}: the read repeated must carry one too"));
            assert_eq!(
                first, again,
                "case {case:?}: the same position must travel as the same token, got \
                 {first:?} then {again:?}"
            );

            // And the token that resumes the second page is the same on both readings too.
            let resumed = format!("?PageSize={page_size}&NextToken={first}");
            let (left, right) = (
                harness.list_sets(&resumed).await.next_token(),
                harness.list_sets(&resumed).await.next_token(),
            );
            assert_eq!(
                left, right,
                "case {case:?}: the second page's token must be the same on both readings, \
                 got {left:?} then {right:?}"
            );
        }
    }
}
