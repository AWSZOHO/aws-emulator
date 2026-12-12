// SPDX-License-Identifier: CC0-1.0

//! What a `ClientToken` is worth on `CreateProtectConfiguration`, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! Two rules are pinned here, over a table that spans the members a create request can
//! carry rather than one recorded request:
//!
//! * a create mints its identifier as the resource type's SHORT prefix, a hyphen and
//!   [`MINTED_BODY_LENGTH`] lowercase hexadecimal characters drawn fresh per creation, while
//!   the ARN derived from it carries the resource type's own LONG segment, so an id and the
//!   ARN's resource type stay distinct (the sibling suite `minted_identifier_shapes` pins
//!   this for every resource this service mints an id for; here it is pinned against the
//!   whole create surface of this one resource);
//! * one identifier is minted per resource CREATED: a token replayed with the SAME request
//!   answers the resource that token already created with every member unchanged, and a
//!   token replayed with a DIFFERENT request is refused as a conflict, mints nothing and
//!   leaves the first resource — its tags included — exactly as it was.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "ap-southeast-2";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// How many characters a minted identifier's body holds, as this service mints it.
const MINTED_BODY_LENGTH: usize = sms_voice::state::MINTED_ID_BODY_LENGTH;

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Every `ProtectConfigurationId` the account holds, as the unselective describe
    /// reports them.
    async fn all_ids(&self) -> BTreeSet<String> {
        let listed = self
            .ok("DescribeProtectConfigurations", serde_json::json!({}))
            .await;
        listed
            .get("ProtectConfigurations")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected ProtectConfigurations in {listed}"))
            .iter()
            .map(|record| member(record, "ProtectConfigurationId"))
            .collect()
    }

    /// The record one stored protect configuration reports, as the selecting describe
    /// answers it.
    async fn described(&self, id: &str) -> serde_json::Value {
        let described = self
            .ok(
                "DescribeProtectConfigurations",
                serde_json::json!({"ProtectConfigurationIds": [id]}),
            )
            .await;
        described
            .get("ProtectConfigurations")
            .and_then(serde_json::Value::as_array)
            .and_then(|entries| entries.first())
            .cloned()
            .unwrap_or_else(|| panic!("expected a stored protect configuration in {described}"))
    }

    /// The tags `ListTagsForResource` reports for one ARN, key-ordered.
    async fn tags(&self, resource_arn: &str) -> Vec<(String, String)> {
        let reported = self
            .ok(
                "ListTagsForResource",
                serde_json::json!({"ResourceArn": resource_arn}),
            )
            .await;
        tags_of(&reported)
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// A boolean member of a response body.
fn flag(body: &serde_json::Value, name: &str) -> bool {
    body.get(name)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| panic!("expected a boolean member {name} in {body}"))
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// The `Tags` of a body as key-ordered pairs; a body with no `Tags` member carries none,
/// which is how this service reports a resource that holds no tag at all.
fn tags_of(body: &serde_json::Value) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = body
        .get("Tags")
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| (member(entry, "Key"), member(entry, "Value")))
                .collect()
        })
        .unwrap_or_default();
    pairs.sort();
    pairs
}

/// The ARN a stored protect configuration carries: the signing region, the emulator's
/// account id and the resource type's LONG segment, which is not the id's own prefix.
fn protect_configuration_arn(id: &str) -> String {
    format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:protect-configuration/{id}")
}

/// The hexadecimal body of `id` when it has the shape the rule requires: the short type
/// prefix `protect`, a hyphen, and [`MINTED_BODY_LENGTH`] LOWERCASE hexadecimal characters.
fn minted_body(id: &str) -> Option<&str> {
    let body = id.strip_prefix("protect-")?;
    let hexadecimal = body.len() == MINTED_BODY_LENGTH
        && body.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f'));
    hexadecimal.then_some(body)
}

