// SPDX-License-Identifier: CC0-1.0

//! What this service refuses BEFORE it compares two secrets or reads a secret's
//! lifecycle state, driven end to end over the wire.
//!
//! The rules pinned here:
//!
//! * **A member documented as the ARN of a secret is read for its FORM first.**
//!   `SecretARNType` bounds such a member's LENGTH alone (@length 20..2048, this
//!   service's Smithy model), so endless values inside those bounds are not the ARN
//!   of a secret in any partition, Region or account. A value that is not one is
//!   refused as an invalid parameter naming the member it was sent for — before it
//!   is compared with another secret's ARN, and before it is resolved against the
//!   store — so the caller is told which parameter is at fault rather than to move
//!   a secret between Regions.
//! * **A replica secret accepts no write or lifecycle call in its own Region.**
//!   Every operation that would change the secret a Region holds as a REPLICA is
//!   refused there with one fixed text naming that class and the Region the call
//!   belongs in, and nothing about the replica changes — the restore that cancels a
//!   scheduled deletion included, since a replica's deletion is scheduled on its
//!   primary.
//! * **An operation defined for ONE class of secret judges the class first.**
//!   `StopReplicationToReplica` "removes the link between the replica secret and
//!   the primary secret and promotes the replica to a primary secret in the replica
//!   Region" (this service's Smithy model), so a secret that is no replica in the
//!   Region the call was made in is a secret the operation does not apply to at
//!   all: that refusal is answered before any refusal about the secret's lifecycle
//!   state, which a caller could act on and still be refused.
//!
//! The rows differ along what each rule generalises over: for the ARN members, the
//! WAY a value fails to be a secret ARN (not an ARN at all, another vendor's ARN,
//! another resource type of this vendor, a truncated ARN, an empty field) and its
//! size, including both published bounds of `SecretARNType`, beside well-formed
//! ARNs that pass the form reading and reach the later refusals; for the replica
//! guard, the Region the replica lives in and the documented forms of its
//! `SecretId`; for the class guard, how the secret came to be a non-replica and
//! which lifecycle state it is in.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    CROSS_ACCOUNT_REGION_MISMATCH_MESSAGE, INVALID_PRIMARY_SECRET_ARN_MESSAGE,
    INVALID_REPLICA_SECRET_ARN_MESSAGE, NOT_A_CROSS_ACCOUNT_PRIMARY_MESSAGE,
    NOT_PERMITTED_ON_REPLICA_MESSAGE, NOT_PERMITTED_ON_STANDALONE_MESSAGE, SECRET_NOT_FOUND_MESSAGE,
};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every primary below is created in.
const PRIMARY_REGION: &str = "us-west-2";

/// How long a wait below looks for the replica it asked for before giving up, and
/// how often it looks. The ceiling only stops a suite from hanging: every wait
/// looks for the STATE the store reaches, never for a span to pass.
const REPLICA_WAIT: Duration = Duration::from_secs(30);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// The bounds `SecretARNType` declares for a member carrying a secret's ARN
/// (@length 20..2048, this service's Smithy model): a value shorter than the first
/// or longer than the second is refused by the request-validation boundary for its
/// size, so every malformed row below stays inside them.
const SECRET_ARN_MIN: usize = 20;
const SECRET_ARN_MAX: usize = 2048;

/// This service alone, over one engine: every rule below is this service's own.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// POST one `awsJson1_1` Secrets Manager call signed for `region`, as its status
/// and parsed body.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("secretsmanager.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/secretsmanager/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body is serializable"),
        ))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The same, requiring the 200 the operation answers.
async fn ok(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
    case: &str,
) -> Value {
    let (status, parsed) = call(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation} in {region}, got {status} with body {parsed}"
    );
    parsed
}

