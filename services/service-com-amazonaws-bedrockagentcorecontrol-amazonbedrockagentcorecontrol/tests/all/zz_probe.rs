// SPDX-License-Identifier: CC0-1.0

//! The ARN a credential provider reports for the secret this SERVICE manages for
//! it satisfies `Secret$secretArn`'s own pattern, end to end.
//!
//! The rule under test, one sentence: the secret holding a managed provider's
//! value is created in the namespace Secrets Manager reserves for this service —
//! the service's namespace, the `!` that separates it from the resource path, then
//! the path of the provider the secret belongs to — and the ARN the provider
//! reports is that secret's own, so every character of it is one
//! `^arn:(aws|aws-us-gov):secretsmanager:[A-Za-z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$`
//! admits (`smithy_query shape=Secret`).
//!
//! The rows span what the rule generalises over: the Region the call is signed for
//! and the character classes a `CredentialProviderName` admits. Secrets Manager is
//! mounted beside the control plane on ONE engine — what the assembled emulator is
//! — so the secret the provider names is a secret that service really holds.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The account id every emulated ARN carries (`engine::mock_account_id`).
const ACCOUNT: &str = "000000000000";

/// The token vault every credential provider of an account belongs to.
const VAULT: &str = "default";

/// How many characters Secrets Manager appends to a secret's name in its ARN,
/// after the `-` that ends the name: the six random ones every secret of that
/// service carries, which are the service's own per-secret value.
const ARN_SUFFIX_LENGTH: usize = 6;

/// How many characters the discriminator this SERVICE mints for one provider's
/// managed secret carries, after the `-` that ends the provider's own name: a
/// per-provider value, so what the rule fixes is its width and its place in the
/// name and not the characters themselves.
const DISCRIMINATOR_LENGTH: usize = 8;

/// One request through the control plane, signed for `region`.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/identities/{operation}"))
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header("content-type", "application/json")
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Every character `Secret$secretArn`'s pattern admits after `secret:`, checked by
/// hand because this crate carries no regex engine.
fn is_secret_arn_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(character, '-' | '_' | '/' | '+' | '=' | '.' | '@' | '!')
}

/// A created API key credential provider reports the ARN of the secret this
/// service created for it, in this service's own reserved namespace.
#[tokio::test]
async fn a_managed_provider_reports_the_arn_of_the_secret_created_for_it() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // `default()` registers no authenticator, so the suite exercises the handlers
    // and the in-process call between the two services rather than SigV4 keys.
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );

    // (case, the Region the call is signed for, the provider's name — unique per
    // account, so each row names its own provider)
    let rows: [(&str, &str, &str); 4] = [
        ("a plain name", "us-west-2", "payments-provider"),
        ("another Region", "eu-west-1", "payments-provider-eu"),
        ("underscores and digits", "us-west-2", "Provider_9"),
        ("the shortest name", "us-west-2", "p"),
    ];

    for (case, region, name) in rows {
        let (status, created) = call(
            &router,
            region,
            "CreateApiKeyCredentialProvider",
            &json!({"name": name, "apiKey": "the-key"}),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from CreateApiKeyCredentialProvider, got {status} \
             ({created})"
        );

        let secret_arn = created["apiKeySecretArn"]["secretArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a secretArn, got {created}"))
            .to_string();
        // The name the service gives the secret: its own namespace, the separator a
        // service-managed secret's name carries, the path of the provider, and the
        // discriminator this service mints for that provider.
        let expected_name_prefix = format!("bedrock-agentcore-identity!{VAULT}/apikey/{name}-");
        let expected_prefix =
            format!("arn:aws:secretsmanager:{region}:{ACCOUNT}:secret:{expected_name_prefix}");
        assert!(
            secret_arn.starts_with(&expected_prefix),
            "case {case:?}: expected an ARN under {expected_prefix:?}, got {secret_arn:?}"
        );
        assert_eq!(
            secret_arn.len() - expected_prefix.len(),
            DISCRIMINATOR_LENGTH + 1 + ARN_SUFFIX_LENGTH,
            "case {case:?}: expected the provider's discriminator and then the secret's own \
             six characters after its name, got {secret_arn:?}"
        );
        let arn_tail = secret_arn
            .rsplit_once(":secret:")
            .map(|(_, tail)| tail.to_string())
            .unwrap_or_default();
        assert!(
            arn_tail.chars().all(is_secret_arn_name_character),
            "case {case:?}: every character after `secret:` must be one the ARN pattern \
             admits, got {arn_tail:?}"
        );
        // The secret's NAME is that tail without Secrets Manager's own six characters.
        let expected_name = arn_tail
            .get(..arn_tail.len() - (ARN_SUFFIX_LENGTH + 1))
            .unwrap_or_default()
            .to_string();

        // The secret really is there, at the ARN the provider reports: the read is
        // Secrets Manager's own, so the provider names a secret that service holds.
        let described = http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/{region}/secretsmanager/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .header("host", "secretsmanager.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", "secretsmanager.DescribeSecret")
            .body(Bytes::from(
                serde_json::to_vec(&json!({"SecretId": secret_arn.clone()}))
                    .expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = router.dispatch(described).await;
        let status = response.status().as_u16();
        let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        assert_eq!(
            (status, body["Name"].as_str()),
            (200, Some(expected_name.as_str())),
            "case {case:?}: expected Secrets Manager to hold the secret the provider names, got \
             {status} ({body})"
        );
    }
}
