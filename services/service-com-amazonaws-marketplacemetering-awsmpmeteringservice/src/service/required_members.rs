// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a member the request left NAMING NOTHING.
//!
//! Every `ProductCode` member of this service targets a shape whose `@length` minimum the
//! model leaves at 0 (`smithy_query(query="shape", shape="ProductCode")`: `@length` 0..255),
//! so the boundary walk admits an empty value for a member the operation cannot run without:
//! the request names no product at all. A member whose shape already states a minimum of 1
//! (`MeterUsageRequest$UsageDimension`, `ResolveCustomerRequest$RegistrationToken` through its
//! `@pattern`) is refused by that walk and never reaches here.
//!
//! Naming nothing has two forms, and they are two different clauses because they are two
//! different statements about the request:
//!
//! * the member carries a value too SHORT to name anything, which is the clause for a value
//!   the caller submitted ([`empty_required_member`]);
//! * the member carries NO value, which is the clause for one the caller supplied nothing for
//!   ([`absent_required_member`]). A model `@default` does not make it the first form: the
//!   default is the model's stand-in, not something a caller sent, so
//!   `BatchMeterUsageRequest$ProductCode` (`@addedDefault ""`) is in this form whenever the
//!   request omitted it.
//!
//! Which form a request is in is read off the member the request carried, never off the
//! operation ([`member_naming_nothing`]).
//!
//! Each refusal is the constraint clause the boundary states for that form, built through the
//! framework's own clause renderer ([`Violation::message`]) so the member path, the
//! requirement sentence and the punctuation around them stay single-homed there: only WHICH
//! members are judged this way is this service's.
//!
//! It is judged before anything is resolved from the value, so a caller that omitted or
//! blanked the member is told about its request rather than about the seller's catalog.

use smithy_server_runtime::{Violation, ViolationKind};

/// The shortest value a member that must name something can hold: one character.
const NAMED_VALUE_MIN_LENGTH: i64 = 1;

/// The clause refusing `member_path` because the request submitted it empty, or `None` when
/// the request submitted a value.
///
/// `member_path` is the member as the boundary's own clauses name it — lowerCamel, the path
/// the framework's walk would have built for it.
#[must_use]
pub fn empty_required_member(member_path: &str, submitted: &str) -> Option<String> {
    submitted.is_empty().then(|| {
        Violation {
            path: member_path.to_string(),
            kind: ViolationKind::MinLength(NAMED_VALUE_MIN_LENGTH),
            value: Some(submitted.to_string()),
            sensitive: false,
        }
        .message()
    })
}

/// The clause refusing `member_path` because the request carried no value for it at all.
#[must_use]
pub fn absent_required_member(member_path: &str) -> String {
    Violation {
        path: member_path.to_string(),
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    }
    .message()
}

/// The clause refusing `member_path` for a request that named nothing in it, or `None` when
/// it named something.
///
/// `submitted` is the member AS THE REQUEST CARRIED IT — `None` for a member the request did
/// not state, which is the absent form however the model would default it, and `Some(value)`
/// for one it did, which is the empty form when that value names nothing.
#[must_use]
pub fn member_naming_nothing(member_path: &str, submitted: Option<&str>) -> Option<String> {
    match submitted {
        None => Some(absent_required_member(member_path)),
        Some(submitted) => empty_required_member(member_path, submitted),
    }
}

