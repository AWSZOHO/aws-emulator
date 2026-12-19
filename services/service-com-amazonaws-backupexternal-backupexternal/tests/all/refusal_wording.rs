// SPDX-License-Identifier: CC0-1.0

//! The TEXT this service's refusals carry, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! A refusal's message is part of its contract: a client recognises an error class by the
//! text, and reads values back out of it. The rules under test, each asserted over a SET of
//! inputs rather than one request:
//!
//! * an `ApplianceArn` this emulator holds no appliance for is refused with the resource
//!   that was not found, the words `not found`, a colon and the appliance IDENTIFIER the
//!   ARN ends with — never the whole ARN, and with no sentence around it and no trailing
//!   period — the same text for EVERY operation addressed by an `ApplianceArn` and for
//!   every identifier, Region and account that names nothing;
//! * a `NextToken` inside its own modelled constraints that this service never issued is
//!   refused with entirely FIXED text naming the member at fault, interpolating neither the
//!   token nor anything of the store, whatever the token's length or shape.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::AGENT_PLATFORM_VALUES;
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "us-west-2";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// Identifiers of the width and alphabet `ApplianceArn`'s modelled pattern publishes for the
/// segment after `:appliance:` (`[a-zA-Z0-9-]{36}`) that no create here mints. They differ
/// along everything that pattern leaves open — digits and hyphens, lowercase hexadecimal,
/// mixed case with no hyphen at all, and nothing but hyphens.
const UNMINTED_IDS: [&str; 4] = [
    "00000000-0000-4000-8000-000000000000",
    "ffffffff-ffff-4fff-bfff-ffffffffffff",
    "AaBbCcDdEeFf0123456789GgHhIiJjKkLlMm",
    "------------------------------------",
];

/// The smallest and the largest `NextToken` the model admits (`@length 1..5000`), as a
/// listing's refusal of one it did not issue must not depend on either.
const NEXT_TOKEN_MIN_LENGTH: usize = 1;
const NEXT_TOKEN_MAX_LENGTH: usize = 5000;

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // With the clock stopped no transition falls due, so nothing a case asserts can
        // depend on how fast the host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    /// Create an appliance that must be accepted, answering its `ApplianceArn`.
    async fn create_appliance(&self, name: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": name,
                    "EnvironmentType": "EC2",
                    "ApplianceIamRoleArn": ROLE_ARN,
                    "NodeFaultTolerance": 1,
                    "NetworkConfiguration": {
                        "SubnetGateway": "10.0.0.1",
                        "SubnetMask": "255.255.255.0",
                        "DnsServers": ["10.0.0.2"],
                        "NtpServers": ["10.0.0.3"],
                    },
                })),
            )
            .await;
        answer.expect_status(name, 201);
        answer.text(name, "ApplianceArn")
    }

    /// Every operation this service addresses by an `ApplianceArn`, each called with `arn`.
    async fn every_appliance_addressed_call(&self, arn: &str) -> Vec<(&'static str, Answer)> {
        let path = format!("/appliances/appliance/{}", encoded(arn));
        vec![
            ("GetAppliance", self.call("GET", &path, None).await),
            (
                "UpdateAppliance",
                self.call("PATCH", &path, Some(json!({ "ApplianceName": "renamed" })))
                    .await,
            ),
            (
                "DeleteAppliance",
                self.call("DELETE", &path, None).await,
            ),
            (
                "GetAgentUpgradeSettings",
                self.call("GET", &format!("{path}/agent-upgrade-settings"), None)
                    .await,
            ),
            (
                "PutAgentUpgradeSettings",
                self.call(
                    "PUT",
                    &format!("{path}/agent-upgrade-settings"),
                    Some(json!({ "EnableAutoUpgrade": false })),
                )
                .await,
            ),
            (
                "GetAgentDownload",
                self.call(
                    "GET",
                    &format!("{path}/agent?platform={}", AGENT_PLATFORM_VALUES[0]),
                    None,
                )
                .await,
            ),
        ]
    }

    async fn list(&self, query: &str) -> Answer {
        self.call("GET", &format!("/appliances/appliance{query}"), None)
            .await
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':'])
            .next()
            .unwrap_or(raw)
            .to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }
}

/// Percent-encode the one reserved character an `ApplianceArn` carries so the whole ARN fits
/// the single URI label the appliance-addressed operations bind it to: `:` is a path
/// delimiter (RFC 3986 section 2.2).
fn encoded(appliance_arn: &str) -> String {
    appliance_arn.replace('%', "%25").replace(':', "%3A")
}

