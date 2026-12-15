// SPDX-License-Identifier: CC0-1.0

//! The single use a registration token stands for.
//!
//! `ExpiredTokenException` is documented for three causes, one of them being that "the
//! buyer has resubmitted the registration token", and the same sentence says what a
//! seller is to do with the token it was handed: "Your SaaS registration website should
//! redeem this token as soon as it is submitted by the buyer's browser." `ResolveCustomer`
//! is that redemption — "the registration token is resolved through this API to obtain a
//! CustomerIdentifier along with the CustomerAWSAccountId, ProductCode, and LicenseArn" —
//! so the rule driven here is: resolving a token spends it, and every later submission of
//! the same token is refused as an expired token, while the token itself stays known.
//!
//! The rows differ along what that generalises over — which members the registration
//! carries, whether the token was minted with an expiry at all, the characters the token
//! itself is spelled in, and how many times the buyer resubmits it — rather than along the
//! shape of any one recorded request. Each row's FIRST submission is answered after every
//! earlier row has been redeemed, which is what shows redemption is a fact of the token
//! submitted and not of the table.

use serde_json::{json, Value};

use super::*;

/// The sentence `ExpiredTokenException` is answered with, spelled here rather than taken
/// from the crate so a reworded message fails.
const EXPIRED_MESSAGE: &str = "The submitted registration token has expired";

/// One row: a token this service's table holds, the registration it was minted for, and
/// how many times the buyer resubmits it after the submission that resolves it.
struct Row {
    case: &'static str,
    token: String,
    entry: TokenEntry,
    resubmissions: usize,
}

/// The rows the redemption rule generalises over: every registration shape the seeded
/// table holds, a registration whose token carries an expiry the clock has not reached,
/// and a token spelled in the base64 characters a browser submits — each resubmitted a
/// different number of times.
fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = token_rows()
        .into_iter()
        .enumerate()
        .map(|(index, row)| Row {
            case: row.label,
            token: row.token.to_string(),
            entry: row.entry,
            // One more resubmission per row: the second submission is refused, and so is
            // the third and the fourth.
            resubmissions: 1 + index,
        })
        .collect();
    rows.push(Row {
        case: "a registration whose token carries an expiry the clock has not reached",
        token: "token-that-expires-long-after-this-run".to_string(),
        entry: TokenEntry {
            customer_identifier: String::new(),
            customer_aws_account_id: "503318842071".to_string(),
            product_code: PRODUCT.to_string(),
            license_arn: Some(
                "arn:aws:license-manager:us-east-1:503318842071:license/l-7c04ee".to_string(),
            ),
            metadata: Some(Metadata {
                agreement_id: Some("agmt-91ab72cd0ef".to_string()),
            }),
            expires_at: Some(SystemTime::now() + Duration::from_secs(24 * 3600)),
            redeemed_at: None,
        },
        resubmissions: 5,
    });
    rows.push(Row {
        case: "a token spelled in the base64 characters a browser submits",
        token: "eyJyZXN1Ym1pdHRlZCI6InJlZ2lzdHJhdGlvbiJ9".to_string(),
        entry: TokenEntry {
            customer_identifier: "Tt7nQp4".to_string(),
            customer_aws_account_id: "771200456983".to_string(),
            product_code: UNSUBSCRIBED_PRODUCT.to_string(),
            license_arn: None,
            metadata: None,
            expires_at: None,
            redeemed_at: None,
        },
        resubmissions: 2,
    });
    rows
}

/// Whether this service's table still holds `token`, and whether it is redeemed.
fn stored(engine: &engine::InMemoryEngine, token: &str) -> Option<Option<SystemTime>> {
    let state = engine.state::<MeteringState>();
    let state = state.lock();
    state
        .registration_tokens
        .get(token)
        .map(|entry| entry.redeemed_at)
}

/// Resolving a registration token redeems it, so every later submission of the same token
/// is an expired token — and the token stays known, never becoming one nobody minted.
#[tokio::test]
async fn a_resubmitted_registration_token_is_expired() {
    let (router, engine) = seeded();
    let rows = rows();

    {
        let state = engine.state::<MeteringState>();
        let mut state = state.lock();
        for row in &rows {
            state
                .registration_tokens
                .insert(row.token.clone(), row.entry.clone());
        }
    }
    let seeded_tokens = engine
        .state::<MeteringState>()
        .lock()
        .registration_tokens
        .len();

    for row in &rows {
        let case = row.case;
        let request = json!({"RegistrationToken": row.token});

        assert_eq!(
            stored(&engine, &row.token),
            Some(None),
            "case {case:?}: the token starts out awaiting its single use"
        );

        // The submission the token stands for: answered with the stored registration.
        let resolved = ok_call(&router, "ResolveCustomer", &request).await;
        assert_eq!(
            resolved.get("ProductCode").and_then(Value::as_str),
            named(&row.entry.product_code),
            "case {case:?}: expected the stored ProductCode, got {resolved}"
        );
        assert_eq!(
            resolved.get("CustomerAWSAccountId").and_then(Value::as_str),
            named(&row.entry.customer_aws_account_id),
            "case {case:?}: expected the stored CustomerAWSAccountId, got {resolved}"
        );
        assert!(
            stored(&engine, &row.token).is_some_and(|redeemed_at| redeemed_at.is_some()),
            "case {case:?}: the submission that resolved the token must redeem it, got {:?}",
            stored(&engine, &row.token)
        );

        // Every resubmission of it: the documented refusal, the same one each time.
        for attempt in 1..=row.resubmissions {
            let (status, answered) = call(&router, "ResolveCustomer", &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: resubmission {attempt} expected HTTP 400, got {status}: {answered}"
            );
            assert!(
                error_code(&answered).ends_with("ExpiredTokenException"),
                "case {case:?}: resubmission {attempt} expected ExpiredTokenException, got {}",
                error_code(&answered)
            );
            assert_eq!(
                error_message(&answered),
                EXPIRED_MESSAGE,
                "case {case:?}: resubmission {attempt} expected {EXPIRED_MESSAGE:?}, got {:?}",
                error_message(&answered)
            );
        }

        // A spent token is one this service MINTED, so it is expired rather than unknown:
        // the entry is still there, carrying the redemption that spent it.
        assert!(
            stored(&engine, &row.token).is_some_and(|redeemed_at| redeemed_at.is_some()),
            "case {case:?}: a resubmission leaves the redeemed token in the table, got {:?}",
            stored(&engine, &row.token)
        );
    }

    // The refusal is for a token this service knows: one nobody minted is still invalid,
    // so resubmission and never-minted are not answered alike.
    let (status, answered) = call(
        &router,
        "ResolveCustomer",
        &json!({"RegistrationToken": "a-token-this-service-never-minted"}),
    )
    .await;
    assert!(
        status == 400 && error_code(&answered).ends_with("InvalidTokenException"),
        "case never minted: expected 400 InvalidTokenException, got {status}: {answered}"
    );

    // Redemption writes nothing BUT the redemption: no token was added or dropped.
    let stored_tokens = engine
        .state::<MeteringState>()
        .lock()
        .registration_tokens
        .len();
    assert_eq!(
        stored_tokens, seeded_tokens,
        "redeeming a token must neither add nor remove one, expected {seeded_tokens}, got \
         {stored_tokens}"
    );
}