/// How a clause names the `ProductCode` member of every operation that declares one.
pub const PRODUCT_CODE_MEMBER: &str = "productCode";

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::{empty_required_member, PRODUCT_CODE_MEMBER};
    use crate::service::caller_platform::{
        METER_USAGE_UNSUPPORTED_CALLER_MESSAGE, REGISTER_USAGE_UNSUPPORTED_PLATFORM_MESSAGE,
    };
    use crate::state::{
        invalid_product_code_message, ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState,
        Product, PublicKeyEntry,
    };

    /// The dimension the published product of this module's store accepts.
    const DIMENSION: &str = "Users";
    /// The public-key version that product is published with, so `RegisterUsage` gets past
    /// the catalog for it.
    const KEY_VERSION: i32 = 1;
    /// The one code this store's seller published.
    const PUBLISHED_PRODUCT: &str = "7xkh1qv0ab2cd3ef4gh5ij6kl";
    /// The security token a caller signing with the compute platform's own role presents.
    const PLATFORM_SECURITY_TOKEN: &str = "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION";

    /// The account the caller's credentials belong to: the buyer every row meters for.
    fn caller_account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// One form of the `ProductCode` a request submits.
    struct Row {
        case: &'static str,
        product_code: String,
        /// Whether the catalog holds the submitted code.
        published: bool,
    }

    /// The forms the member is submitted in. The rows differ along what the reading of the
    /// member generalises over: whether it names anything at all, and — for a value that
    /// does name something — whether the catalog holds it, plus the FORM of the value (the
    /// usual 25-character code, the published code in another case, a value at the member's
    /// `@length` maximum of 255 and one spelling the punctuation its
    /// `^[-a-zA-Z0-9/=:_.@]*$` pattern allows; both from
    /// `smithy_query(query="shape", shape="ProductCode")`).
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "a member naming nothing",
                product_code: String::new(),
                published: false,
            },
            Row {
                case: "the code the seller published",
                product_code: PUBLISHED_PRODUCT.to_string(),
                published: true,
            },
            Row {
                case: "a code nobody published",
                product_code: "2wk6r4xq7mlfeab3cd4ef5gh6".to_string(),
                published: false,
            },
            Row {
                case: "the published code in another case",
                product_code: PUBLISHED_PRODUCT.to_uppercase(),
                published: false,
            },
            Row {
                case: "a code spelling every punctuation the pattern allows",
                product_code: "-prod/code=1:2_3.4@5".to_string(),
                published: false,
            },
            Row {
                case: "a code at the modelled maximum length",
                product_code: "z".repeat(255),
                published: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the published product.
    fn seeded() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        {
            let state = engine.state::<MeteringState>();
            let mut state = state.lock();
            let mut public_key_versions = BTreeMap::new();
            public_key_versions.insert(
                KEY_VERSION,
                PublicKeyEntry {
                    rotation_timestamp: SystemTime::now() + Duration::from_secs(90 * 24 * 3600),
                },
            );
            state.products.insert(
                PUBLISHED_PRODUCT.to_string(),
                Product {
                    dimensions: [DIMENSION.to_string()].into_iter().collect(),
                    entitled_customers: [caller_account()].into_iter().collect(),
                    public_key_versions,
                },
            );
        }

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, presenting a security token (the presentation of a
    /// temporary, platform-role credential) only when `security_token` is given.
    async fn call_presenting(
        router: &MultiServiceRouter,
        operation: &str,
        body: &Value,
        security_token: Option<&str>,
    ) -> (u16, Value) {
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20250818/us-east-1/aws-marketplace/aws4_request, \
                 SignedHeaders=host;x-amz-date;x-amz-target, Signature=0000",
            )
            .header("host", "metering.marketplace.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"));
        if let Some(token) = security_token {
            request = request.header("x-amz-security-token", token);
        }
        let request = request
            .body(Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                panic!(
                    "{operation} answered a body that is not JSON ({e}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// The error code of a refusal, as the awsJson error channel spells it.
    fn error_code(body: &Value) -> &str {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }

    /// The sentence a refusal carries, in either member one travels in.
    fn error_message(body: &Value) -> &str {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// How an operation refuses a caller that did not sign with the compute platform's own
    /// role, or `None` for one served to any authenticated caller.
    fn unsupported_caller(operation: &str) -> Option<(&'static str, &'static str)> {
        match operation {
            "MeterUsage" => Some((
                "AccessDeniedException",
                METER_USAGE_UNSUPPORTED_CALLER_MESSAGE,
            )),
            "RegisterUsage" => Some((
                "PlatformNotSupportedException",
                REGISTER_USAGE_UNSUPPORTED_PLATFORM_MESSAGE,
            )),
            _ => None,
        }
    }

    /// Every operation that judges a `ProductCode` answers the clause the member's own
    /// reading owes BEFORE the credential the call was signed with, so one and the same
    /// malformed body is refused alike whether it came from a temporary platform-role
    /// credential or from a long-term access key.
    ///
    /// The rows differ along the form of the submitted member; the columns along the two
    /// judgements that follow it — the credential the call presents, and what the catalog
    /// holds for the code.
    #[tokio::test]
    async fn a_member_naming_nothing_is_refused_before_the_caller_is_judged() {
        let router = seeded();
        // Inside every operation's reported-usage window, in the units an awsJson timestamp
        // travels in.
        let timestamp = crate::state::now_epoch_secs() - 60;
        let clause = empty_required_member(PRODUCT_CODE_MEMBER, "")
            .expect("an empty member owes the too-short clause");

        for row in rows() {
            let code = row.product_code.as_str();
            for presenting_a_token in [true, false] {
                let signed = if presenting_a_token {
                    "by the platform's own role"
                } else {
                    "with a long-term access key"
                };
                // A fresh `Nonce` per call, so every `RegisterUsage` row below is the
                // INITIAL call for its own running software instance.
                let nonce = format!("{}-{signed}", row.case);
                let requests: [(&str, Value); 3] = [
                    (
                        "MeterUsage",
                        json!({
                            "ProductCode": code,
                            "UsageDimension": DIMENSION,
                            "UsageQuantity": 3,
                            "Timestamp": timestamp,
                        }),
                    ),
                    (
                        "RegisterUsage",
                        json!({
                            "ProductCode": code,
                            "PublicKeyVersion": KEY_VERSION,
                            "Nonce": nonce,
                        }),
                    ),
                    (
                        "BatchMeterUsage",
                        json!({
                            "ProductCode": code,
                            "UsageRecords": [{
                                "Timestamp": timestamp,
                                "CustomerAWSAccountId": caller_account(),
                                "Dimension": DIMENSION,
                                "Quantity": 3,
                            }],
                        }),
                    ),
                ];

                for (operation, body) in &requests {
                    let case = format!("{} to {operation} signed {signed}", row.case);
                    let (status, answered) =
                        call_presenting(&router, operation, body, presenting_a_token.then_some(PLATFORM_SECURITY_TOKEN))
                            .await;

                    // What the member's own reading says is owed first; only a request whose
                    // member names something is answered by the credential it was signed
                    // with, and then by what the catalog holds for the code it named.
                    let expected = if code.is_empty() {
                        Some(("ValidationException", clause.clone()))
                    } else if let (false, Some((code_name, message))) =
                        (presenting_a_token, unsupported_caller(operation))
                    {
                        Some((code_name, message.to_string()))
                    } else if row.published {
                        None
                    } else {
                        Some((
                            "InvalidProductCodeException",
                            invalid_product_code_message(code),
                        ))
                    };

                    let Some((expected_code, expected_message)) = expected else {
                        assert_eq!(
                            status, 200,
                            "case {case:?}: expected the published code to be served, got {status}: {answered}"
                        );
                        continue;
                    };
                    assert_eq!(
                        status, 400,
                        "case {case:?}: expected HTTP 400, got {status}: {answered}"
                    );
                    assert!(
                        error_code(&answered).contains(expected_code),
                        "case {case:?}: expected {expected_code}, got {}",
                        error_code(&answered)
                    );
                    assert_eq!(
                        error_message(&answered),
                        expected_message,
                        "case {case:?}: expected {expected_message:?}, got {:?}",
                        error_message(&answered)
                    );
                }
            }
        }
    }
}