/// One tag a row carries: its key, its value, and how many times that value is repeated —
/// which is how a row reaches the modelled `TagValue` maximum
/// (`smithy_query(query="shape",shape="Tag")`: `Key` len 1..128 `^.+$`, `Value` len ..256
/// `^.*$`) without a 256-character literal in the table.
struct TagSpec {
    key: &'static str,
    value: &'static str,
    repeat: usize,
}

/// One row of the create table: the optional members one `CreateProtectConfiguration`
/// request carries beside its `ClientToken`.
struct Row {
    case: &'static str,
    /// The `DeletionProtectionEnabled` the request names, or `None` for a request that
    /// names none and so takes the documented default (false).
    deletion_protection_enabled: Option<bool>,
    tags: &'static [TagSpec],
}

/// Every row is one create request, spanning the members a create can carry: none at all,
/// each value of the flag, no tag through several, and a tag value at each end of the
/// modelled `TagValue` length (0 and 256).
const ROWS: &[Row] = &[
    Row {
        case: "no optional member named at all",
        deletion_protection_enabled: None,
        tags: &[],
    },
    Row {
        case: "deletion protection off, untagged",
        deletion_protection_enabled: Some(false),
        tags: &[],
    },
    Row {
        case: "deletion protection on, one tag",
        deletion_protection_enabled: Some(true),
        tags: &[TagSpec {
            key: "Name",
            value: "inbound-protection",
            repeat: 1,
        }],
    },
    Row {
        case: "two tags, deletion protection left to its default",
        deletion_protection_enabled: None,
        tags: &[
            TagSpec {
                key: "owner",
                value: "messaging-platform",
                repeat: 1,
            },
            TagSpec {
                key: "stage",
                value: "canary",
                repeat: 1,
            },
        ],
    },
    Row {
        case: "a tag whose value is empty, the modelled TagValue minimum",
        deletion_protection_enabled: Some(false),
        tags: &[TagSpec {
            key: "unset",
            value: "",
            repeat: 1,
        }],
    },
    Row {
        case: "a tag whose value is 256 characters, the modelled TagValue maximum",
        deletion_protection_enabled: Some(true),
        tags: &[TagSpec {
            key: "a key written out at some length so the row is not the short one",
            value: "w",
            repeat: 256,
        }],
    },
];

/// The key/value pairs one row's tags stand for, in the order the request carries them.
fn pairs(row: &Row) -> Vec<(String, String)> {
    row.tags
        .iter()
        .map(|tag| (tag.key.to_string(), tag.value.repeat(tag.repeat)))
        .collect()
}

/// One row's create request, under `token`.
fn create_request(row: &Row, token: &str) -> serde_json::Value {
    let mut request = serde_json::json!({"ClientToken": token});
    let object = request
        .as_object_mut()
        .expect("the create request is a JSON object");
    if let Some(enabled) = row.deletion_protection_enabled {
        object.insert(
            "DeletionProtectionEnabled".to_string(),
            serde_json::Value::Bool(enabled),
        );
    }
    if !row.tags.is_empty() {
        object.insert(
            "Tags".to_string(),
            serde_json::Value::Array(
                pairs(row)
                    .into_iter()
                    .map(|(key, value)| serde_json::json!({"Key": key, "Value": value}))
                    .collect(),
            ),
        );
    }
    request
}

