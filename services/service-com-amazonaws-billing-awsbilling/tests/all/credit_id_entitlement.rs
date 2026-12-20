// SPDX-License-Identifier: CC0-1.0

//! What the credit plane answers a `creditId` with, end to end over the
//! awsJson1_0 wire, for `SplitCredit` and `TransferCredit` — the two operations
//! a request addresses a credit by its id in.
//!
//! Two rules, one per decision the id goes through:
//!
//! 1. `creditId` identifies a credit, and this service carries that id as a
//!    `Long` (`GetCreditAllocationHistory$creditId`), so a value whose digits
//!    denote a number larger than that type holds denotes no credit ID the
//!    service can issue. It is refused with the modelled `ValidationException`
//!    (HTTP 400) as a FIELD validation failure naming `creditId`, decided before
//!    the ledger is consulted — and the magnitude is what decides, not the
//!    spelling, so a 32-character value padded with leading zeros still names
//!    the credit its digits denote.
//! 2. A `creditId` the caller cannot be shown to be entitled to — one it neither
//!    owns nor pays for the owner of, a credit the ledger holds none under
//!    included — is refused with the modelled `AccessDeniedException` (HTTP
//!    403), which names nothing from the request or the store, so a caller
//!    learns nothing about the credits of accounts it has no claim on. The
//!    modelled `ResourceNotFoundException` (HTTP 404) answers the ARN-addressed
//!    paths its own documentation describes ("the specified ARN in the request
//!    doesn't exist"), and neither operation's input carries an ARN.
//!
//! The rows span what the rules generalise over: the magnitude of the id (both
//! sides of the published bound of the type that carries it, the lowest value it
//! holds, and the longest value the modelled string admits), how the request
//! spells it (short and padded to the modelled maximum), whether the ledger holds
//! a credit under it, and who owns the credit it names — asserted for each
//! operation, since the rules are the credit plane's rather than one handler's.
//!
//! The wire harness (`call`, `error_code`, `message`) and the credit builder are
//! the ones `billing_views.rs`, `rejection_fidelity.rs` and `credits.rs` own.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{Credit, CreditAmount};
use service_com_amazonaws_billing_awsbilling::{
    ComAmazonawsBillingAwsbillingState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, error_code, now_secs, ACCOUNT_ID};
use crate::credits::{credit, seed};
use crate::rejection_fidelity::message;

/// A linked account of the same consolidated billing family as the caller: the
/// destination a transfer of a credit the caller pays for may name.
const MEMBER_ACCOUNT: &str = "210987654321";

/// A 12-digit account id in no consolidated billing family of this emulator.
const OUTSIDE_ACCOUNT: &str = "999999999999";

/// Seconds in a day, for the period the ledger is read back over.
const DAY: i64 = 24 * 60 * 60;

/// The id the ledger holds the caller's own credit under.
const OWN_CREDIT_ID: &str = "7";

/// The id the ledger holds a credit of an account outside the family under.
const OUTSIDE_CREDIT_ID: &str = "9";

/// The largest number a credit ID can denote: `GetCreditAllocationHistory`
/// carries a `creditId` as a `Long`
/// (`smithy_query(query="operation", operation="GetCreditAllocationHistory")`),
/// so the ids this service can issue are the ones that type holds.
const LARGEST_CREDIT_ID: &str = "9223372036854775807";

/// One past that bound, which the modelled `CreditId` string still admits (19
/// digits of `^[0-9]+$`).
const PAST_LARGEST_CREDIT_ID: &str = "9223372036854775808";

/// The longest value the modelled `CreditId` admits — `@length(min: 1, max: 32)`
/// over `^[0-9]+$` — spelling a number far past the bound.
const LONGEST_CREDIT_ID: &str = "99999999999999999999999999999999";

/// [`OWN_CREDIT_ID`] padded with leading zeros to those same 32 characters: the
/// longest spelling the model admits, denoting a credit the caller owns.
const PADDED_OWN_CREDIT_ID: &str = "00000000000000000000000000000007";

/// The sentence this service refuses a credit operation a caller has no claim on
/// with, for every operation and every id, so nothing of the request or of the
/// store leaks into it.
const NOT_AUTHORIZED: &str = "Not authorized to perform this credit operation.";

