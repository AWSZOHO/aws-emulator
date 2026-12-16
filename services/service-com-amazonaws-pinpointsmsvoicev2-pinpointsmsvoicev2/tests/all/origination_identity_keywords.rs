// SPDX-License-Identifier: CC0-1.0

//! The keyword set an origination identity holds, end to end over the wire.
//!
//! Three rules, each exercised over a SET of identities rather than one:
//!
//! * every origination identity this account holds is provisioned with the keywords AWS
//!   reserves — `HELP`, which answers the end recipient (`AUTOMATIC_RESPONSE`), and `STOP`,
//!   which opts them out (`OPT_OUT`) — whatever kind of number it is and however a read
//!   names it (`DeleteKeyword`: the two "can't be deleted or modified");
//! * a pool created around an origination identity holds that identity's WHOLE keyword set,
//!   each configuration with the message and action it was put with — "the new pool inherits
//!   its configuration from the specified origination identity. This includes keywords …"
//!   (`CreatePool`) — so a keyword put on the number before the create is one a read
//!   addressed at the pool resolves rather than refuses;
//! * a write addressed at one of the reserved keywords is refused with the modelled conflict
//!   and changes nothing, since AWS documents them as neither deletable nor modifiable.
//!
//! Every case drives the real wire path: an `awsJson1_0` request through
//! `MultiServiceRouter::dispatch`, so what is asserted is what an SDK client sees.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the caller's credential scope names.
const REGION: &str = "us-east-1";

/// The `MessageType` every identity in this suite is leased and pooled under: the pool
/// inherits the identity's message type, so the two cannot disagree.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// The reserved keywords every origination identity carries, as
/// `(keyword, KeywordAction)`. The pair is what `DeleteKeyword` names as undeletable and
/// what `SelfManagedOptOutsEnabled` describes this service doing for each: a customizable
/// reply for `HELP`, an opt-out for `STOP`. `KeywordAction`'s value set is
/// `smithy_query(query="shape",shape="KeywordAction")`.
const RESERVED: &[(&str, &str)] = &[("HELP", "AUTOMATIC_RESPONSE"), ("STOP", "OPT_OUT")];

/// A pinpoint-sms-voice-v2 emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification belongs to the emulator, not to this check.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One `awsJson1_0` call, answering its status and parsed body.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let payload = serde_json::to_vec(&body).expect("a serializable request body");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://sms-voice.{REGION}.amazonaws.com/"))
            .header("host", format!("sms-voice.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One call that has to succeed, answering its body.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, answered) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must answer 200, got {status} {answered}"
        );
        answered
    }

    /// The whole keyword set one origination identity holds, as
    /// `keyword -> (message, action)`, read through an unpaged `DescribeKeywords`.
    async fn keywords_of(&self, case: &str, identity: &str) -> BTreeMap<String, (String, String)> {
        let answered = self
            .ok(case, "DescribeKeywords", json!({ "OriginationIdentity": identity }))
            .await;
        let reported = answered["Keywords"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeKeywords answers with a Keywords list, got {answered}")
            })
            .clone();
        reported
            .iter()
            .map(|entry| {
                let keyword = entry["Keyword"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every KeywordInformation carries a Keyword, got {entry}")
                    })
                    .to_string();
                let message = entry["KeywordMessage"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every KeywordInformation carries a KeywordMessage, got {entry}")
                    })
                    .to_string();
                let action = entry["KeywordAction"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every KeywordInformation carries a KeywordAction, got {entry}")
                    })
                    .to_string();
                (keyword, (message, action))
            })
            .collect()
    }

    /// Lease one number of `number_type`, answering `(id, ARN, the number itself)`.
    async fn lease(&self, case: &str, number_type: &str) -> (String, String, String) {
        let answered = self
            .ok(
                case,
                "RequestPhoneNumber",
                json!({
                    "IsoCountryCode": "US",
                    "MessageType": MESSAGE_TYPE,
                    "NumberCapabilities": ["SMS"],
                    "NumberType": number_type,
                }),
            )
            .await;
        let member = |name: &str| {
            answered[name]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: RequestPhoneNumber answers with {name}, got {answered}")
                })
                .to_string()
        };
        (
            member("PhoneNumberId"),
            member("PhoneNumberArn"),
            // `PhoneOrPoolIdOrArn` is `^[A-Za-z0-9_:/-]+$`, so the number names the identity
            // without its leading `+`.
            member("PhoneNumber").trim_start_matches('+').to_string(),
        )
    }
}