#[tokio::test]
async fn each_create_mints_a_drawn_identifier_and_the_long_segment_arn() {
    let emulator = Emulator::new();
    // Every id minted in this pass: one account's creates, so no two may repeat and no
    // two may be adjacent values.
    let mut drawn: Vec<u128> = Vec::new();
    let mut minted: BTreeSet<String> = BTreeSet::new();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let created = emulator
            .ok(
                "CreateProtectConfiguration",
                create_request(row, &format!("fresh-{index}")),
            )
            .await;
        let id = member(&created, "ProtectConfigurationId");

        let body = minted_body(&id).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a ProtectConfigurationId of the form \
                 protect-<{MINTED_BODY_LENGTH} lowercase hex>, got {id:?}"
            )
        });
        assert!(
            (1..=64).contains(&id.len())
                && id
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-'),
            "case {case:?}: the id must stay within the modelled ProtectConfigurationId \
             (len 1..64, ^[A-Za-z0-9_-]+$), got {id:?}"
        );
        // The ARN carries the LONG resource-type segment, so a client splitting an id off
        // an ARN does not find that segment repeated inside the id.
        assert_eq!(
            member(&created, "ProtectConfigurationArn"),
            protect_configuration_arn(&id),
            "case {case:?}: expected the ARN to carry the protect-configuration segment and \
             the minted id, got {created}"
        );

        // The rest of the created record is what the request asked for, read back through
        // the describe that reports the stored one.
        let expected_protection = row.deletion_protection_enabled.unwrap_or(false);
        assert_eq!(
            (
                flag(&created, "DeletionProtectionEnabled"),
                flag(&created, "AccountDefault"),
                tags_of(&created),
            ),
            (expected_protection, false, {
                let mut expected = pairs(row);
                expected.sort();
                expected
            }),
            "case {case:?}: expected the record the create stored, got {created}"
        );
        let described = emulator.described(&id).await;
        assert_eq!(
            (
                member(&described, "ProtectConfigurationId"),
                member(&described, "ProtectConfigurationArn"),
                flag(&described, "DeletionProtectionEnabled"),
                described.get("CreatedTimestamp").cloned(),
            ),
            (
                id.clone(),
                protect_configuration_arn(&id),
                expected_protection,
                created.get("CreatedTimestamp").cloned(),
            ),
            "case {case:?}: a later read must report the created record, got {described}"
        );

        assert!(
            minted.insert(id.clone()),
            "case {case:?}: the id {id:?} was already minted for another configuration"
        );
        drawn.push(
            u128::from_str_radix(body, 16)
                .expect("a 32-character hexadecimal body is a 128-bit value"),
        );
    }

    // A drawn body is not a counter: no two consecutive creates land on adjacent values.
    // Two independent 128-bit draws are adjacent with probability ~2^-126.
    for pair in drawn.windows(2) {
        let (first, second) = (pair[0], pair[1]);
        assert_ne!(
            second,
            first.wrapping_add(1),
            "a minted id body must be drawn, not counted, got {first:#034x} then {second:#034x}"
        );
    }
}

/// The message this service refuses a token reused for another request with, which is a
/// requirement of the error and not of one recording.
const CONFLICT_MESSAGE: &str = "Token used for different request";

/// How a row's request is varied so it becomes a DIFFERENT request under the same token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variation {
    /// One more tag than the first request carried.
    TagAdded,
    /// The first request's last tag dropped (only for a row that carries one).
    TagDropped,
    /// The deletion-protection setting the first request's record holds, inverted.
    ProtectionFlipped,
}

