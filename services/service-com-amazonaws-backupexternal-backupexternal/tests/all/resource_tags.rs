// SPDX-License-Identifier: CC0-1.0

//! `ListTags` over the wire: the tags a resource HOLDS, whatever they are.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * `ListTags` reports exactly the tags the stored resource the `ResourceArn` names holds —
//!   the set its create persisted, whatever its size, keys and values — and reports the same
//!   set as the resource's own read, because both answer out of the one stored record;
//! * a `TaggableResourceArn` this emulator holds no resource for is REFUSED (404
//!   `ResourceNotFoundException`) with the tag plane's own FIXED sentence, never answered
//!   with an empty set of tags, whichever resource type the ARN names and whichever Region or
//!   account it carries;
//! * the listing is a READ: repeating it, and reading the resource after it, report what was
//!   there before.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "ap-northeast-1";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// The bounds `AwsTagMap` publishes, from the shape's own constraints
/// (`smithy_query(query="shape",shape="AwsTagMap")`: the map is `@length(max: 200)`, its
/// `TagKey` `@length(1, 128)` and its `TagValue` `@length(0, 256)`).
const MAX_TAG_KEY_CHARS: usize = 128;
const MAX_TAG_VALUE_CHARS: usize = 256;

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

    /// Create an appliance carrying `tags` that must be accepted, answering its
    /// `ApplianceArn`.
    async fn create_appliance(&self, case: &str, tags: Option<&BTreeMap<String, String>>) -> String {
        let mut body = json!({
            "ApplianceName": "tagged-appliance",
            "EnvironmentType": "EC2",
            "ApplianceIamRoleArn": ROLE_ARN,
            "NodeFaultTolerance": 1,
            "NetworkConfiguration": {
                "SubnetGateway": "10.0.0.1",
                "SubnetMask": "255.255.255.0",
                "DnsServers": ["10.0.0.2"],
                "NtpServers": ["10.0.0.3"],
            },
        });
        if let Some(tags) = tags {
            body["Tags"] = json!(tags);
        }
        let answer = self.call("POST", "/appliances/appliance", Some(body)).await;
        answer.expect_status(case, 201);
        answer.text(case, "ApplianceArn")
    }

    /// `ListTags` for `resource_arn`, as the model binds it (`GET /tags/{ResourceArn}`).
    async fn list_tags(&self, resource_arn: &str) -> Answer {
        self.call("GET", &format!("/tags/{}", encoded(resource_arn)), None)
            .await
    }

    /// The `Tags` member `ListTags` reports for a resource it must resolve.
    async fn list_tags_ok(&self, case: &str, resource_arn: &str) -> BTreeMap<String, String> {
        let answer = self.list_tags(resource_arn).await;
        answer.expect_status(case, 200);
        answer.tag_map(case, "Tags")
    }

    /// The whole `GetAppliance` answer for `appliance_arn`.
    async fn get_appliance(&self, case: &str, appliance_arn: &str) -> Answer {
        let answer = self
            .call(
                "GET",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
        answer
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

    /// The `member` of this answer read as a tag map; an absent member is NO tags, which is
    /// how an optional `AwsTagMap` reports an untagged resource.
    fn tag_map(&self, case: &str, member: &str) -> BTreeMap<String, String> {
        let empty = Map::new();
        let held = match &self.document[member] {
            Value::Null => &empty,
            Value::Object(object) => object,
            other => panic!("case {case:?}: expected {member} to be a map, got {other}"),
        };
        held.iter()
            .map(|(key, value)| {
                let text = value.as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a text tag value for {key:?}, got {value}")
                });
                (key.clone(), text.to_string())
            })
            .collect()
    }
}

