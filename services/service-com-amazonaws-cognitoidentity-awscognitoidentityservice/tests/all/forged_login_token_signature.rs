// SPDX-License-Identifier: CC0-1.0

//! What a `Logins` entry's SIGNATURE has to be, over the same `MultiServiceRouter` the
//! production router builds, with the Amazon Cognito user pools service mounted on the SAME
//! engine — so the key a presented id token is verified against is the one `cognito-idp`
//! published for the pool that minted it.
//!
//! RULE: a `Logins` entry presented under an identity provider whose published verification
//! keys this emulator holds is honoured only while the signature it carries checks out over
//! the bytes presented, against a key that provider publishes; one that does not is refused
//! with the modelled `NotAuthorizedException` (HTTP 400, "Invalid login token. Token
//! signature invalid.") before an identity is resolved, linked or a token minted. An
//! identity provider signs the tokens it issues and publishes the verifying half of that
//! key, so any holder of one legitimate token can rewrite any part of it and re-sign it with
//! a key of its own — checking the signature is the whole of what tells a login OF that
//! provider's user from a value its holder wrote itself, and nothing that follows from a
//! login (an identity, an OpenID Connect token, a session of the pool's authenticated role)
//! may rest on an unchecked one.
//!
//! The rows differ along WHICH part of the token was rewritten after the pool signed it —
//! the signature segment, the claim set, the key the header names — and along WHICH operation
//! of this service the value is presented to, each of which validates the logins it is
//! handed. The token as the pool minted it is a row throughout, so a refusal can only be
//! earned by the forgery rather than by the pool's configuration.

use serde_json::{json, Value};

use crate::identity_pool_flow::error_code;
use crate::server_side_token_check::{logins, signed_in_user, user_pool, Emulator, UserPool};
use service_com_amazonaws_cognitoidentity_awscognitoidentityservice::state::base64_url;

/// The wire error code every refusal below carries.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// The status this service answers a modelled client error with (`awsJson1_1` discriminates
/// the failure by the error type in the body).
const REFUSED_STATUS: u16 = 400;

/// How AWS words the refusal of a presented login whose signature could not be verified,
/// spelled out here so the wire-visible text is pinned by the test rather than read back out
/// of the crate. Fixed text: nothing in it is taken from the request or from stored state.
const UNVERIFIED_SIGNATURE_MESSAGE: &str = "Invalid login token. Token signature invalid.";

/// An identity pool fronted by `pool`'s user pool, asking for no server-side token check —
/// so the signature is the only thing standing between the presented value and the pool's
/// authenticated role. Answers its `IdentityPoolId`.
async fn identity_pool(emulator: &Emulator, name: &str, pool: &UserPool) -> String {
    emulator
        .identity_pool(name, &pool.provider_name, &pool.client_id, Some(false))
        .await
}

/// The three segments of a compact JWS (RFC 7515 §3.1), which every token a user pool mints
/// is.
fn segments(id_token: &str) -> Vec<&str> {
    let segments: Vec<&str> = id_token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "a minted id token is a compact JWS of three segments, got {id_token:?}"
    );
    segments
}

/// One segment's JSON object, decoded from the base64url a JWS segment carries it in.
fn decoded(segment: &str) -> Value {
    let mut padded = segment.replace('-', "+").replace('_', "/");
    while !padded.len().is_multiple_of(4) {
        padded.push('=');
    }
    let bytes = aws_smithy_types::base64::decode(&padded)
        .unwrap_or_else(|error| panic!("a minted token's segments are base64url ({error})"));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("a minted token's segments are JSON ({error})"))
}

/// `id_token` with `member` of its claim set replaced by `value`, the pool's own signature
/// segment kept: the body a holder rewrites while presenting the signature it was handed.
fn with_claim(id_token: &str, member: &str, value: Value) -> String {
    let segments = segments(id_token);
    let mut claims = decoded(segments[1]);
    claims
        .as_object_mut()
        .expect("a claim set is a JSON object")
        .insert(member.to_string(), value);
    format!(
        "{}.{}.{}",
        segments[0],
        base64_url(claims.to_string().as_bytes()),
        segments[2]
    )
}

