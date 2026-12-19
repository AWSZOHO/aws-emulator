// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY a publisher is addressed by: the ARN its create mints, the operations that
//! resolve that ARN, and the DNS-01 challenge the create hands out with it. Driven over HTTP
//! through this service's own router, so every assertion goes through routing,
//! deserialization, the handler and serialization.
//!
//! The rules under test:
//!
//! * a publisher's ARN is a region-less, account-qualified ARN of this service's namespace
//!   whose resource part NAMES THE PUBLISHER RESOURCE — the resource type, the kind of
//!   identifier the publisher is named by, the identifier value, and the publisher's own
//!   minted id — and it satisfies `PublisherIdentifierArn`'s `@pattern`
//!   (`smithy_query(query="shape", shape="PublisherIdentifierArn")`);
//! * every operation that addresses a publisher resolves exactly that ARN, and every
//!   operation that reports one reports it, so a create/list/read/tag/delete flow round
//!   trips through the value the create handed out;
//! * the challenge value a create hands out carries the fixed scheme prefix followed by a
//!   base64url token, and a new one is minted for every publisher; and
//! * a publisher's instants travel in the form their target timestamp shape declares —
//!   `Publisher$createdAt` / `$updatedAt` target the prelude `smithy.api#Timestamp`, which
//!   declares no format, so they take the `restJson1` default (epoch seconds, a JSON
//!   number), where a member targeting `DateTimestamp` is a date-time string.
//!
//! Every test asserts over a TABLE of inputs, so each rule holds for a class of publishers
//! rather than for one domain. This suite needs THIS service and nothing else, so it lives in
//! this crate.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The host that names this service's endpoint — the `endpointPrefix` its model publishes.
/// Its region is in the credential scope every call carries; a publisher ARN must NOT carry
/// one, a publisher being a global resource.
const HOST: &str = "agent-registry-control.us-west-2.amazonaws.com";

/// A SigV4 `Authorization` header whose credential scope names this service's signing name.
/// The signature is never checked: this router runs with request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// The account every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The ARN namespace the model publishes, which is also this service's signing name.
const ARN_NAMESPACE: &str = "agent-registry";

/// The resource part a publisher ARN carries before the identifier value: the resource type
/// and the `IdentifierType` the publisher is named by, which `DOMAIN` — the only value the
/// model declares — spells `domain`.
const PUBLISHER_RESOURCE_PREFIX: &str = "publisher/domain";

/// The fixed scheme prefix a challenge value carries, as the recorded challenge tokens of
/// this registry do.
const CHALLENGE_SCHEME: &str = "aws-ard:";