#[tokio::test]
async fn a_replayed_client_token_answers_the_first_configuration_unchanged() {
    let emulator = Emulator::new();
    // Every configuration this pass creates, so the invariant "a refused create created
    // nothing" is weighed against the whole account and not against one record.
    let mut live: BTreeSet<String> = BTreeSet::new();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let token = format!("replayed-{index}");
        let request = create_request(row, &token);
        let first = emulator
            .ok("CreateProtectConfiguration", request.clone())
            .await;
        let id = member(&first, "ProtectConfigurationId");
        let arn = member(&first, "ProtectConfigurationArn");
        live.insert(id.clone());

        // The same token with the same request is the same request: every member of the
        // answer — the minted id and ARN, the creation time, both flags and the tags — is
        // the one the first create reported, and nothing was created.
        let replayed = emulator
            .ok("CreateProtectConfiguration", request.clone())
            .await;
        assert_eq!(
            replayed, first,
            "case {case:?}: a replayed token must answer the configuration it already \
             created, unchanged"
        );
        assert_eq!(
            emulator.all_ids().await,
            live,
            "case {case:?}: a replayed token must not create a second configuration"
        );

        // The same token with any difference in the members that shape the configuration
        // is a different request: refused, and refused without a trace.
        let mut variations = vec![Variation::TagAdded, Variation::ProtectionFlipped];
        if !row.tags.is_empty() {
            variations.push(Variation::TagDropped);
        }
        for variation in variations {
            let mut different = request.clone();
            let object = different
                .as_object_mut()
                .expect("the create request is a JSON object");
            match variation {
                Variation::TagAdded => {
                    let mut tags = pairs(row);
                    tags.push(("variant".to_string(), "second".to_string()));
                    object.insert(
                        "Tags".to_string(),
                        serde_json::Value::Array(
                            tags.into_iter()
                                .map(|(key, value)| serde_json::json!({"Key": key, "Value": value}))
                                .collect(),
                        ),
                    );
                }
                Variation::TagDropped => {
                    let mut tags = pairs(row);
                    tags.pop();
                    match tags.is_empty() {
                        true => {
                            object.remove("Tags");
                        }
                        false => {
                            object.insert(
                                "Tags".to_string(),
                                serde_json::Value::Array(
                                    tags.into_iter()
                                        .map(|(key, value)| {
                                            serde_json::json!({"Key": key, "Value": value})
                                        })
                                        .collect(),
                                ),
                            );
                        }
                    }
                }
                Variation::ProtectionFlipped => {
                    object.insert(
                        "DeletionProtectionEnabled".to_string(),
                        serde_json::Value::Bool(!row.deletion_protection_enabled.unwrap_or(false)),
                    );
                }
            }

            let (status, refused) = emulator
                .call("CreateProtectConfiguration", different)
                .await;
            assert_eq!(
                (
                    status,
                    error_code(&refused),
                    refused
                        .get("Message")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("<no Message>")
                        .to_string(),
                ),
                (
                    400,
                    "ConflictException".to_string(),
                    CONFLICT_MESSAGE.to_string()
                ),
                "case {case:?}/{variation:?}: a token reused for another request must be \
                 refused as a conflict, got {refused}"
            );

            // The refusal created nothing and changed nothing: the account still holds
            // exactly the configurations created so far, the first one reports the record
            // it reported before, and the tag the refused request named is not on it.
            assert_eq!(
                emulator.all_ids().await,
                live,
                "case {case:?}/{variation:?}: a refused create must create nothing"
            );
            // `ProtectConfigurationInformation` carries no `Tags` member
            // (`smithy_query(query="shape",shape="ProtectConfigurationInformation")`), so
            // the describe weighs the record's identity and flags and
            // `ListTagsForResource` below weighs its tags.
            let described = emulator.described(&id).await;
            assert_eq!(
                (
                    member(&described, "ProtectConfigurationId"),
                    member(&described, "ProtectConfigurationArn"),
                    flag(&described, "DeletionProtectionEnabled"),
                    flag(&described, "AccountDefault"),
                    described.get("CreatedTimestamp").cloned(),
                ),
                (
                    id.clone(),
                    arn.clone(),
                    flag(&first, "DeletionProtectionEnabled"),
                    flag(&first, "AccountDefault"),
                    first.get("CreatedTimestamp").cloned(),
                ),
                "case {case:?}/{variation:?}: a refused create must leave the first \
                 configuration as it was, got {described}"
            );
            let mut expected_tags = pairs(row);
            expected_tags.sort();
            assert_eq!(
                emulator.tags(&arn).await,
                expected_tags,
                "case {case:?}/{variation:?}: a refused create must not change the first \
                 configuration's tags"
            );
        }

        // A FRESH token with the very same parameters is a new resource, with an
        // identifier of its own.
        let fresh = emulator
            .ok(
                "CreateProtectConfiguration",
                create_request(row, &format!("fresh-after-{index}")),
            )
            .await;
        let fresh_id = member(&fresh, "ProtectConfigurationId");
        assert!(
            minted_body(&fresh_id).is_some() && fresh_id != id,
            "case {case:?}: a fresh token must mint a second drawn identifier, got \
             {fresh_id:?} beside {id:?}"
        );
        live.insert(fresh_id);
        assert_eq!(
            emulator.all_ids().await,
            live,
            "case {case:?}: the account must hold exactly the configurations created so far"
        );
    }
}
