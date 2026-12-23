// SPDX-License-Identifier: CC0-1.0

//! What a `@required` member of this service is held to at the boundary, and what it is NOT.
//!
//! Every `ProductCode` member of this service targets a shape whose constraints admit the
//! empty string (`smithy_query(query="shape", shape="ProductCode")`: `@length` 0..255 and
//! `@pattern ^[-a-zA-Z0-9/=:_.@]*$`, whose `*` matches no characters at all), and
//! `@required` says the member has to be PRESENT, not that what it carries has to name
//! something. So a request submitting it empty is inside every constraint the model declares
//! for it, and nothing here refuses it: no operation states a length floor, a pattern or any
//! other requirement the model does not, because a constraint clause the caller cannot read
//! off the model is a rule no client was ever told about.
//!
//! What an empty `ProductCode` then means is the seller's catalog's to answer, like any other
//! code: it names no published product, so the operations that resolve one refuse it with
//! their modelled `InvalidProductCodeException`
//! ([`crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState::published_product`])
//! — AFTER each operation's own documented judgements, which for `RegisterUsage` and
//! `MeterUsage` includes where the caller is metering from
//! ([`crate::service::caller_platform`]): a call made from outside a metering platform is
//! told THAT, whatever it named its product.
//!
//! A member the model does constrain further keeps that constraint, enforced by the
//! framework's own validating walk before any handler runs
//! (`MeterUsageRequest$UsageDimension` and `ResolveCustomerRequest$RegistrationToken`, whose
//! shapes state a floor of 1 and a `+` pattern), so this service adds nothing for them
//! either.
//!
//! The rule has no production code of its own — it is the ABSENCE of a check — so what lives
//! here is its proof: the three operations that take a `ProductCode`, driven over the forms
//! the member admits.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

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
    /// member generalises over: the LENGTH of the value against the bounds its shape declares
    /// (the empty value at the `@length` floor of 0, one character, the usual 25-character
    /// code, and a value at the maximum of 255), the characters it spells from the set the
    /// `^[-a-zA-Z0-9/=:_.@]*$` pattern admits, and — for a value that names something — whether
    /// the catalog holds it. Both bounds and the pattern from
    /// `smithy_query(query="shape", shape="ProductCode")`.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "a member at the length floor of zero",
                product_code: String::new(),
                published: false,
            },
            Row {
                case: "a code of one character",
                product_code: "a".to_string(),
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

    /// No operation refuses a `ProductCode` its shape's constraints admit: every form of the
    /// member, the empty one included, is carried into the judgements the operation documents
    /// — where the caller is metering from, and then what the seller's catalog holds for the
    /// code — so the answer turns on those and never on an unmodelled requirement.
    ///
    /// The rows differ along the form of the submitted member; the columns along the two
    /// judgements that follow it — the credential the call presents, and what the catalog
    /// holds for the code.
    #[tokio::test]
    async fn a_product_code_the_model_admits_is_judged_by_the_platform_and_the_catalog() {
        let router = seeded();
        // Inside every operation's reported-usage window, in the units an awsJson timestamp
        // travels in.
        let timestamp = crate::state::now_epoch_secs() - 60;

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

                    // Where the caller is metering from is what the operations requiring a
                    // platform answer first; every request that gets past it is answered by
                    // what the catalog holds for the code it named, whatever that code's
                    // length.
                    let expected = if let (false, Some((code_name, message))) =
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
                    // The clause of a constraint the model does not declare is what no answer
                    // here may be: a member inside its shape's bounds is never refused for
                    // its length or its spelling.
                    assert!(
                        !error_message(&answered).contains("failed to satisfy constraint"),
                        "case {case:?}: expected no boundary constraint clause, got {:?}",
                        error_message(&answered)
                    );
                }
            }
        }
    }

    /// The member a request leaves OUT is the same story: `BatchMeterUsageRequest$ProductCode`
    /// is optional with a `""` default, so a batch that names neither a code nor a licence is
    /// on the code style with that default — which names no published product, and is refused
    /// by the catalog with the modelled error rather than as a member that had to be there.
    #[tokio::test]
    async fn a_batch_that_submits_no_product_code_at_all_is_answered_by_the_catalog() {
        let router = seeded();
        let timestamp = crate::state::now_epoch_secs() - 60;
        let body = json!({
            "UsageRecords": [{
                "Timestamp": timestamp,
                "CustomerAWSAccountId": caller_account(),
                "Dimension": DIMENSION,
                "Quantity": 3,
            }],
        });

        let (status, answered) =
            call_presenting(&router, "BatchMeterUsage", &body, Some(PLATFORM_SECURITY_TOKEN)).await;
        assert_eq!(
            status, 400,
            "expected HTTP 400 for a batch naming no product, got {status}: {answered}"
        );
        assert!(
            error_code(&answered).contains("InvalidProductCodeException"),
            "expected InvalidProductCodeException, got {}",
            error_code(&answered)
        );
        assert_eq!(
            error_message(&answered),
            invalid_product_code_message(""),
            "expected the catalog's sentence for the defaulted code, got {:?}",
            error_message(&answered)
        );
    }
}