/// The same, requiring a 400 client error, as `(error code, message)`.
async fn refusal(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
    case: &str,
) -> (String, String) {
    let (status, parsed) = call(router, region, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {operation} in {region}, got {status} with body \
         {parsed}"
    );
    let raw = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no __type in error body {parsed}"));
    let message = parsed
        .get("Message")
        .or_else(|| parsed.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Message in error body {parsed}"))
        .to_string();
    (
        raw.rsplit(['#', '/']).next().unwrap_or(raw).to_string(),
        message,
    )
}

/// A required string member of a response body.
fn text(parsed: &Value, member: &str, case: &str) -> String {
    parsed
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {parsed}"))
        .to_string()
}

/// Create a secret in `region` holding `value`, and answer its ARN.
async fn create(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    value: &str,
    case: &str,
) -> String {
    let created = ok(
        router,
        region,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": value,
            // "If you generate a raw HTTP request to the Secrets Manager service
            // endpoint, then you must generate a ClientRequestToken and include it in
            // the request" (`CreateSecretRequest$ClientRequestToken`), padded to the
            // modelled 32-character minimum.
            "ClientRequestToken": format!("{name:0<32}"),
        }),
        case,
    )
    .await;
    text(&created, "ARN", case)
}

/// Replicate `name` into `region` and look for the replica there until that Region
/// answers for it, reporting the ARN that Region holds it under: the wait looks for
/// the STATE rather than for a span to pass.
async fn replicate_and_await(
    router: &MultiServiceRouter,
    name: &str,
    region: &str,
    case: &str,
) -> String {
    ok(
        router,
        PRIMARY_REGION,
        "ReplicateSecretToRegions",
        &json!({"SecretId": name, "AddReplicaRegions": [{"Region": region}]}),
        case,
    )
    .await;
    let deadline = Instant::now() + REPLICA_WAIT;
    loop {
        let (status, parsed) = call(router, region, "DescribeSecret", &json!({"SecretId": name})).await;
        if status == 200 {
            return text(&parsed, "ARN", case);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the replica never appeared in {region}, last answer {status} with \
             {parsed}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Every way a value inside `SecretARNType`'s length bounds fails to be the ARN of
/// a secret, as `(case, value)`.
///
/// What a secret's ARN is, is read in one place for the whole tree
/// (`::service_common::arn::SECRETS_MANAGER_SECRET`): the vendor field is
/// `secretsmanager` and the resource field names a `secret`, while the partition,
/// the Region, the account and the secret's own name vary per secret. Each row
/// breaks one of those, and the two size rows sit exactly on the published bounds.
fn not_a_secret_arn() -> Vec<(String, String)> {
    vec![
        (
            "a value that is no ARN at all".to_string(),
            "not-an-arn-but-long-enough".to_string(),
        ),
        (
            "a value of exactly the shortest length the member admits".to_string(),
            "a".repeat(SECRET_ARN_MIN),
        ),
        (
            "a value of exactly the greatest length the member admits".to_string(),
            "b".repeat(SECRET_ARN_MAX),
        ),
        (
            "an ARN of another vendor".to_string(),
            "arn:aws:s3:::a-bucket/a-secret-looking-key".to_string(),
        ),
        (
            "an ARN of another resource type of this vendor".to_string(),
            format!("arn:aws:secretsmanager:{PRIMARY_REGION}:123456789012:rotation/replica"),
        ),
        (
            "an ARN that stops before its resource".to_string(),
            format!("arn:aws:secretsmanager:{PRIMARY_REGION}:123456789012"),
        ),
        (
            "an ARN with an empty partition".to_string(),
            format!("arn::secretsmanager:{PRIMARY_REGION}:123456789012:secret:replica-AbCdEf"),
        ),
        (
            "an ARN whose resource is empty".to_string(),
            format!("arn:aws:secretsmanager:{PRIMARY_REGION}:123456789012:"),
        ),
        (
            "a URL that carries a secret-looking path".to_string(),
            "https://example.invalid/secret/replica-AbCdEf".to_string(),
        ),
    ]
}

#[tokio::test]
async fn an_arn_member_that_names_no_secret_is_refused_for_its_form() {
    let case = "the values no secret ARN member admits";
    let router = emulator();
    create(&router, PRIMARY_REGION, "primary", "s3cr3t", case).await;

    for (row, value) in not_a_secret_arn() {
        assert!(
            (SECRET_ARN_MIN..=SECRET_ARN_MAX).contains(&value.chars().count()),
            "case {row:?}: the row must stay inside the member's length bounds, got {} characters",
            value.chars().count()
        );
        // Both operations that take a `CrossAccountReplicaARN` read it the same way,
        // and each is addressed to a secret whose own state would otherwise decide
        // the answer: the association's primary is a healthy standalone secret, and
        // the disassociation's is a secret with no cross-account link at all.
        for operation in [
            "AssociateCrossAccountReplica",
            "DisassociateCrossAccountReplica",
        ] {
            let (code, message) = refusal(
                &router,
                PRIMARY_REGION,
                operation,
                &json!({"SecretId": "primary", "CrossAccountReplicaARN": value.clone()}),
                &row,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "InvalidParameterException",
                    INVALID_REPLICA_SECRET_ARN_MESSAGE
                ),
                "case {row:?}: expected {operation} to refuse the replica ARN for its form, got \
                 {code} {message:?}"
            );
        }
        // The create's own member naming the other side of the same link is read
        // the same way, and says which member it is about.
        let (code, message) = refusal(
            &router,
            PRIMARY_REGION,
            "CreateSecret",
            &json!({
                "Name": "a-replica-of-something",
                "CrossAccountPrimaryARN": value.clone(),
                "ClientRequestToken": format!("{:032}", 1),
            }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (
                "InvalidParameterException",
                INVALID_PRIMARY_SECRET_ARN_MESSAGE
            ),
            "case {row:?}: expected CreateSecret to refuse the primary ARN for its form, got \
             {code} {message:?}"
        );
    }

    // Nothing above was created, and the primary is still linked to nothing: a
    // request refused on its form changes no state.
    let described = ok(
        &router,
        PRIMARY_REGION,
        "DescribeSecret",
        &json!({"SecretId": "primary"}),
        case,
    )
    .await;
    let linked = described
        .get("CrossAccountReplicas")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(
        linked, 0,
        "case {case:?}: a refused association links nothing, got {described}"
    );
    let (status, parsed) = call(
        &router,
        PRIMARY_REGION,
        "DescribeSecret",
        &json!({"SecretId": "a-replica-of-something"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a refused create stores no secret, got {status} with body {parsed}"
    );
}

#[tokio::test]
async fn a_well_formed_secret_arn_passes_the_form_reading_and_is_judged_further() {
    // The other half of the same rule: the form reading refuses VALUES, never
    // ARNs — a well-formed secret ARN reaches the refusal its own facts decide,
    // whichever partition, Region, account and name it carries.
    let case = "the well-formed ARNs the form reading admits";
    let router = emulator();
    let primary_arn = create(&router, PRIMARY_REGION, "primary", "s3cr3t", case).await;
    let account = engine::EMULATOR_ACCOUNT_ID;

    // (row, the replica ARN, the code and sentence the association answers)
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "a secret ARN of another partition",
            "arn:aws-cn:secretsmanager:cn-north-1:123456789012:secret:replica-AbCdEf".to_string(),
            "InvalidParameterException",
            CROSS_ACCOUNT_REGION_MISMATCH_MESSAGE,
        ),
        (
            "a secret ARN of another Region of this partition",
            format!("arn:aws:secretsmanager:eu-west-1:{account}:secret:replica-AbCdEf"),
            "InvalidParameterException",
            CROSS_ACCOUNT_REGION_MISMATCH_MESSAGE,
        ),
        (
            "a full secret ARN of this Region that names no secret",
            format!("arn:aws:secretsmanager:{PRIMARY_REGION}:{account}:secret:absent-AbCdEf"),
            "ResourceNotFoundException",
            SECRET_NOT_FOUND_MESSAGE,
        ),
        (
            "a partial secret ARN of this Region that names no secret",
            format!("arn:aws:secretsmanager:{PRIMARY_REGION}:{account}:secret:absent"),
            "ResourceNotFoundException",
            SECRET_NOT_FOUND_MESSAGE,
        ),
        (
            "the `type/id` spelling of a secret ARN of this Region",
            format!("arn:aws:secretsmanager:{PRIMARY_REGION}:{account}:secret/absent"),
            "ResourceNotFoundException",
            SECRET_NOT_FOUND_MESSAGE,
        ),
    ];
    for (row, replica_arn, expected_code, expected_message) in rows {
        let (code, message) = refusal(
            &router,
            PRIMARY_REGION,
            "AssociateCrossAccountReplica",
            &json!({"SecretId": "primary", "CrossAccountReplicaARN": replica_arn}),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (expected_code, expected_message),
            "case {row:?}: expected the association to be judged past the form reading, got \
             {code} {message:?}"
        );
    }

    // And the disassociation of a secret that is no cross-account primary is
    // refused for THAT, not for the replica ARN it carried.
    let (code, message) = refusal(
        &router,
        PRIMARY_REGION,
        "DisassociateCrossAccountReplica",
        &json!({"SecretId": "primary", "CrossAccountReplicaARN": primary_arn}),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            "InvalidRequestException",
            NOT_A_CROSS_ACCOUNT_PRIMARY_MESSAGE
        ),
        "case {case:?}: expected the state of the secret the request named to decide it, got \
         {code} {message:?}"
    );
}

#[tokio::test]
async fn a_replica_refuses_the_restore_in_its_own_region() {
    // The rows run over the Region the replica lives in and over the documented
    // forms of the `SecretId` it is addressed by ("The ARN or name of the secret",
    // plus the partial ARN a caller builds without the trailing characters —
    // `RestoreSecretRequest$SecretId`, this service's Smithy model).
    let rows: &[(&str, &str)] = &[
        ("a replica in us-east-1", "us-east-1"),
        ("a replica in eu-west-1", "eu-west-1"),
        ("a replica in ap-northeast-1", "ap-northeast-1"),
    ];
    for (index, (case, replica_region)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("restored-{index}");
        create(&router, PRIMARY_REGION, &name, "s3cr3t", case).await;
        let replica_arn = replicate_and_await(&router, &name, replica_region, case).await;
        let partial_arn = replica_arn
            .rsplit_once('-')
            .map_or_else(|| replica_arn.clone(), |(head, _)| head.to_string());

        for sent in [name.clone(), replica_arn.clone(), partial_arn] {
            let sent_case = format!("{case}, addressed by {sent:?}");
            let (code, message) = refusal(
                &router,
                replica_region,
                "RestoreSecret",
                &json!({"SecretId": sent}),
                &sent_case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "InvalidParameterException",
                    NOT_PERMITTED_ON_REPLICA_MESSAGE
                ),
                "case {sent_case:?}: expected the replica refusal, got {code} {message:?}"
            );
        }

        // The replica is untouched by the refusals, and the same call made where the
        // PRIMARY is — the Region the refusal sends the caller to — is served.
        let described = ok(
            &router,
            replica_region,
            "DescribeSecret",
            &json!({"SecretId": &name}),
            case,
        )
        .await;
        assert_eq!(
            text(&described, "ARN", case),
            replica_arn,
            "case {case:?}: expected the replica to still be held in {replica_region}"
        );
        assert!(
            described.get("DeletedDate").is_none(),
            "case {case:?}: expected the refused restores to leave the replica as it was, got \
             {described}"
        );
        let restored = ok(
            &router,
            PRIMARY_REGION,
            "RestoreSecret",
            &json!({"SecretId": &name}),
            case,
        )
        .await;
        assert_eq!(
            text(&restored, "Name", case),
            name,
            "case {case:?}: expected the restore in the primary's Region to be served, got \
             {restored}"
        );
    }
}

#[tokio::test]
async fn the_promotion_judges_the_class_of_secret_before_its_lifecycle_state() {
    // The rows run over how the secret came to be a non-replica and over the
    // lifecycle state it is in when the promotion is attempted: a secret that never
    // replicated, one whose only replica was removed again, and either of them
    // scheduled for deletion. The class sentence is the answer in every row,
    // because the operation does not apply to a non-replica at all.
    let rows: &[(&str, bool, bool)] = &[
        ("a standalone secret", false, false),
        ("a standalone secret scheduled for deletion", false, true),
        ("a secret whose replica was removed again", true, false),
        (
            "a secret whose replica was removed again, scheduled for deletion",
            true,
            true,
        ),
    ];
    for (index, (case, replicated, deleted)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("promoted-{index}");
        create(&router, PRIMARY_REGION, &name, "s3cr3t", case).await;
        if *replicated {
            replicate_and_await(&router, &name, "us-east-1", case).await;
            ok(
                &router,
                PRIMARY_REGION,
                "RemoveRegionsFromReplication",
                &json!({"SecretId": &name, "RemoveReplicaRegions": ["us-east-1"]}),
                case,
            )
            .await;
        }
        if *deleted {
            ok(
                &router,
                PRIMARY_REGION,
                "DeleteSecret",
                &json!({"SecretId": &name, "RecoveryWindowInDays": 7}),
                case,
            )
            .await;
        }

        let (code, message) = refusal(
            &router,
            PRIMARY_REGION,
            "StopReplicationToReplica",
            &json!({"SecretId": &name}),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (
                "InvalidParameterException",
                NOT_PERMITTED_ON_STANDALONE_MESSAGE
            ),
            "case {case:?}: expected the class refusal whatever the lifecycle state, got {code} \
             {message:?}"
        );

    }
}

#[tokio::test]
async fn the_promotion_of_a_secret_the_operation_applies_to_is_still_served() {
    // The other side of the class rule: a secret that IS a replica in the Region the
    // call was made in is promoted there, so the class guard refuses the secrets the
    // operation does not apply to without standing in the way of the ones it does.
    let case = "a replica promoted in its own Region";
    let replica_region = "us-east-1";
    let router = emulator();
    let name = "promoted-replica";
    create(&router, PRIMARY_REGION, name, "s3cr3t", case).await;
    let replica_arn = replicate_and_await(&router, name, replica_region, case).await;

    let promoted = ok(
        &router,
        replica_region,
        "StopReplicationToReplica",
        &json!({"SecretId": name}),
        case,
    )
    .await;
    assert_eq!(
        text(&promoted, "ARN", case),
        replica_arn,
        "case {case:?}: expected the promotion to answer the promoted secret's own ARN, got \
         {promoted}"
    );

    // Promoted, it is a standalone secret of its Region — so the very same call is
    // now refused for its class, and the restore the replica refused is served.
    let (code, message) = refusal(
        &router,
        replica_region,
        "StopReplicationToReplica",
        &json!({"SecretId": name}),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            "InvalidParameterException",
            NOT_PERMITTED_ON_STANDALONE_MESSAGE
        ),
        "case {case:?}: expected the promoted secret to be a non-replica now, got {code} \
         {message:?}"
    );
    let restored = ok(
        &router,
        replica_region,
        "RestoreSecret",
        &json!({"SecretId": name}),
        case,
    )
    .await;
    assert_eq!(
        text(&restored, "ARN", case),
        replica_arn,
        "case {case:?}: expected the restore to be served on the promoted secret, got {restored}"
    );
}
