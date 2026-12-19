// SPDX-License-Identifier: CC0-1.0

//! What a web-identity exchange records about the identity it federated, for the services
//! that decide the requests its credential signs.
//!
//! RULE: the claims of the web identity an exchange established travel WITH the session it
//! mints, as the `<provider>:<claim>` condition keys that identity's provider publishes them
//! as — so every service that reads the account's own role-session record to resolve a
//! signing credential is handed the same facts the assume itself was decided under, and a
//! statement in force on the role decides on them, whether it tests one of the keys or names
//! one as a policy variable. A session NO web-identity exchange minted records none of them.
//!
//! The rows differ along what the rule generalises over: which identity the token named,
//! which audience it was issued for, how many authentication methods the issuance recorded
//! (a claim carrying several values contributing one pair per value), and the kind of mint
//! the credential came from — a web-identity exchange against a plain `AssumeRole`.
//!
//! The issuance is recorded in the shared registry the ISSUING service writes
//! (`service_common::web_identity_tokens`), which is how Amazon Cognito Identity records a
//! token it hands a client, and the roles are seeded as `iam:CreateRole` stores them.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;

use super::sts_sessions::{
    call, element, emulator, emulator_account, form_value, member, seed_role, trust_policy,
    LONG_TERM_KEY, STS_API_VERSION,
};

/// The issuer an Amazon Cognito identity pool's tokens name.
const COGNITO_ISSUER: &str = "https://cognito-identity.amazonaws.com";

/// The identifier that provider is known by — the issuer with its URL scheme dropped — which
/// is the prefix of every condition key an exchange of one of its tokens publishes.
const COGNITO_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// How long after it was recorded an issuance below stays redeemable.
const ISSUANCE_LIFETIME: Duration = Duration::from_secs(600);

/// The session name every exchange below asks for.
const SESSION_NAME: &str = "federated";

/// The loopback authority a client pointed at this emulator addresses it on.
const EMULATOR_AUTHORITY: &str = "127.0.0.1:9297";

/// One UNSIGNED `AssumeRoleWithWebIdentity`, the request a web identity client holding no
/// Amazon Web Services credential makes.
async fn exchange(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_arn: &str,
    token: &str,
) -> (u16, String) {
    let body = format!(
        "Action=AssumeRoleWithWebIdentity&Version={STS_API_VERSION}&RoleArn={}\
         &RoleSessionName={SESSION_NAME}&WebIdentityToken={}",
        form_value(role_arn),
        form_value(token)
    );
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{EMULATOR_AUTHORITY}/"))
        .header("host", EMULATOR_AUTHORITY)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Record, in the shared registry the redeemer reads, that this emulator issued `token` for
/// `subject` of `audience` under `methods` — what the service that MINTS such a token writes.
fn record_issuance(
    engine: &engine::InMemoryEngine,
    token: &str,
    audience: &str,
    subject: &str,
    methods: &[&str],
    now: SystemTime,
) {
    let registry = sts::state::issued_web_identity_tokens(engine)
        .expect("the shared registry of issued web identity tokens");
    registry.lock().record(
        token.to_string(),
        ::service_common::web_identity_tokens::IssuedWebIdentity {
            issuer: COGNITO_ISSUER.to_string(),
            audience: audience.to_string(),
            subject: subject.to_string(),
            authentication_methods: methods.iter().map(|method| (*method).to_string()).collect(),
            expires_at: now + ISSUANCE_LIFETIME,
            principal_tags: Vec::new(),
        },
        now,
    );
}

/// A trust policy admitting this provider's identities to the web-identity assume.
fn federated_trust_policy() -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Federated\":\"{COGNITO_PROVIDER}\"}},\
         \"Action\":[\"sts:AssumeRoleWithWebIdentity\"]}}]}}"
    )
}

/// The claims the account's role-session record carries for `access_key_id`, in the order the
/// mint recorded them.
///
/// This is the record every service that resolves a signing credential through the account's
/// own store reads — the one the IAM authorization gate builds its request context from.
fn recorded_claims(
    engine: &engine::InMemoryEngine,
    case: &str,
    access_key_id: &str,
) -> Vec<(String, String)> {
    let store = sts::state::iam_state(engine).expect("the IAM store of the same engine");
    let now = ::aws_smithy_types::DateTime::from(SystemTime::now());
    let held = store.lock().role_session(access_key_id, now).cloned();
    held.unwrap_or_else(|| {
        panic!("case {case:?}: the account must hold a role session for the vended credential")
    })
    .federated_claims
}

