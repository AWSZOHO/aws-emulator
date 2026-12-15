// SPDX-License-Identifier: CC0-1.0

//! The NAME a Lightsail DNS zone can be created under, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: a zone is created for the domain the account has
//! REGISTERED — the modelled `CreateDomainRequest$domainName` is "the domain name
//! to manage (`example.com`)" — which is one label directly beneath the public
//! suffix its names are registered under. A name deeper than that is a name
//! INSIDE such a zone, which `CreateDomainEntry` adds as a recordset entry rather
//! than as a second zone, and a value that is no domain name at all is not one
//! either: both are refused with the modelled `InvalidInputException` carrying
//! the class Lightsail reports for a domain name it does not accept and AWS's own
//! sentence around the name the request carried. A refused create stores nothing,
//! so the name reads back as a zone that does not exist.
//!
//! The rows differ along what the rule generalises over: how many labels the name
//! carries, how many labels its public suffix carries, whether the suffix is one
//! the list publishes, the characters in the labels, and the length of a label
//! and of the whole name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix this service routes on (`OPERATIONS.md`, "Wire
/// protocol").
const TARGET_PREFIX: &str = "Lightsail_20161128";

/// The body `code` Lightsail reports for a domain name it does not accept.
const INVALID_DOMAIN_NAME: &str = "InvalidDomainName";

/// The body `code` a read of a zone this account does not hold reports.
const DOES_NOT_EXIST: &str = "DoesNotExist";

/// One emulator with one Lightsail service mounted on one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing; routing is by `X-Amz-Target`.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_lightsail_lightsail_20161128::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Call `operation` with `body`, answering its HTTP status and parsed body.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header("content-type", "application/x-amz-json-1.1")
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call `operation` and require success, answering the response body.
    async fn ok(&self, operation: &str, body: Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(status, 200, "{operation} must succeed, got {parsed:?}");
        parsed
    }
}

/// The wire error code of a failure body: awsJson carries it in `__type`, either
/// bare or namespaced.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The sentence Lightsail refuses a `domainName` that is no zone name with:
/// fixed text, the name the request carried, and the full stop that ends the
/// sentence.
fn invalid_domain_name_message(name: &str) -> String {
    format!(
        "Input error: The format of this domain name is invalid. Domain names must be a \
         series of labels separated by '.'. Domain Name: {name}."
    )
}

/// Every name no zone can be created under, as `(case, name)`.
fn refused_names() -> Vec<(&'static str, String)> {
    vec![
        // A name INSIDE a registered domain — the class the refusal was recorded
        // for. One row per depth and per form of the suffix it sits under.
        ("a sub-domain of a registered name", "www.example.com".to_string()),
        ("a deeper sub-domain", "cdn.assets.example.com".to_string()),
        (
            "a sub-domain under a two-part public suffix",
            "dns.zone.example.co.uk".to_string(),
        ),
        (
            "a sub-domain under a suffix the list does not publish",
            "zone.sub.example".to_string(),
        ),
        (
            "a sub-domain whose first label looks like a zone",
            "shop-7.my-example-9.net".to_string(),
        ),
        // A name that is no registrable domain for the other reason: nothing is
        // registered at it.
        ("a public suffix and nothing more", "co.uk".to_string()),
        ("one label only", "localhost".to_string()),
        // And the syntax faults, which are no domain names at all.
        ("an empty leading label", ".example.com".to_string()),
        ("an empty inner label", "example..com".to_string()),
        ("a trailing dot", "example.com.".to_string()),
        ("an underscore in a label", "my_zone.example".to_string()),
        ("a space in a label", "exa mple.com".to_string()),
        ("a leading hyphen", "-example.com".to_string()),
        ("a trailing hyphen", "example-.com".to_string()),
        ("a 64-character label", format!("{}.com", "a".repeat(64))),
    ]
}