/// An `ApplianceArn` of the modelled form that nothing minted.
fn unminted_arn(region: &str, account: &str, id: &str) -> String {
    format!("arn:aws:backup-external:{region}:{account}:appliance:{id}")
}

/// The identifier an `ApplianceArn` ends with: the segment after its last `:`.
fn appliance_id(appliance_arn: &str) -> &str {
    appliance_arn.rsplit(':').next().unwrap_or(appliance_arn)
}

#[tokio::test]
async fn an_unknown_appliance_is_refused_by_its_bare_identifier() {
    let emulator = Emulator::new();
    // One appliance exists, so a refusal below is about the ARN that was named and not about
    // an empty store.
    let held = emulator.create_appliance("held-appliance").await;

    // ARNs of the modelled form that name no appliance of this Region: identifiers nothing
    // minted, another Region's, another account's, and the appliance this emulator DOES hold
    // re-addressed as another Region's — an appliance belongs to the Region its ARN names.
    let mut absent: Vec<(String, String)> = UNMINTED_IDS
        .iter()
        .map(|id| {
            (
                format!("an identifier nothing minted ({id})"),
                unminted_arn(REGION, engine::EMULATOR_ACCOUNT_ID, id),
            )
        })
        .collect();
    absent.push((
        "another Region's appliance".to_string(),
        unminted_arn("eu-central-1", engine::EMULATOR_ACCOUNT_ID, UNMINTED_IDS[0]),
    ));
    absent.push((
        "another account's appliance".to_string(),
        unminted_arn(REGION, "123456789012", UNMINTED_IDS[1]),
    ));
    absent.push((
        "a held appliance re-addressed as another Region's".to_string(),
        held.replace(REGION, "ap-south-1"),
    ));

    for (what, arn) in &absent {
        let id = appliance_id(arn);
        let expected = format!("Appliance not found: {id}");
        for (operation, answer) in emulator.every_appliance_addressed_call(arn).await {
            let case = format!("{operation} on {what}");
            answer.expect_status(&case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: got {}",
                answer.document
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );
            assert!(
                !answer.message().contains(arn),
                "case {case:?}: the refusal names the identifier, not the whole ARN, got {:?}",
                answer.message()
            );
        }
    }
}

#[tokio::test]
async fn a_next_token_this_listing_did_not_issue_is_refused_with_fixed_text() {
    let emulator = Emulator::new();
    // Two appliances, so a listing one page wide DOES issue a token: the refusals below are
    // about the token that was named, not about an empty store.
    for name in ["first", "second"] {
        emulator.create_appliance(name).await;
    }
    let issued = emulator
        .list("?maxResults=1")
        .await
        .text("one appliance per page", "NextToken");

    // Tokens inside `NextToken`'s own constraints (`@length 1..5000`, `@pattern ^[!-~]+$`),
    // so nothing the request boundary refuses, that this service never issued. They differ
    // along length (both published bounds), alphabet, and how close they are to a token this
    // listing DID issue.
    let forged = [
        (
            "the shortest token the model admits",
            "0".repeat(NEXT_TOKEN_MIN_LENGTH),
        ),
        (
            "the longest token the model admits",
            "a".repeat(NEXT_TOKEN_MAX_LENGTH),
        ),
        (
            // No `+` or `&`: on a query string those are another character's encoding and
            // the parameter separator, so neither reaches the handler as written.
            "a token of printable punctuation",
            "~!$*,;=()'-._".to_string(),
        ),
        ("a token of the caller's own", "notatoken".to_string()),
        (
            "an issued token with one character changed",
            format!(
                "{}{}",
                &issued[..issued.len() - 1],
                if issued.ends_with('0') { '1' } else { '0' }
            ),
        ),
        (
            "an issued token truncated",
            issued[..issued.len() - 2].to_string(),
        ),
    ];

    for (case, token) in forged {
        let answer = emulator.list(&format!("?nextToken={token}")).await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            "Invalid NextToken",
            "case {case:?}: expected the fixed refusal text, got {:?}",
            answer.message()
        );
        assert!(
            !answer.message().contains(&token),
            "case {case:?}: the refusal interpolates nothing of the request, got {:?}",
            answer.message()
        );
    }

    // The token this listing DID issue still names its page, so the refusals above are about
    // the token and not about every token.
    let page = emulator
        .list(&format!("?maxResults=1&nextToken={issued}"))
        .await;
    page.expect_status("the issued token", 200);
    assert_eq!(
        page.document["Appliances"].as_array().map(Vec::len),
        Some(1),
        "the issued token must resume where its page ended, got {}",
        page.document
    );
}