/// How long a wait for a transition the clock owes (a domain verifying, a delete completing)
/// may take before a test gives up. Generous on purpose: the wait is on the CONDITION, so a
/// loaded host only polls more times.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    /// The wire error code, from `x-amzn-errortype` or the body's `__type`.
    code: String,
    body: Value,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The domain the `value` identifier union reports.
    fn field_domain(&self) -> &str {
        self.body["value"]["domain"].as_str().unwrap_or_default()
    }
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let code = if header_code.is_empty() {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    Reply {
        status,
        code: code.rsplit(['#', '/']).next().unwrap_or_default().to_string(),
        body,
    }
}

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`, so an ARN
/// (which carries `:` and `/`) can be given where the model binds one.
fn encode_label(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

async fn create_publisher(router: &MultiServiceRouter, body: Value) -> Reply {
    call(router, "POST", "/publishers", Some(body)).await
}

async fn get_publisher(router: &MultiServiceRouter, arn: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/publishers/{}", encode_label(arn)),
        None,
    )
    .await
}

async fn delete_publisher(router: &MultiServiceRouter, arn: &str) -> Reply {
    call(
        router,
        "DELETE",
        &format!("/publishers/{}", encode_label(arn)),
        None,
    )
    .await
}

/// The ARNs `ListPublishers` reports, in the order it reports them. The `resourceArn` label
/// of the tagging routes is GREEDY, so those paths carry the ARN as it stands.
async fn listed_publisher_arns(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let listed = call(router, "GET", "/publishers", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListPublishers answers 200, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["publisherArn"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Whether `arn` satisfies `PublisherIdentifierArn`'s `@pattern`
/// `^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$`, written out here
/// so the SHAPE of the value is asserted rather than trusting a parser
/// (`smithy_query(query="shape", shape="PublisherIdentifierArn")`).
fn satisfies_publisher_arn_pattern(arn: &str) -> bool {
    let fields: Vec<&str> = arn.splitn(6, ':').collect();
    let [prefix, partition, service, region, account, resource] = fields.as_slice() else {
        return false;
    };
    *prefix == "arn"
        && ["aws", "aws-cn", "aws-us-gov"].contains(partition)
        && !service.is_empty()
        && service
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && region.is_empty()
        && account.len() == 12
        && account.bytes().all(|byte| byte.is_ascii_digit())
        && !resource.is_empty()
        && resource.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'_' || byte == b'/'
                || byte == b'-'
        })
}

/// The id segment of a publisher's ARN: its last `/`-separated segment.
fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or_default()
}

/// The ARN a publisher of `domain` with id `publisher_id` is named by, built as the rule
/// states it: region-less, account-qualified, resource part naming the publisher resource.
/// A DNS name is case-insensitive, so the identifier segment carries the domain folded.
fn publisher_arn(domain: &str, publisher_id: &str) -> String {
    format!(
        "arn:aws:{ARN_NAMESPACE}::{ACCOUNT}:{PUBLISHER_RESOURCE_PREFIX}/{}/{publisher_id}",
        domain.to_lowercase()
    )
}

/// Create a publisher for `domain`, asserting the create answers 201. Returns the reply.
async fn created_publisher(router: &MultiServiceRouter, case: &str, body: Value) -> Reply {
    let created = create_publisher(router, body).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreatePublisher answers 201, got {} {:?} with {:?}",
        created.status, created.code, created.body
    );
    created
}

/// Look at the publisher `arn` names until it is gone, or give up at the deadline. The wait
/// is on the CONDITION — the removal the clock owes — never on a fixed span.
async fn gone_publisher(router: &MultiServiceRouter, case: &str, arn: &str) -> Reply {
    let started = Instant::now();
    loop {
        let polled = get_publisher(router, arn).await;
        if polled.status == 404 {
            return polled;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: a deleted publisher stops resolving, last answer {} {:?} with {:?}",
            polled.status,
            polled.code,
            polled.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The domains these tests create publishers for. The rows differ along what the identity
/// rule generalises over: how many labels the domain has, its length, whether it carries
/// digits and hyphens, and the case it was given in.
const DOMAINS: [(&str, &str); 5] = [
    ("an apex domain", "acme.example"),
    ("a subdomain", "tools.acme.example"),
    ("a deeper domain", "eu.west.tools.acme.example"),
    ("digits and hyphens", "probe-7-agents2.example.com"),
    ("a domain given in mixed case", "Mixed.Case.Example"),
];

/// The whole message this service refuses a publisher reference that resolves to nothing
/// with — fixed text naming the resource class, with nothing of the request in it.
const PUBLISHER_NOT_FOUND: &str = "Publisher not found.";

/// The whole message it refuses a create with when the account already holds a publisher for
/// the identifier asked for — likewise fixed text, worded for the `Identifier` union rather
/// than for the one member GA supports, with nothing of the request in it.
const DUPLICATE_PUBLISHER: &str = "This account already has an identifier for this value.";

#[tokio::test]
async fn a_publishers_arn_names_the_publisher_resource() {
    let router = router();
    let mut minted: BTreeSet<String> = BTreeSet::new();

    for (case, domain) in DOMAINS {
        let created = created_publisher(
            &router,
            case,
            json!({ "value": { "domain": domain } }),
        )
        .await;
        let arn = created.str_field("publisherArn").to_string();

        // The identifier value a read reports is the domain AS GIVEN; the ARN names the
        // publisher resource, with the domain in the one form its identity is keyed by.
        assert_eq!(
            created.field_domain(),
            domain,
            "case {case:?}: the identifier reports the domain the create named, got {:?}",
            created.body
        );
        let publisher_id = id_of(&arn).to_string();
        assert_eq!(
            arn,
            publisher_arn(domain, &publisher_id),
            "case {case:?}: expected the publisher resource path \
             {PUBLISHER_RESOURCE_PREFIX}/<domain>/<id> in a region-less ARN, got {arn:?}"
        );
        assert!(
            !publisher_id.is_empty()
                && publisher_id
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
            "case {case:?}: expected the ARN to end in a minted id, got {publisher_id:?} in \
             {arn:?}"
        );
        assert!(
            satisfies_publisher_arn_pattern(&arn),
            "case {case:?}: expected an ARN satisfying PublisherIdentifierArn's pattern, got \
             {arn:?}"
        );
        assert!(
            minted.insert(publisher_id.clone()),
            "case {case:?}: expected an id no other publisher holds, got {publisher_id:?} again"
        );

        // The ARN the create handed out is the one that resolves, and the one every report
        // of this publisher carries.
        let got = get_publisher(&router, &arn).await;
        assert_eq!(
            (got.status, got.str_field("publisherArn")),
            (200, arn.as_str()),
            "case {case:?}: GetPublisher resolves the ARN the create minted and echoes it, got \
             {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
    }

    let listed = listed_publisher_arns(&router, "every created publisher").await;
    for arn in &listed {
        assert!(
            satisfies_publisher_arn_pattern(arn),
            "case {:?}: every listed summary carries a publisher ARN, got {arn:?}",
            "the listing"
        );
    }
    assert_eq!(
        listed.len(),
        DOMAINS.len(),
        "case {:?}: every publisher created is listed once, got {listed:?}",
        "the listing"
    );
}

#[tokio::test]
async fn every_operation_that_addresses_a_publisher_resolves_its_arn() {
    let router = router();
    let case = "the tag plane and the delete";
    let created = created_publisher(
        &router,
        case,
        json!({ "value": { "domain": "tagged.acme.example" }, "tags": { "team": "catalog" } }),
    )
    .await;
    let arn = created.str_field("publisherArn").to_string();

    // Reading the tags of the publisher the create minted: the ARN resolves on the tag
    // plane, which addresses every taggable resource of this service through one parse.
    let listed = call(&router, "GET", &format!("/tags/{arn}"), None).await;
    assert_eq!(
        (listed.status, listed.body["tags"].clone()),
        (200, json!({ "team": "catalog" })),
        "case {case:?}: ListTagsForResource reports the tags the create attached, got {} {:?} \
         with {:?}",
        listed.status,
        listed.code,
        listed.body
    );

    // Writing and removing tags through the same ARN, and reading each write back.
    let tagged = call(
        &router,
        "POST",
        &format!("/tags/{arn}"),
        Some(json!({ "tags": { "tier": "gold" } })),
    )
    .await;
    assert_eq!(
        (tagged.status, tagged.body.clone()),
        (204, Value::Null),
        "case {case:?}: TagResource answers an empty 204, got {} {:?} with {:?}",
        tagged.status,
        tagged.code,
        tagged.body
    );
    let after_tag = call(&router, "GET", &format!("/tags/{arn}"), None).await;
    assert_eq!(
        after_tag.body["tags"],
        json!({ "team": "catalog", "tier": "gold" }),
        "case {case:?}: the tag written is the one a read reports, got {:?}",
        after_tag.body
    );
    let untagged = call(
        &router,
        "DELETE",
        &format!("/tags/{arn}?tagKeys=tier"),
        None,
    )
    .await;
    assert_eq!(
        (untagged.status, untagged.body.clone()),
        (204, Value::Null),
        "case {case:?}: UntagResource answers an empty 204, got {} {:?} with {:?}",
        untagged.status,
        untagged.code,
        untagged.body
    );
    let after_untag = call(&router, "GET", &format!("/tags/{arn}"), None).await;
    assert_eq!(
        after_untag.body["tags"],
        json!({ "team": "catalog" }),
        "case {case:?}: the key removed is gone and the rest stay, got {:?}",
        after_untag.body
    );
    // A read of the publisher itself reports the same tag set, so the tag plane wrote to the
    // publisher the ARN names and not beside it.
    let got = get_publisher(&router, &arn).await;
    assert_eq!(
        got.body["tags"],
        json!({ "team": "catalog" }),
        "case {case:?}: GetPublisher reports the tags the tag plane left, got {:?}",
        got.body
    );

    // An ARN of the same shape that names no publisher of this account resolves to nothing,
    // wherever it is addressed. The rows differ along WHICH segment names nothing — the
    // minted id, or the domain — so neither alone resolves a publisher.
    let unknown: [(&str, String); 2] = [
        (
            "another id for the same domain",
            publisher_arn("tagged.acme.example", "0123456789ab"),
        ),
        (
            "the same id for another domain",
            publisher_arn("absent.acme.example", id_of(&arn)),
        ),
    ];
    for (row, missing) in unknown {
        for (operation, reply) in [
            ("GetPublisher", get_publisher(&router, &missing).await),
            (
                "ListTagsForResource",
                call(&router, "GET", &format!("/tags/{missing}"), None).await,
            ),
        ] {
            assert_eq!(
                (reply.status, reply.code.as_str(), reply.message()),
                (404, "ResourceNotFoundException", PUBLISHER_NOT_FOUND),
                "case {row:?}/{operation}: a publisher ARN naming nothing is not found, got {} \
                 {:?} with {:?}",
                reply.status,
                reply.code,
                reply.body
            );
        }
    }

    // The delete is addressed by the same ARN, and once the removal the clock owes has run
    // the ARN names nothing — so a publisher created again for that domain is a different
    // resource, with an ARN of its own.
    let deleted = delete_publisher(&router, &arn).await;
    assert_eq!(
        (deleted.status, deleted.body.clone()),
        (204, Value::Null),
        "case {case:?}: DeletePublisher answers an empty 204, got {} {:?} with {:?}",
        deleted.status,
        deleted.code,
        deleted.body
    );
    let gone = gone_publisher(&router, case, &arn).await;
    assert_eq!(
        (gone.code.as_str(), gone.message()),
        ("ResourceNotFoundException", PUBLISHER_NOT_FOUND),
        "case {case:?}: the deleted publisher is reported as not found, got {:?}",
        gone.body
    );

    let recreated = created_publisher(
        &router,
        "a publisher created again for a deleted domain",
        json!({ "value": { "domain": "tagged.acme.example" } }),
    )
    .await;
    let new_arn = recreated.str_field("publisherArn").to_string();
    assert_ne!(
        new_arn, arn,
        "case {:?}: expected an ARN the deleted publisher never held, got {new_arn:?}",
        "a publisher created again for a deleted domain"
    );
    let resolved = get_publisher(&router, &new_arn).await;
    assert_eq!(
        resolved.status, 200,
        "case {:?}: the new ARN resolves, got {} {:?} with {:?}",
        "a publisher created again for a deleted domain",
        resolved.status,
        resolved.code,
        resolved.body
    );
    let stale = get_publisher(&router, &arn).await;
    assert_eq!(
        stale.status, 404,
        "case {:?}: the ARN of the deleted publisher still names nothing, got {} {:?} with {:?}",
        "a publisher created again for a deleted domain",
        stale.status,
        stale.code,
        stale.body
    );
}

#[tokio::test]
async fn a_challenge_value_carries_the_scheme_and_a_token_of_its_own() {
    let router = router();
    let mut issued: BTreeSet<String> = BTreeSet::new();

    for (case, domain) in DOMAINS {
        let created =
            created_publisher(&router, case, json!({ "value": { "domain": domain } })).await;
        let challenge = created.body["domainChallenge"].clone();
        let value = challenge["recordValue"].as_str().unwrap_or_default();
        let Some(token) = value.strip_prefix(CHALLENGE_SCHEME) else {
            panic!(
                "case {case:?}: a challenge value opens with {CHALLENGE_SCHEME:?}, got {value:?}"
            );
        };
        // base64url (RFC 4648 §5), which is what a DNS TXT value carries a token in: the
        // alphabet is the unreserved one, so the value needs no quoting.
        assert!(
            !token.is_empty()
                && token.bytes().all(|byte| byte.is_ascii_alphanumeric()
                    || byte == b'-'
                    || byte == b'_'),
            "case {case:?}: the token after the scheme is base64url, got {token:?}"
        );
        assert!(
            issued.insert(token.to_string()),
            "case {case:?}: every publisher gets a token of its own, got {token:?} again"
        );
        assert_eq!(
            challenge["recordName"].as_str().unwrap_or_default(),
            format!("_acme-challenge.{domain}"),
            "case {case:?}: the challenge names the TXT record on the publisher's domain, got \
             {challenge:?}"
        );
    }
}

#[tokio::test]
async fn a_publishers_instants_travel_in_the_form_their_target_shape_declares() {
    let router = router();

    // The registry surface, whose instants target `DateTimestamp` (`@timestampFormat
    // "date-time"`), is created first so both forms are asserted against one emulator.
    let registry = call(
        &router,
        "POST",
        "/registries",
        Some(json!({ "name": "instant-forms" })),
    )
    .await;
    assert_eq!(
        registry.status, 202,
        "case {:?}: CreateRegistry answers 202, got {} {:?}",
        "the registry", registry.status, registry.body
    );
    let registry_id = id_of(registry.str_field("registryArn")).to_string();
    let got_registry = call(
        &router,
        "GET",
        &format!("/registries/{}", encode_label(&registry_id)),
        None,
    )
    .await;
    for member in ["createdAt", "updatedAt"] {
        assert!(
            got_registry.body[member].is_string(),
            "case {:?}: a member targeting DateTimestamp is a date-time string, got {:?}",
            format!("GetRegistry.{member}"),
            got_registry.body[member]
        );
    }

    // Rows differ along the operation that answers and where the instant sits, so the rule
    // holds for the whole publisher surface and not for one answer.
    let created = created_publisher(
        &router,
        "the publisher under test",
        json!({ "value": { "domain": "instants.acme.example" } }),
    )
    .await;
    let arn = created.str_field("publisherArn").to_string();
    let got = get_publisher(&router, &arn).await;
    let listed = call(&router, "GET", "/publishers", None).await;
    let summary = listed.body["items"][0].clone();

    let cases: [(&str, Value); 5] = [
        ("CreatePublisher.createdAt", created.body["createdAt"].clone()),
        ("CreatePublisher.updatedAt", created.body["updatedAt"].clone()),
        ("GetPublisher.createdAt", got.body["createdAt"].clone()),
        ("GetPublisher.updatedAt", got.body["updatedAt"].clone()),
        ("ListPublishers.items[0].createdAt", summary["createdAt"].clone()),
    ];
    for (case, value) in cases {
        let seconds = value.as_f64();
        assert!(
            value.is_number() && seconds.is_some_and(|seconds| seconds > 0.0),
            "case {case:?}: a format-less timestamp member travels as epoch seconds, got \
             {value:?}"
        );
    }
    assert_eq!(
        created.body["createdAt"], got.body["createdAt"],
        "case {:?}: every report of one stored instant carries the same value, got {:?} and {:?}",
        "the publisher's createdAt", created.body["createdAt"], got.body["createdAt"]
    );
}