/// Every origination identity the account holds carries exactly the reserved keywords when
/// it is minted — whatever kind of number it is, and however a read names the identity.
#[tokio::test]
async fn a_fresh_origination_identity_carries_the_reserved_keywords() {
    let emulator = Emulator::new();

    // The rows differ along the kind of number the identity is, which is what the rule
    // generalises over: the `RequestableNumberType` values this service leases
    // (`smithy_query(query="shape",shape="RequestableNumberType")`), including the one
    // served without carrier provisioning.
    for number_type in ["SIMULATOR", "LONG_CODE", "TOLL_FREE", "TEN_DLC"] {
        let case = format!("a fresh {number_type} lease");
        let (id, arn, number) = emulator.lease(&case, number_type).await;

        // Each form a `PhoneOrPoolIdOrArn` names the one identity by reaches the one
        // record, so each reports the same reserved set.
        for (named, identity) in [
            ("its id", id.as_str()),
            ("its ARN", arn.as_str()),
            ("the number itself", number.as_str()),
        ] {
            let case = format!("{case} read by {named}");
            let held = emulator.keywords_of(&case, identity).await;
            assert_reserved_only(&case, &held);
        }

        // And the reserved keywords are selectable by name, however they are spelled: a
        // keyword's identity is case-insensitive.
        for (keyword, action) in RESERVED {
            let case = format!("{case}: {keyword} selected by name");
            let answered = emulator
                .ok(
                    &case,
                    "DescribeKeywords",
                    json!({
                        "OriginationIdentity": id,
                        "Keywords": [keyword.to_lowercase()],
                    }),
                )
                .await;
            assert_eq!(
                (
                    answered["Keywords"][0]["Keyword"].as_str(),
                    answered["Keywords"][0]["KeywordAction"].as_str(),
                ),
                (Some(*keyword), Some(*action)),
                "case {case:?}: expected the reserved keyword and its action, got {answered}"
            );
        }
    }
}

