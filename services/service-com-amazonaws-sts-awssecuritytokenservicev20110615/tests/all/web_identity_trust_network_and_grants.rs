// SPDX-License-Identifier: CC0-1.0

//! What a WEB IDENTITY exchange's trust-policy decision is taken over, and what its refusal
//! names.
//!
//! RULE 1 (the network): STS decides a role's trust policy over the global condition keys the
//! REQUEST itself answers for, among them `aws:SourceIp` — "the requester's IP address" (AWS
//! General Reference, *Global condition context keys*), read off the connection the exchange
//! arrived on and never off anything the request's parameters say. So a trust policy that
//! confines the assume to a network DECIDES this exchange: it admits a client calling from
//! inside that network and refuses one outside, rather than leaving the clause undecided and
//! withholding the grant from everybody.
//!
//! RULE 2 (the refusal): a web identity presents no Amazon Web Services principal, so the
//! refusal of an exchange the trust policy does not admit names an action alone — and the
//! action it names is the OPERATION THE CALLER INVOKED, `sts:AssumeRoleWithWebIdentity`. That
//! holds for the additional grant a TAG-CARRYING exchange needs beside the assume: "to pass
//! session tags, the principal must have the `sts:TagSession` permission" (`AssumeRole$Tags`,
//! this service's model) is a statement the role's administrator writes, not a call the holder
//! of the token made, so a role whose trust policy admits only the assume refuses the tagged
//! token naming the assume it was asked to perform.
//!
//! The rows differ along what each rule generalises over: for the network, the operator the
//! clause is written with (`IpAddress`, `NotIpAddress`), whether the block it states holds the
//! address the request arrives from, a single-address block, the whole address space, a list,
//! and the address a proxy states the request was forwarded for; for the refusal, whether the
//! token carries principal tags at all and whether the role's trust policy allows
//! `sts:TagSession` beside the assume — the twin role that does serves the very same token.
//!
//! The issuance is recorded in the shared registry the ISSUING service writes
//! (`service_common::web_identity_tokens`), which is how `GetOpenIdTokenForDeveloperIdentity`
//! records the token it hands a client, and the roles are seeded as `iam:CreateRole` stores
//! them — so what the decision reads is what those writers hold.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;

use super::sts_sessions::{element, emulator, form_value, STS_API_VERSION};

/// The issuer every Amazon Cognito identity pool's tokens name: the one provider an account
/// federates without registering anything, so a row's refusal is never about an issuer the
/// account cannot resolve.
const COGNITO_ISSUER: &str = "https://cognito-identity.amazonaws.com";

/// The identifier that provider is known by — the issuer with its URL scheme dropped — which
/// is the spelling a trust policy's `Federated` principal carries.
const COGNITO_PRINCIPAL: &str = "cognito-identity.amazonaws.com";

/// The pool a recorded issuance below was made for, which the token's `aud` names.
const AUDIENCE: &str = "us-west-2:11111111-2222-3333-4444-555555555555";

/// The identity a recorded issuance below was made for, which the token's `sub` names.
const SUBJECT: &str = "us-west-2:66666666-7777-8888-9999-aaaaaaaaaaaa";

/// How long after it was recorded an issuance below stays redeemable.
const ISSUANCE_LIFETIME: Duration = Duration::from_secs(600);

/// The session name every exchange below asks for.
const SESSION_NAME: &str = "federated";

/// The address a request that states no forwarded hop is made from: this emulator serves its
/// API over the loopback interface, so a connection that reached it came from the local host —
/// which is the address `aws:SourceIp` then answers.
const LOOPBACK: &str = "127.0.0.1";

/// A documentation address (RFC 5737 TEST-NET-3) and the block holding it, which a row states
/// a request was forwarded FOR.
const FORWARDED_ADDRESS: &str = "203.0.113.9";
const FORWARDED_BLOCK: &str = "203.0.113.0/24";

/// The HTTP header a proxy in front of this emulator states the address it forwarded a
/// request for in.
const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";

/// The loopback authority a client pointed at this emulator addresses it on.
const EMULATOR_AUTHORITY: &str = "127.0.0.1:9297";

/// The media type an `awsQuery` body is posted as.
const QUERY_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// How AWS words the refusal of a web identity exchange the role's trust policy does not
/// admit, spelled here as a literal so the wire-visible sentence is pinned by the test rather
/// than read back out of the code under test. Its action is the operation the caller invoked.
const NOT_AUTHORIZED_MESSAGE: &str = "Not authorized to perform sts:AssumeRoleWithWebIdentity";