/// The sentence a `creditId` that denotes no credit ID at all is refused with:
/// fixed for the error class but for the input member that failed, which the
/// accompanying `ValidationExceptionField` names too.
const NOT_A_CREDIT_ID: &str = "creditId is not a valid credit ID.";

/// One router over ONE shared engine, holding the caller's own credit and a
/// credit of an account outside the consolidated billing family the caller is
/// the management account of.
///
/// Most credits are minted by AWS's billing systems rather than by an API of
/// this service, so the ledger is seeded the way those systems would and then
/// driven over the wire.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let mut state = state.lock();
        state
            .consolidated_billing_family
            .insert(MEMBER_ACCOUNT.to_string(), "Linked Account".to_string());
    }
    seed(
        &engine,
        vec![
            owned_credit(OWN_CREDIT_ID, ACCOUNT_ID),
            owned_credit(OUTSIDE_CREDIT_ID, OUTSIDE_ACCOUNT),
        ],
    );
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A stored credit of `account_id` with a balance two portions of the documented
/// minimum divide exactly, so a split of it is refused by nothing but the rules
/// under test.
fn owned_credit(credit_id: &str, account_id: &str) -> Credit {
    let mut one = credit(credit_id, account_id);
    one.initial_amount = money("400.00");
    one.remaining_amount = money("400.00");
    one
}

/// An amount in US dollars, as the store holds one.
fn money(currency_amount: &str) -> CreditAmount {
    CreditAmount {
        currency_code: "USD".to_string(),
        currency_amount: currency_amount.to_string(),
    }
}

/// One credit-addressed operation: its name, and the request body naming a
/// `creditId` that asks for a change the rules under test are the only obstacle
/// to.
struct Addressed {
    operation: &'static str,
    body_of: fn(&str) -> Value,
}

/// The two credit-addressed operations, each with the request body that names
/// `credit_id` and asks for a change the rules under test are the only obstacle
/// to.
fn addressed_by_credit_id() -> [Addressed; 2] {
    [
        Addressed {
            operation: "SplitCredit",
            body_of: |credit_id| {
                json!({
                    "creditId": credit_id,
                    "portions": [{ "amount": "200.00" }, { "amount": "200.00" }],
                })
            },
        },
        Addressed {
            operation: "TransferCredit",
            body_of: |credit_id| {
                json!({
                    "creditId": credit_id,
                    "destinationAccountId": MEMBER_ACCOUNT,
                })
            },
        },
    ]
}

/// Every credit `GetCredits` reports for the family, read as its payer so the
/// credits of member accounts are reported too — the ledger a refused call must
/// leave exactly as it stood.
async fn reported_credits(router: &MultiServiceRouter) -> Vec<Value> {
    let body = json!({
        "accountId": ACCOUNT_ID,
        "startDate": now_secs() - 30 * DAY,
        "payerAccountFlag": true,
    });
    let (status, answered) = call(router, "GetCredits", &body).await;
    assert_eq!(
        status, 200,
        "the credit read must answer, got {status} {answered:?}"
    );
    answered["credits"].as_array().cloned().unwrap_or_default()
}

/// One row: the `creditId` a request names, and the refusal the rules answer it
/// with for every credit-addressed operation.
struct Refused {
    case: &'static str,
    credit_id: &'static str,
    status: u16,
    code: &'static str,
    message: &'static str,
}