/// A pool holds the whole keyword set of the origination identity it was created around:
/// the reserved keywords and every configuration a caller put on the number before the
/// create, each with the message and the action it was put with.
#[tokio::test]
async fn a_pool_inherits_the_keywords_of_the_identity_it_is_created_around() {
    let emulator = Emulator::new();

    // The rows differ along the `KeywordAction` the caller's keyword carries — the whole
    // `KeywordAction` value set — and along the kind of number the pool is built on.
    let put: &[(&str, &str, &str)] = &[
        ("INFO", "Here is the information you asked for.", "AUTOMATIC_RESPONSE"),
        ("JOIN", "You are now subscribed.", "OPT_IN"),
        ("CANCEL", "You will receive no further messages.", "OPT_OUT"),
    ];

    for number_type in ["SIMULATOR", "LONG_CODE"] {
        let case = format!("a pool around a {number_type} number");
        let (id, _, _) = emulator.lease(&case, number_type).await;

        // The keywords are configured on the NUMBER, before the pool exists.
        for (keyword, message, action) in put {
            emulator
                .ok(
                    &case,
                    "PutKeyword",
                    json!({
                        "OriginationIdentity": id,
                        "Keyword": keyword,
                        "KeywordMessage": message,
                        "KeywordAction": action,
                    }),
                )
                .await;
        }

        let pool = emulator
            .ok(
                &case,
                "CreatePool",
                json!({ "OriginationIdentity": id, "MessageType": MESSAGE_TYPE }),
            )
            .await;
        let pool_id = pool["PoolId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreatePool answers with a PoolId, got {pool}"))
            .to_string();
        let pool_arn = pool["PoolArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreatePool answers with a PoolArn, got {pool}")
            })
            .to_string();

        // What the pool holds: the reserved keywords plus every configuration the number
        // carried, read back through either form that names the pool.
        let mut expected: BTreeMap<String, String> = RESERVED
            .iter()
            .map(|(keyword, action)| ((*keyword).to_string(), (*action).to_string()))
            .collect();
        for (keyword, _, action) in put {
            expected.insert((*keyword).to_string(), (*action).to_string());
        }
        for (named, identity) in [
            ("its id", pool_id.as_str()),
            ("its ARN", pool_arn.as_str()),
        ] {
            let case = format!("{case} read by {named}");
            let held = emulator.keywords_of(&case, identity).await;
            let actions: BTreeMap<String, String> = held
                .iter()
                .map(|(keyword, (_, action))| (keyword.clone(), action.clone()))
                .collect();
            assert_eq!(
                actions, expected,
                "case {case:?}: expected the inherited keyword set {expected:?}, got {held:?}"
            );
            // The message travels with the action: the pool holds the configuration, not
            // just the keyword's name.
            for (keyword, message, _) in put {
                let reported = held.get(*keyword).map(|(message, _)| message.as_str());
                assert_eq!(
                    reported,
                    Some(*message),
                    "case {case:?}: expected {keyword} to carry the message it was put with, \
                     got {reported:?}"
                );
            }
        }

        // A read that NAMES an inherited keyword on the pool resolves it, in any spelling,
        // rather than reporting it as a keyword the identity does not hold.
        for (keyword, message, action) in put {
            let case = format!("{case}: {keyword} named on the pool");
            let answered = emulator
                .ok(
                    &case,
                    "DescribeKeywords",
                    json!({
                        "OriginationIdentity": pool_id,
                        "Keywords": [keyword.to_lowercase()],
                    }),
                )
                .await;
            assert_eq!(
                (
                    answered["Keywords"][0]["Keyword"].as_str(),
                    answered["Keywords"][0]["KeywordMessage"].as_str(),
                    answered["Keywords"][0]["KeywordAction"].as_str(),
                ),
                (Some(*keyword), Some(*message), Some(*action)),
                "case {case:?}: expected the inherited configuration, got {answered}"
            );
        }

        // The number keeps its own copy while it is an origination identity of the pool,
        // so nothing was moved out of it.
        let held = emulator
            .keywords_of(&format!("{case}: the pooled number itself"), &id)
            .await;
        assert_eq!(
            held.len(),
            expected.len(),
            "case {case:?}: expected the number to still hold {} keywords, got {held:?}",
            expected.len()
        );
    }
}