/// `id_token` with its JOSE header's `kid` (RFC 7515 §4.1.4) replaced by `key_id`, so the
/// token names a key its issuer publishes none of.
fn with_key_id(id_token: &str, key_id: &str) -> String {
    let segments = segments(id_token);
    let mut header = decoded(segments[0]);
    header
        .as_object_mut()
        .expect("a JOSE header is a JSON object")
        .insert("kid".to_string(), json!(key_id));
    format!(
        "{}.{}.{}",
        base64_url(header.to_string().as_bytes()),
        segments[1],
        segments[2]
    )
}

/// `id_token` carrying `signature` in place of the one its issuer wrote.
fn with_signature(id_token: &str, signature: &str) -> String {
    let segments = segments(id_token);
    format!("{}.{}.{}", segments[0], segments[1], signature)
}

/// Every way a holder of one legitimate id token rewrites it and presents the result, with
/// the case each is named by. `other` is a token ANOTHER user pool of this emulator signed,
/// which is where a signature of a key the presented token's issuer never published comes
/// from.
fn forged_rows(id_token: &str, other: &str) -> Vec<(&'static str, String)> {
    let signature = segments(id_token)[2].to_string();
    vec![
        (
            "the signature segment replaced by a signature of the holder's own key, over \
             another issuer's token",
            with_signature(id_token, segments(other)[2]),
        ),
        (
            "the claim set rewritten after signing, naming another subject",
            with_claim(id_token, "sub", json!("7f3a1c2e-0000-4000-8000-0123456789ab")),
        ),
        (
            "the claim set rewritten after signing, naming another audience",
            with_claim(id_token, "aud", json!("someone-elses-client")),
        ),
        (
            "the header rewritten to name a key the pool publishes none of",
            with_key_id(id_token, "0000000000000000000000000000000000000000000="),
        ),
        (
            "one character of the signature segment flipped",
            with_signature(
                id_token,
                &format!(
                    "{}{}",
                    &signature[..signature.len() - 1],
                    if signature.ends_with('A') { "B" } else { "A" }
                ),
            ),
        ),
    ]
}

/// Assert that `body` is the refusal a presented login whose signature does not check out
/// earns, and carries nothing a served call would answer with.
fn assert_refused(case: &str, what: &str, status: u16, body: &Value) {
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: {what} must be refused HTTP {REFUSED_STATUS}, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        NOT_AUTHORIZED,
        "case {case:?}: {what} must be refused {NOT_AUTHORIZED}, got {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(UNVERIFIED_SIGNATURE_MESSAGE),
        "case {case:?}: {what} must report {UNVERIFIED_SIGNATURE_MESSAGE:?}, got {body}"
    );
    for withheld in ["Token", "IdentityId", "Credentials"] {
        assert!(
            body.get(withheld).is_none(),
            "case {case:?}: a refused {what} carries no {withheld}, got {body}"
        );
    }
}

/// RULE at the mint the basic (classic) flow starts with: `GetOpenIdToken` mints for a login
/// whose signature its issuer's published key verifies, and for no other — so no holder of a
/// legitimate token can re-sign its body and walk away with an OpenID Connect token for the
/// identity it names, which is what a client then exchanges with STS for a session of the
/// pool's authenticated role.
#[tokio::test]
async fn get_open_id_token_mints_only_for_a_login_its_issuer_signed() {
    let emulator = Emulator::new();
    let pool = user_pool(&emulator, "forged-signature-pool").await;
    let other_pool = user_pool(&emulator, "forged-signature-other").await;
    let identity_pool_id = identity_pool(&emulator, "forged-signature", &pool).await;
    let id_token = signed_in_user(&emulator, &pool, "forged-user").await;
    let other_token = signed_in_user(&emulator, &other_pool, "other-user").await;
    let presented = logins(&pool, &id_token);

    // The identity the mint is for, reached with the token as the pool minted it.
    let got = emulator
        .identity_ok(
            "GetId",
            &json!({"IdentityPoolId": &identity_pool_id, "Logins": &presented}),
        )
        .await;
    let identity_id = got["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("GetId answers an IdentityId: {got}"))
        .to_string();

    for (case, forged) in forged_rows(&id_token, &other_token) {
        let (status, body) = emulator
            .identity(
                "GetOpenIdToken",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": {&pool.provider_name: &forged},
                }),
            )
            .await;
        assert_refused(case, "GetOpenIdToken", status, &body);
    }

    // The token as the pool minted it still mints, after every forgery above: the refusals
    // changed nothing about the identity or the pool.
    let (status, body) = emulator
        .identity(
            "GetOpenIdToken",
            &json!({"IdentityId": &identity_id, "Logins": &presented}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the token the pool minted must still mint, got {status} with {body}"
    );
    assert_eq!(
        body["IdentityId"].as_str(),
        Some(identity_id.as_str()),
        "the mint names the identity it was asked for, got {body}"
    );
    assert!(
        body["Token"].as_str().is_some_and(|token| !token.is_empty()),
        "a served GetOpenIdToken carries a Token, got {body}"
    );
}