/// The ids no credit-addressed operation performs anything for.
fn refused() -> Vec<Refused> {
    vec![
        Refused {
            case: "one past the largest number a credit ID can denote",
            credit_id: PAST_LARGEST_CREDIT_ID,
            status: 400,
            code: "ValidationException",
            message: NOT_A_CREDIT_ID,
        },
        Refused {
            case: "the longest value the modelled CreditId admits",
            credit_id: LONGEST_CREDIT_ID,
            status: 400,
            code: "ValidationException",
            message: NOT_A_CREDIT_ID,
        },
        Refused {
            case: "the largest number a credit ID can denote, which no credit is held under",
            credit_id: LARGEST_CREDIT_ID,
            status: 403,
            code: "AccessDeniedException",
            message: NOT_AUTHORIZED,
        },
        Refused {
            case: "the lowest number the id type holds, which no credit is held under",
            credit_id: "0",
            status: 403,
            code: "AccessDeniedException",
            message: NOT_AUTHORIZED,
        },
        Refused {
            case: "an id well inside the range that no credit is held under",
            credit_id: "123456",
            status: 403,
            code: "AccessDeniedException",
            message: NOT_AUTHORIZED,
        },
        Refused {
            case: "a credit of an account outside the caller's billing family",
            credit_id: OUTSIDE_CREDIT_ID,
            status: 403,
            code: "AccessDeniedException",
            message: NOT_AUTHORIZED,
        },
    ]
}

#[tokio::test]
async fn a_credit_id_the_caller_has_no_claim_on_is_refused_the_same_way_whether_or_not_a_credit_is_held_under_it(
) {
    for Addressed { operation, body_of } in addressed_by_credit_id() {
        for row in refused() {
            let case = row.case;
            let (router, _engine) = emulator();
            let before = reported_credits(&router).await;

            let (status, body) = call(&router, operation, &body_of(row.credit_id)).await;
            assert_eq!(
                status, row.status,
                "case {case:?} ({operation}): expected HTTP {}, got {status} {body:?}",
                row.status
            );
            assert_eq!(
                error_code(&body),
                row.code,
                "case {case:?} ({operation}): expected {}, got {body:?}",
                row.code
            );
            assert_eq!(
                message(&body),
                row.message,
                "case {case:?} ({operation}): expected the sentence of this error class, got \
                 {body:?}"
            );
            if row.code == "ValidationException" {
                // The modelled `ValidationException` reports WHICH member failed
                // and why, so a client can fix the request from the error alone.
                assert_eq!(
                    body["reason"].as_str(),
                    Some("fieldValidationFailed"),
                    "case {case:?} ({operation}): expected the field-validation reason, got \
                     {body:?}"
                );
                let fields = body["fieldList"].as_array().cloned().unwrap_or_default();
                let named: Vec<(&str, &str)> = fields
                    .iter()
                    .map(|field| {
                        (
                            field["name"].as_str().unwrap_or_default(),
                            field["message"].as_str().unwrap_or_default(),
                        )
                    })
                    .collect();
                assert_eq!(
                    named,
                    vec![("creditId", NOT_A_CREDIT_ID)],
                    "case {case:?} ({operation}): expected the refusal to name creditId and \
                     repeat its sentence, got {body:?}"
                );
            } else {
                // Nothing about the store may reach a caller with no claim on the
                // credit it named.
                assert!(
                    !body["fieldList"].is_array(),
                    "case {case:?} ({operation}): an authorization refusal names no member, \
                     got {body:?}"
                );
            }

            assert_eq!(
                reported_credits(&router).await,
                before,
                "case {case:?} ({operation}): a refused call must leave every credit exactly \
                 as it stood"
            );
        }
    }
}

#[tokio::test]
async fn the_longest_spelling_of_a_credit_the_caller_owns_names_that_credit() {
    // The magnitude of the number decides whether a value is a credit ID, not
    // how many characters spell it: padded to the 32 the model admits, the id of
    // a credit the caller owns still names that credit, and the operation
    // performs the change.
    for Addressed { operation, body_of } in addressed_by_credit_id() {
        let (router, _engine) = emulator();
        let (status, body) = call(&router, operation, &body_of(PADDED_OWN_CREDIT_ID)).await;
        assert_eq!(
            status, 200,
            "case \"a padded spelling of the caller's own credit\" ({operation}): expected the \
             call to be performed, got {status} {body:?}"
        );
        // Each operation reports the credit it acted on under the id the ledger
        // holds it under, not the spelling the request used.
        let reported = body["parentCreditId"]
            .as_str()
            .or_else(|| body["sourceCreditId"].as_str());
        assert_eq!(
            reported,
            Some(OWN_CREDIT_ID),
            "case \"a padded spelling of the caller's own credit\" ({operation}): expected the \
             answer to report the credit the ledger holds, got {body:?}"
        );
    }
}