/// Every name a zone IS created under, as `(case, name)`.
fn accepted_names() -> Vec<(&'static str, String)> {
    vec![
        ("the documented two-label name", "example.com".to_string()),
        ("one label under a two-part suffix", "example.co.uk".to_string()),
        (
            "one label under a suffix the list does not publish",
            "zone.example".to_string(),
        ),
        ("digits and hyphens", "3rd-zone-7.net".to_string()),
        ("the shortest name a registry delegates", "a.io".to_string()),
        (
            "a 63-character label, the longest RFC 1035 allows",
            format!("{}.com", "a".repeat(63)),
        ),
    ]
}

/// RULE: a `domainName` that is no registered domain name is refused with
/// Lightsail's own class and sentence, and stores no zone — so the name reads
/// back as a zone that does not exist.
#[tokio::test]
async fn a_name_that_is_no_registered_domain_is_refused_and_stores_nothing() {
    for (case, name) in refused_names() {
        let emulator = Emulator::new();
        let (status, body) = emulator
            .call("CreateDomain", json!({"domainName": name}))
            .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                body["code"].as_str(),
                body["message"].as_str(),
            ),
            (
                400,
                "InvalidInputException",
                Some(INVALID_DOMAIN_NAME),
                Some(invalid_domain_name_message(&name).as_str()),
            ),
            "case {case} ({name:?}): expected AWS's invalid-domain-name refusal, got {status} \
             {body:?}"
        );

        // A refused create stores nothing: the read is refused too, with the
        // not-found envelope rather than with the input class.
        let (read_status, read_body) = emulator
            .call("GetDomain", json!({"domainName": name}))
            .await;
        assert_eq!(
            (
                read_status,
                error_code(&read_body).as_str(),
                read_body["code"].as_str(),
            ),
            (400, "NotFoundException", Some(DOES_NOT_EXIST)),
            "case {case} ({name:?}): expected the refused name to address no zone, got \
             {read_status} {read_body:?}"
        );

        // And the account holds no zone at all.
        let listed = emulator.ok("GetDomains", json!({})).await["domains"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            listed.is_empty(),
            "case {case} ({name:?}): a refused create must store no zone, got {listed:?}"
        );
    }
}

/// RULE: a registered domain name IS a zone name — so the refusals above are
/// about the name's depth and syntax, not about the operation.
#[tokio::test]
async fn a_registered_domain_name_creates_the_zone() {
    let emulator = Emulator::new();

    for (case, name) in accepted_names() {
        emulator
            .ok("CreateDomain", json!({"domainName": name}))
            .await;
        let read = emulator.ok("GetDomain", json!({"domainName": name})).await;
        assert_eq!(
            read["domain"]["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the created zone to read back, got {read:?}"
        );
    }
}

/// RULE: a name a zone cannot be created under is still a name INSIDE one, so the
/// sub-domain the create refuses is added to its parent zone as a recordset entry
/// — which is what a client does instead.
#[tokio::test]
async fn the_refused_sub_domain_is_an_entry_of_its_parent_zone() {
    let emulator = Emulator::new();
    let zone = "example.com";
    let sub_domain = "www.example.com";

    emulator
        .ok("CreateDomain", json!({"domainName": zone}))
        .await;
    emulator
        .ok(
            "CreateDomainEntry",
            json!({
                "domainName": zone,
                "domainEntry": {"name": sub_domain, "type": "A", "target": "192.0.2.10"},
            }),
        )
        .await;

    let entries = emulator
        .ok("GetDomain", json!({"domainName": zone}))
        .await["domain"]["domainEntries"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        entries
            .iter()
            .any(|entry| entry["name"].as_str() == Some(sub_domain)),
        "case the refused sub-domain as an entry: expected it in the parent zone, got {entries:?}"
    );

    // And it is still no zone of its own.
    let (status, body) = emulator
        .call("GetDomain", json!({"domainName": sub_domain}))
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (400, Some(DOES_NOT_EXIST)),
        "case the refused sub-domain as an entry: expected no zone under that name, got {status} \
         {body:?}"
    );
}