/// RULE: an exchange records the claims of the identity it federated on the session it mints,
/// under the keys that identity's provider publishes them as.
#[tokio::test]
async fn an_exchange_records_the_federated_identitys_claims_on_the_session() {
    // (case, the audience the issuance names, the subject it names, the methods it records)
    type Row = (&'static str, &'static str, &'static str, &'static [&'static str]);
    let rows: Vec<Row> = vec![
        (
            "one identity of one pool, authenticated",
            "us-east-1:11111111-1111-4111-8111-111111111111",
            "us-east-1:aaaaaaaa-1111-4111-8111-111111111111",
            &["authenticated"],
        ),
        (
            "another identity of the same pool",
            "us-east-1:11111111-1111-4111-8111-111111111111",
            "us-east-1:bbbbbbbb-2222-4222-8222-222222222222",
            &["authenticated"],
        ),
        (
            "an identity of another pool, authenticated by a named provider",
            "us-west-2:22222222-2222-4222-8222-222222222222",
            "us-west-2:cccccccc-3333-4333-8333-333333333333",
            &["authenticated", "graph.facebook.com"],
        ),
        (
            "a guest identity, whose issuance records the unauthenticated method",
            "eu-west-1:33333333-3333-4333-8333-333333333333",
            "eu-west-1:dddddddd-4444-4444-8444-444444444444",
            &["unauthenticated"],
        ),
        (
            "an issuance recording no method at all",
            "ap-south-1:44444444-4444-4444-8444-444444444444",
            "ap-south-1:eeeeeeee-5555-4555-8555-555555555555",
            &[],
        ),
    ];

    for (index, (case, audience, subject, methods)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let now = SystemTime::now();
        let token = format!("an-issuance-for-the-claim-row-{index}");
        record_issuance(&engine, &token, audience, subject, methods, now);
        let (role_arn, _) = seed_role(
            &engine,
            &format!("AROACLAIMROW{index:010}"),
            &format!("claims-{index}"),
            "/",
            Some(&federated_trust_policy()),
            Some(43_200),
        );

        let (status, body) = exchange(&router, &role_arn, &token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the trust policy admits this exchange, got {status} {body}"
        );
        let access_key_id = member(case, &body, "AccessKeyId");

        // What the record must hold: the audience, the subject and one pair per
        // authentication method, each under the key this provider publishes it as.
        let mut expected: Vec<(String, String)> = vec![
            (format!("{COGNITO_PROVIDER}:aud"), audience.to_string()),
            (format!("{COGNITO_PROVIDER}:sub"), subject.to_string()),
        ];
        expected.extend(
            methods
                .iter()
                .map(|method| (format!("{COGNITO_PROVIDER}:amr"), (*method).to_string())),
        );
        let mut recorded = recorded_claims(&engine, case, &access_key_id);
        recorded.sort();
        expected.sort();
        assert_eq!(
            recorded, expected,
            "case {case:?}: expected the session to record {expected:?}, got {recorded:?}"
        );
    }
}

/// RULE, the other side: a session no web-identity exchange minted records no such claim, so
/// a statement written over one of those keys has nothing to decide on and a variable naming
/// one stands for nothing.
#[tokio::test]
async fn a_session_no_exchange_federated_records_no_claim() {
    let (router, engine) = emulator();
    let (role_arn, _) = seed_role(
        &engine,
        "AROAPLAINASSUME00001",
        "plain-assume",
        "/",
        Some(&trust_policy(&["sts:AssumeRole"])),
        Some(43_200),
    );

    let (status, body) = call(
        &router,
        LONG_TERM_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.clone()),
            ("RoleSessionName", "plain".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture AssumeRole must be served, got {status} {body}"
    );
    assert!(
        element(&body, "Arn").is_some_and(|arn| arn.contains(&emulator_account())),
        "the fixture assume vends a session of this account, got {body}"
    );
    let access_key_id = member("a plain assume", &body, "AccessKeyId");
    let recorded = recorded_claims(&engine, "a plain assume", &access_key_id);
    assert!(
        recorded.is_empty(),
        "case a plain assume: expected the session to record no federated claim, got \
         {recorded:?}"
    );
}