/// A write addressed at a reserved keyword is refused with the modelled conflict and leaves
/// the identity's keyword set exactly as it was: `DeleteKeyword` documents that `HELP` and
/// `STOP` "can't be deleted or modified".
#[tokio::test]
async fn a_write_addressed_at_a_reserved_keyword_is_refused() {
    let emulator = Emulator::new();
    let case = "a write at a reserved keyword";
    let (id, _, _) = emulator.lease(case, "SIMULATOR").await;
    let pool = emulator
        .ok(
            case,
            "CreatePool",
            json!({ "OriginationIdentity": id, "MessageType": MESSAGE_TYPE }),
        )
        .await;
    let pool_id = pool["PoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreatePool answers with a PoolId, got {pool}"))
        .to_string();
    // A second identity that belongs to no pool, so a write addressed at it is weighed on the
    // keyword alone rather than on where the number's keywords live.
    let (standalone, _, _) = emulator.lease(case, "SIMULATOR").await;

    // The rows differ along what the rule generalises over: which reserved keyword the
    // request names, how it spells it (the identity of a keyword ignores case), which kind of
    // origination identity holds it, and which write it is — each with the
    // `ConflictExceptionReason` the model names for that kind of write.
    for (keyword, _) in RESERVED {
        for spelling in [keyword.to_string(), keyword.to_lowercase(), capitalised(keyword)] {
            for identity in [pool_id.as_str(), standalone.as_str()] {
                let holder = if identity == pool_id {
                    "a pool"
                } else {
                    "a phone number"
                };
                for (operation, reason, request) in [
                    (
                        "PutKeyword",
                        "RESOURCE_MODIFICATION_NOT_ALLOWED",
                        json!({
                            "OriginationIdentity": identity,
                            "Keyword": spelling,
                            "KeywordMessage": "a message of the caller's own",
                            "KeywordAction": "AUTOMATIC_RESPONSE",
                        }),
                    ),
                    (
                        "DeleteKeyword",
                        "RESOURCE_DELETION_NOT_ALLOWED",
                        json!({ "OriginationIdentity": identity, "Keyword": spelling }),
                    ),
                ] {
                    let case = format!("{operation} {spelling:?} on {holder}");
                    let (status, body) = emulator.call(operation, request).await;
                    let code = body["__type"]
                        .as_str()
                        .unwrap_or_default()
                        .rsplit('#')
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    assert_eq!(
                        (status, code.as_str()),
                        (400, "ConflictException"),
                        "case {case:?}: expected the modelled conflict, got {status} with {body}"
                    );
                    assert_eq!(
                        (
                            body["Message"].as_str(),
                            body["Reason"].as_str(),
                            body["ResourceType"].as_str(),
                            body["ResourceId"].as_str(),
                        ),
                        (
                            Some(
                                format!(
                                    "Conflict Occurred - Reason=\"{reason}\" \
                                     ResourceType=\"keyword\" ResourceId=\"{spelling}\""
                                )
                                .as_str()
                            ),
                            Some(reason),
                            Some("keyword"),
                            Some(spelling.as_str()),
                        ),
                        "case {case:?}: the conflict restates its own members, got {body}"
                    );
                }
            }
        }
    }

    // Nothing the refusals touched was written: both identities still hold exactly what they
    // were provisioned with.
    for (named, identity) in [
        ("the pool", pool_id.as_str()),
        ("the number", standalone.as_str()),
    ] {
        let held = emulator
            .keywords_of(&format!("{case}: {named} afterwards"), identity)
            .await;
        assert_reserved_only(&format!("{case}: {named} afterwards"), &held);
    }
}

/// One keyword spelled with a leading capital, so a case the request may use is covered.
fn capitalised(keyword: &str) -> String {
    let lowered = keyword.to_lowercase();
    let mut spelled = String::with_capacity(lowered.len());
    for (position, letter) in lowered.chars().enumerate() {
        if position == 0 {
            spelled.extend(letter.to_uppercase());
        } else {
            spelled.push(letter);
        }
    }
    spelled
}

/// What one identity holds is exactly the reserved keywords, each with its action and a
/// response message of its own.
fn assert_reserved_only(case: &str, held: &BTreeMap<String, (String, String)>) {
    let actions: Vec<(&str, &str)> = held
        .iter()
        .map(|(keyword, (_, action))| (keyword.as_str(), action.as_str()))
        .collect();
    assert_eq!(
        actions,
        RESERVED.to_vec(),
        "case {case:?}: expected only the reserved keywords {RESERVED:?}, got {held:?}"
    );
    for (keyword, _) in RESERVED {
        let message = held
            .get(*keyword)
            .map(|(message, _)| message.as_str())
            .unwrap_or_default();
        assert!(
            !message.trim().is_empty(),
            "case {case:?}: expected {keyword} to carry a response message, got {message:?}"
        );
    }
}