/// One `AssumeRoleWithWebIdentity`, made the way a web identity client makes it — UNSIGNED,
/// holding no Amazon Web Services credential at all — stating `forwarded_for` as the address
/// it was forwarded for when a row gives one.
async fn exchange_from(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_arn: &str,
    token: &str,
    forwarded_for: Option<&str>,
) -> (u16, String) {
    let body = format!(
        "Action=AssumeRoleWithWebIdentity&Version={STS_API_VERSION}&RoleArn={}\
         &RoleSessionName={SESSION_NAME}&WebIdentityToken={}",
        form_value(role_arn),
        form_value(token)
    );
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{EMULATOR_AUTHORITY}/"))
        .header("host", EMULATOR_AUTHORITY)
        .header("content-type", QUERY_CONTENT_TYPE);
    if let Some(forwarded_for) = forwarded_for {
        request = request.header(FORWARDED_FOR_HEADER, forwarded_for);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Record, in the shared registry the redeemer reads, that this emulator issued `token` for
/// the identity above, carrying `principal_tags` — what the service that MINTS such a token
/// writes when it issues one.
fn record_issuance(
    engine: &engine::InMemoryEngine,
    token: &str,
    principal_tags: &[(&str, &str)],
    now: SystemTime,
) {
    let registry = sts::state::issued_web_identity_tokens(engine)
        .expect("the shared registry of issued web identity tokens");
    registry.lock().record(
        token.to_string(),
        ::service_common::web_identity_tokens::IssuedWebIdentity {
            issuer: COGNITO_ISSUER.to_string(),
            audience: AUDIENCE.to_string(),
            subject: SUBJECT.to_string(),
            authentication_methods: vec!["authenticated".to_string()],
            expires_at: now + ISSUANCE_LIFETIME,
            principal_tags: principal_tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        },
        now,
    );
}

/// A trust policy admitting the Cognito Identity principal to `actions`, with `condition` as
/// the statement's `Condition` when a row states one.
fn trust_policy(actions: &[&str], condition: Option<&str>) -> String {
    let actions = actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",");
    let condition = condition
        .map(|condition| format!(",\"Condition\":{condition}"))
        .unwrap_or_default();
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Federated\":\"{COGNITO_PRINCIPAL}\"}},\"Action\":[{actions}]\
         {condition}}}]}}"
    )
}

/// The `<Code>` and `<Message>` a refused exchange carries.
fn refusal(body: &str) -> (Option<String>, Option<String>) {
    (element(body, "Code"), element(body, "Message"))
}