/// Percent-encode the reserved characters a `TaggableResourceArn` carries so the whole ARN
/// fits the single URI label `ListTags` binds it to: `:` and `/` are path delimiters
/// (RFC 3986 section 2.2), and the label is not greedy, so an SDK encodes both. Written out
/// rather than pulled from an escaping crate so this test target adds no dependency, as the
/// sibling suites of this service do.
fn encoded(resource_arn: &str) -> String {
    resource_arn
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// A tag map from pairs, so a case states its tags inline.
fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The tag sets a create may carry, spanning what `AwsTagMap` leaves open: how many tags
/// there are (none, one, many, the published maximum), how long a key and a value are (both
/// published bounds), and which of the alphabet its `@pattern`
/// (`^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$`) admits they are written in — letters of other scripts,
/// spaces, digits and every punctuation character it names.
fn tag_set_cases() -> Vec<(&'static str, Option<BTreeMap<String, String>>)> {
    let mut cases: Vec<(&'static str, Option<BTreeMap<String, String>>)> = vec![
        ("a create carrying no Tags member at all", None),
        ("a create carrying an empty tag set", Some(tags(&[]))),
        (
            "one tag",
            Some(tags(&[("Environment", "production")])),
        ),
        (
            "the shortest key and the shortest value the model admits",
            Some(tags(&[("k", "")])),
        ),
        (
            "every punctuation character the tag pattern admits",
            Some(tags(&[("_.:/=+-@", "_.:/=+-@")])),
        ),
        (
            "letters of other scripts, spaces and digits",
            Some(tags(&[("Besitzer Gruppe", "東京 42"), ("Équipe", "Ingénierie 7")])),
        ),
        (
            "several tags at once",
            Some(tags(&[
                ("Application", "backup"),
                ("CostCentre", "4711"),
                ("Environment", "staging"),
                ("Owner", "platform"),
            ])),
        ),
    ];

    // The longest key and the longest value the shape's own constraints admit.
    let longest = tags(&[]);
    let mut longest = longest;
    longest.insert(
        "k".repeat(MAX_TAG_KEY_CHARS),
        "v".repeat(MAX_TAG_VALUE_CHARS),
    );
    cases.push((
        "the longest key and the longest value the model admits",
        Some(longest),
    ));

    // The widest tag set a resource may hold: the per-resource user-tag quota, which is
    // stricter than the map's own `@length(max: 200)`.
    let widest: BTreeMap<String, String> = (0..state::MAX_USER_TAGS)
        .map(|index| (format!("key-{index}"), format!("value-{index}")))
        .collect();
    cases.push((
        "the widest tag set the per-resource quota admits",
        Some(widest),
    ));

    cases
}

#[tokio::test]
async fn list_tags_reports_the_tags_the_resource_holds() {
    for (case, requested) in tag_set_cases() {
        // One emulator per case, so no case is measured against the appliances another one
        // created.
        let emulator = Emulator::new();
        let arn = emulator.create_appliance(case, requested.as_ref()).await;
        let expected = requested.unwrap_or_default();

        let reported = emulator.list_tags_ok(case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the tags the create persisted, got {reported:?}"
        );

        // The resource's OWN read answers out of the same stored record, so the two cannot
        // disagree about a single tag.
        let appliance = emulator.get_appliance(case, &arn).await;
        assert_eq!(
            appliance.tag_map(case, "Tags"),
            expected,
            "case {case:?}: GetAppliance must report the tags ListTags reports, got {}",
            appliance.document
        );

        // Listing tags REPORTS: a second listing, after the resource was read, still reports
        // the same set.
        let again = emulator.list_tags_ok(case, &arn).await;
        assert_eq!(
            again, expected,
            "case {case:?}: a repeated listing must report the same tags, got {again:?}"
        );
    }
}

#[tokio::test]
async fn list_tags_refuses_an_arn_naming_no_resource() {
    let emulator = Emulator::new();
    // One tagged appliance exists, so a refusal below is about the ARN that was named and not
    // about an empty store.
    let held = emulator
        .create_appliance("held-appliance", Some(&tags(&[("Owner", "platform")])))
        .await;

    let account = engine::EMULATOR_ACCOUNT_ID;
    // ARNs inside `TaggableResourceArn`'s own pattern
    // (`^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:[a-zA-Z0-9-]{1,32}[:/][a-zA-Z0-9_.:/-]{1,128}$`)
    // that name no resource this emulator holds, one per taggable resource type the model's
    // ARN shapes publish, plus a type none of them names. Every one of them is refused with
    // the tag plane's one sentence: it names neither the kind of resource nor its identifier.
    let absent: Vec<(&str, String)> = vec![
        (
            "an appliance identifier nothing minted",
            format!(
                "arn:aws:backup-external:{REGION}:{account}:appliance:00000000-0000-4000-8000-000000000000"
            ),
        ),
        (
            "the held appliance re-addressed as another Region's",
            held.replace(REGION, "eu-central-1"),
        ),
        (
            "the held appliance re-addressed as another account's",
            held.replace(account, "123456789012"),
        ),
        (
            "an appliance node",
            format!(
                "arn:aws:backup-external:{REGION}:{account}:appliance-node:ffffffff-ffff-4fff-bfff-ffffffffffff"
            ),
        ),
        (
            "a resource provider",
            format!("arn:aws:backup-external:{REGION}:{account}:resource-provider:vmware-vcenter/abc123"),
        ),
        (
            "a resource target",
            format!("arn:aws:backup-external:{REGION}:{account}:resource-target:vmware-vm/def456"),
        ),
        (
            "a resource type this service names none of",
            format!("arn:aws:backup-external:{REGION}:{account}:widget/abc123"),
        ),
    ];

    // The whole sentence, which carries no variable part at all.
    let expected = "Resource not found.";
    for (case, arn) in &absent {
        let answer = emulator.list_tags(arn).await;
        answer.expect_status(case, 404);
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
        // Nothing of the request is interpolated: not the ARN, and not the identifier it
        // ends with.
        for leaked in [arn.as_str(), arn.rsplit(':').next().unwrap_or_default()] {
            assert!(
                !answer.message().contains(leaked),
                "case {case:?}: the refusal names nothing of the request, got {:?} for \
                 {leaked:?}",
                answer.message()
            );
        }
        assert!(
            answer.document["Tags"].is_null(),
            "case {case:?}: a refusal reports no tags, got {}",
            answer.document
        );
    }

    // The appliance this emulator DOES hold still reports its tags, so the refusals above are
    // about the ARNs that were named and not about every ARN.
    let reported = emulator.list_tags_ok("the held appliance", &held).await;
    assert_eq!(
        reported,
        tags(&[("Owner", "platform")]),
        "the held appliance must still report its tags, got {reported:?}"
    );
}