/// RULE: the publisher surface's two state refusals are FIXED text naming the resource class
/// — a reference that resolves to no publisher, and a create for an identifier the account
/// already holds — so neither carries the ARN, the domain or anything else the request sent.
///
/// The rows differ along the domain the request names and, for the conflict, along the case
/// it is given in: a DNS name is case-insensitive, so the second create names the one domain
/// the account already publishes however it is spelled, and the refusal reads the same.
#[tokio::test]
async fn the_publisher_refusals_state_fixed_text_and_echo_nothing_of_the_request() {
    for (case, domain) in DOMAINS {
        let router = router();
        let created = created_publisher(
            &router,
            case,
            json!({ "value": { "domain": domain } }),
        )
        .await;
        let arn = created.str_field("publisherArn").to_string();

        // A second create for the same domain, in each spelling of it.
        for cased in [domain.to_string(), domain.to_uppercase(), domain.to_lowercase()] {
            let duplicate =
                create_publisher(&router, json!({ "value": { "domain": cased } })).await;
            assert_eq!(
                (duplicate.status, duplicate.code.as_str(), duplicate.message()),
                (409, "ConflictException", DUPLICATE_PUBLISHER),
                "case {case:?}/{cased:?}: a second publisher for the domain is refused in the \
                 service's fixed words, got {} {:?} with {:?}",
                duplicate.status,
                duplicate.code,
                duplicate.body
            );
            for leaked in [cased.as_str(), domain, arn.as_str()] {
                assert!(
                    !duplicate.message().contains(leaked),
                    "case {case:?}/{cased:?}: the refusal carries no part of the request \
                     ({leaked:?}), got {:?}",
                    duplicate.message()
                );
            }
        }

        // And a read of a publisher of that same shape which this account does not hold.
        let missing = publisher_arn(domain, "0123456789ab");
        let absent = get_publisher(&router, &missing).await;
        assert_eq!(
            (absent.status, absent.code.as_str(), absent.message()),
            (404, "ResourceNotFoundException", PUBLISHER_NOT_FOUND),
            "case {case:?}: a publisher ARN naming nothing is refused in the service's fixed \
             words, got {} {:?} with {:?}",
            absent.status,
            absent.code,
            absent.body
        );
        assert!(
            !absent.message().contains(&missing) && !absent.message().contains(domain),
            "case {case:?}: the not-found carries no part of the ARN it was handed, got {:?}",
            absent.message()
        );
    }
}