/// RULE 1: a trust policy clause over `aws:SourceIp` is decided against the address the
/// exchange's own request arrived from, so it admits a caller inside the block it states and
/// refuses one outside.
#[tokio::test]
async fn a_network_clause_is_decided_against_the_address_the_exchange_arrived_from() {
    // (case, the `Condition` the trust policy states, the address the request states it was
    // forwarded for, whether the exchange is served)
    let rows: Vec<(&str, String, Option<&str>, bool)> = vec![
        (
            "the caller's own address, as a single-address block",
            format!("{{\"IpAddress\":{{\"aws:SourceIp\":\"{LOOPBACK}/32\"}}}}"),
            None,
            true,
        ),
        (
            "the caller's own address, written bare",
            format!("{{\"IpAddress\":{{\"aws:SourceIp\":\"{LOOPBACK}\"}}}}"),
            None,
            true,
        ),
        (
            "a block the caller's address is not in",
            format!("{{\"IpAddress\":{{\"aws:SourceIp\":\"{FORWARDED_BLOCK}\"}}}}"),
            None,
            false,
        ),
        (
            "the whole IPv4 space, which every address is in",
            "{\"IpAddress\":{\"aws:SourceIp\":\"0.0.0.0/0\"}}".to_string(),
            None,
            true,
        ),
        (
            "a list holding the caller's own block beside another",
            format!(
                "{{\"IpAddress\":{{\"aws:SourceIp\":[\"{FORWARDED_BLOCK}\",\"{LOOPBACK}/32\"]}}}}"
            ),
            None,
            true,
        ),
        (
            "a list holding neither",
            format!("{{\"IpAddress\":{{\"aws:SourceIp\":[\"{FORWARDED_BLOCK}\",\"10.0.0.0/8\"]}}}}"),
            None,
            false,
        ),
        (
            "the negated clause, over a block the caller is not in",
            format!("{{\"NotIpAddress\":{{\"aws:SourceIp\":\"{FORWARDED_BLOCK}\"}}}}"),
            None,
            true,
        ),
        (
            "the negated clause, over the caller's own block",
            format!("{{\"NotIpAddress\":{{\"aws:SourceIp\":\"{LOOPBACK}/32\"}}}}"),
            None,
            false,
        ),
        (
            "the block of the address a proxy states the request was forwarded for",
            format!("{{\"IpAddress\":{{\"aws:SourceIp\":\"{FORWARDED_BLOCK}\"}}}}"),
            Some(FORWARDED_ADDRESS),
            true,
        ),
        (
            "the loopback block, for a request forwarded for another address",
            format!("{{\"IpAddress\":{{\"aws:SourceIp\":\"{LOOPBACK}/32\"}}}}"),
            Some(FORWARDED_ADDRESS),
            false,
        ),
    ];

    for (index, (case, condition, forwarded_for, served)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let now = SystemTime::now();
        let token = format!("an-issuance-for-the-network-row-{index}");
        record_issuance(&engine, &token, &[], now);
        let (role_arn, _) = super::sts_sessions::seed_role(
            &engine,
            &format!("AROANETWORKROW{index:08}"),
            &format!("network-{index}"),
            "/",
            Some(&trust_policy(
                &["sts:AssumeRoleWithWebIdentity"],
                Some(&condition),
            )),
            Some(43_200),
        );

        let (status, body) = exchange_from(&router, &role_arn, &token, forwarded_for).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the clause holds for this request, so the exchange must be \
                 served, got {status} {body}"
            );
            assert!(
                element(&body, "AccessKeyId").is_some(),
                "case {case:?}: a served exchange vends a credential, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the clause does not hold for this request, so the exchange \
                 must be refused, got {status} {body}"
            );
            assert_eq!(
                refusal(&body),
                (
                    Some("AccessDenied".to_string()),
                    Some(NOT_AUTHORIZED_MESSAGE.to_string())
                ),
                "case {case:?}: expected the refusal of this exchange, got {body}"
            );
            assert!(
                element(&body, "AccessKeyId").is_none(),
                "case {case:?}: a refused exchange vends nothing, got {body}"
            );
        }
    }
}

/// RULE 2: the refusal of a web identity exchange names the operation the caller invoked —
/// including the refusal of a TAG-CARRYING token at a role whose trust policy allows only the
/// assume, whose twin role allowing `sts:TagSession` beside it serves the very same token.
#[tokio::test]
async fn the_refusal_of_an_exchange_names_the_operation_the_caller_invoked() {
    // (case, the principal tags the issuance carries, the actions the trust policy allows,
    // whether the exchange is served)
    type GrantRow = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
        bool,
    );
    let rows: Vec<GrantRow> = vec![
        (
            "an untagged token at a role allowing only the assume",
            &[],
            &["sts:AssumeRoleWithWebIdentity"],
            true,
        ),
        (
            "a tagged token at a role allowing only the assume",
            &[("department", "engineering")],
            &["sts:AssumeRoleWithWebIdentity"],
            false,
        ),
        (
            "the same tagged token at the twin role allowing the tagging too",
            &[("department", "engineering")],
            &["sts:AssumeRoleWithWebIdentity", "sts:TagSession"],
            true,
        ),
        (
            "a tagged token at a role allowing only the tagging",
            &[("department", "engineering")],
            &["sts:TagSession"],
            false,
        ),
        (
            "an untagged token at a role allowing nothing of this exchange",
            &[],
            &["sts:AssumeRole"],
            false,
        ),
    ];

    for (index, (case, tags, actions, served)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let now = SystemTime::now();
        let token = format!("an-issuance-for-the-grant-row-{index}");
        record_issuance(&engine, &token, tags, now);
        let (role_arn, _) = super::sts_sessions::seed_role(
            &engine,
            &format!("AROAGRANTROW{index:010}"),
            &format!("grant-{index}"),
            "/",
            Some(&trust_policy(actions, None)),
            Some(43_200),
        );

        let (status, body) = exchange_from(&router, &role_arn, &token, None).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the trust policy admits this exchange, got {status} {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the trust policy withholds a grant this exchange needs, got \
                 {status} {body}"
            );
            assert_eq!(
                refusal(&body),
                (
                    Some("AccessDenied".to_string()),
                    Some(NOT_AUTHORIZED_MESSAGE.to_string())
                ),
                "case {case:?}: the refusal names the operation the caller invoked, got {body}"
            );
            assert!(
                element(&body, "AccessKeyId").is_none(),
                "case {case:?}: a refused exchange vends nothing, got {body}"
            );
        }
    }
}