/// RULE at every other call handed a `Logins` map: validating a login is part of taking one,
/// so `GetId` resolves no identity for a forged signature, `GetCredentialsForIdentity` vends
/// no session for one, and `UnlinkIdentity` detaches nothing — and the identity the pool
/// holds is untouched by all of it.
#[tokio::test]
async fn every_call_handed_a_login_refuses_a_signature_the_issuer_did_not_write() {
    let emulator = Emulator::new();
    let pool = user_pool(&emulator, "forged-operations-pool").await;
    let other_pool = user_pool(&emulator, "forged-operations-other").await;
    let identity_pool_id = identity_pool(&emulator, "forged-operations", &pool).await;
    let id_token = signed_in_user(&emulator, &pool, "operations-user").await;
    let other_token = signed_in_user(&emulator, &other_pool, "other-user").await;
    let presented = logins(&pool, &id_token);
    let got = emulator
        .identity_ok(
            "GetId",
            &json!({"IdentityPoolId": &identity_pool_id, "Logins": &presented}),
        )
        .await;
    let identity_id = got["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("GetId answers an IdentityId: {got}"))
        .to_string();

    for (case, forged) in forged_rows(&id_token, &other_token) {
        let forged_logins = json!({&pool.provider_name: &forged});
        let (status, body) = emulator
            .identity(
                "GetId",
                &json!({"IdentityPoolId": &identity_pool_id, "Logins": &forged_logins}),
            )
            .await;
        assert_refused(case, "GetId", status, &body);

        let (status, body) = emulator
            .identity(
                "GetCredentialsForIdentity",
                &json!({"IdentityId": &identity_id, "Logins": &forged_logins}),
            )
            .await;
        assert_refused(case, "GetCredentialsForIdentity", status, &body);

        let (status, body) = emulator
            .identity(
                "UnlinkIdentity",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": &forged_logins,
                    "LoginsToRemove": [&pool.provider_name],
                }),
            )
            .await;
        assert_refused(case, "UnlinkIdentity", status, &body);
    }

    // Nothing the forgeries asked for happened: the pool holds the one identity its own
    // user's token reached, still linked to the provider that token was made under, and that
    // token still vends.
    let listed = emulator
        .identity_ok(
            "ListIdentities",
            &json!({"IdentityPoolId": &identity_pool_id, "MaxResults": 60}),
        )
        .await;
    let identities = listed["Identities"]
        .as_array()
        .unwrap_or_else(|| panic!("ListIdentities answers Identities: {listed}"));
    assert_eq!(
        identities.len(),
        1,
        "the forged logins minted no identity, got {listed}"
    );
    let described = emulator
        .identity_ok("DescribeIdentity", &json!({"IdentityId": &identity_id}))
        .await;
    assert_eq!(
        described["Logins"].as_array().map(Vec::as_slice),
        Some([json!(&pool.provider_name)].as_slice()),
        "the identity is still linked to the provider its own token was made under, got \
         {described}"
    );
    let (status, body) = emulator
        .identity(
            "GetCredentialsForIdentity",
            &json!({"IdentityId": &identity_id, "Logins": &presented}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the token the pool minted must still vend, got {status} with {body}"
    );
    assert!(
        body["Credentials"]["AccessKeyId"]
            .as_str()
            .is_some_and(|key| !key.is_empty()),
        "a served vend carries an access key id, got {body}"
    );
}
