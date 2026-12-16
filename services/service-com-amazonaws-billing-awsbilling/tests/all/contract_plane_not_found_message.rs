// SPDX-License-Identifier: CC0-1.0

//! What this service's private pricing operations ANSWER when an identifier a
//! request names resolves to nothing, end to end over the awsJson1_0 wire.
//!
//! One rule: a `ResourceNotFoundException` of this surface carries the fixed
//! sentence this service answers for that error class — it names nothing of the
//! request — and reports WHICH identifier resolved to nothing in `resourceId`
//! and what KIND of resource it was in `resourceType`. So no two of these
//! refusals word the same condition differently, and a client that branches on
//! the message sees one sentence whichever operation it asked and whichever
//! identifier it got wrong.
//!
//! The rows differ along everything the rule generalises over: the operation
//! (every one of this surface's eight, reads and writers alike), the KIND of
//! identifier that resolves to nothing (the contract ARN, an investment summary
//! under a stored contract, an investment under a stored summary, an
//! attestation of a stored contract), and the form of the unresolvable value
//! (plain, the punctuation the member admits, the shortest and the longest it
//! admits).
//!
//! The harness (the router over one shared engine, the call and the contract
//! constructor) is the one `private_pricing_contracts.rs` and `billing_views.rs`
//! own, so this suite drives the same records the same way the other contract
//! suites do.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    contract_arn, ContractualInvestment, ContractualInvestmentSummary, ContractualInvestmentTerms,
    OutcomeBasedTerms, ATTESTATION_RESOURCE_TYPE, CONTRACT_RESOURCE_TYPE,
    INVESTMENT_RESOURCE_TYPE, INVESTMENT_SUMMARY_RESOURCE_TYPE, INVESTMENT_TYPE_OUTCOME_BASED,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;

use crate::billing_views::{call, error_code};
use crate::private_pricing_contracts::{eligible, emulator, record};
use crate::rejection_fidelity::message;

/// The sentence this service answers a not-found refusal of its private pricing
/// surface with. Recorded behavior: the model declares
/// `ResourceNotFoundException` (client error, HTTP 404) for every operation
/// driven here but states no message text for it
/// (`smithy_query(query="operation", operation="GetContractInformation")`), and
/// what the service answers is this whole sentence as fixed text — it carries no
/// value of the request.
const NOT_FOUND_MESSAGE: &str = "The requested resource was not found";

/// The contract every case with a STORED contract addresses, and the investment
/// summary and investment recorded under it.
const CONTRACT_ID: &str = "ppa-not-found-wording";
const SUMMARY_ID: &str = "summary-not-found-wording";
const INVESTMENT_ID: &str = "outcome-not-found-wording";

/// How many free characters the resource segment of a contract ARN admits
/// before the alphanumeric it must end on. Source: the `contractArn` member's
/// `ArnString` pattern
/// `^arn:aws[a-z-]*:billing::[0-9]{12}:contract/[a-zA-Z0-9_\+=\.\@-]{0,70}[a-zA-Z0-9]$`
/// (`smithy_query(query="operation", operation="GetContractInformation")`).
const CONTRACT_ID_FREE_LEN: usize = 70;

/// How long an identifier member of this surface may be. Source: the
/// `investmentSummaryId`, `investmentId` and `attestationId` members, all
/// `IdentifierString`, length 1..36, pattern `^[a-zA-Z0-9_\-]+$`
/// (`smithy_query(query="operation", operation="ListContractualInvestments")`).
const IDENTIFIER_MAX_LEN: usize = 36;

/// How a row builds its request: from the contract ARN it addresses and the
/// contract document id it presents.
type RequestOf = fn(&str, &str) -> Value;

/// Every operation of this surface that resolves a `contractArn`, each with the
/// smallest well-formed request that reaches the lookup — the six the recorded
/// refusals cover plus the two writers that resolve the same ARN.
fn operations() -> [(&'static str, RequestOf); 8] {
    [
        ("GetContractInformation", |arn, _| {
            json!({ "contractArn": arn })
        }),
        ("AssociateContract", |arn, document_id| {
            json!({ "contractArn": arn, "contractDocumentId": document_id })
        }),
        ("DisassociateContract", |arn, _| {
            json!({ "contractArn": arn })
        }),
        ("ListContractualInvestmentSummaries", |arn, _| {
            json!({ "contractArn": arn })
        }),
        ("ListContractualInvestments", |arn, _| {
            json!({ "contractArn": arn, "investmentSummaryId": SUMMARY_ID })
        }),
        ("ListContractualInvestmentAttestations", |arn, _| {
            json!({ "contractArn": arn })
        }),
        ("CancelContractualInvestmentAttestation", |arn, _| {
            json!({
                "contractArn": arn,
                "attestationId": "att-nothing-recorded",
                "reason": "the outcome was withdrawn",
            })
        }),
        (
            "CreateContractualInvestmentAttestation",
            |arn, document_id| submission(arn, document_id, SUMMARY_ID, INVESTMENT_ID),
        ),
    ]
}

/// The smallest well-formed `CreateContractualInvestmentAttestation` request
/// for the contract, summary and investment it names.
fn submission(arn: &str, document_id: &str, summary_id: &str, investment_id: &str) -> Value {
    json!({
        "contractArn": arn,
        "contractDocumentId": document_id,
        "investmentSummaryId": summary_id,
        "investmentId": investment_id,
        "approverDetails": {
            "name": "Dana Reyes",
            "title": "Chief Financial Officer",
            "email": "dana.reyes@example.com",
        },
        "attestationDetails": {
            "attestationValue": {
                "attestationAmount": { "currencyCode": "USD", "currencyAmount": "2500.00" },
            },
        },
    })
}

/// The contract ids no contract is stored under, each in a form the modeled
/// pattern admits: a plain one, one of the punctuation the pattern allows, the
/// shortest resource segment it admits and the longest.
fn absent_contract_ids() -> Vec<(&'static str, String)> {
    vec![
        ("a plain contract id", "ppa-nothing-stored".to_string()),
        (
            "a contract id of the admitted punctuation",
            "ppa_+=.@-nothing1".to_string(),
        ),
        ("the shortest contract id the pattern admits", "p".to_string()),
        (
            "the longest contract id the pattern admits",
            format!("{}z", "0".repeat(CONTRACT_ID_FREE_LEN)),
        ),
    ]
}

/// The identifier values a row names that resolve to nothing under a STORED
/// contract, each in a form `IdentifierString` admits.
fn absent_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("a plain identifier", "nothing-recorded".to_string()),
        (
            "an identifier of the admitted punctuation",
            "nothing_recorded-2".to_string(),
        ),
        ("the shortest identifier the member admits", "n".to_string()),
        (
            "the longest identifier the member admits",
            "n".repeat(IDENTIFIER_MAX_LEN),
        ),
    ]
}

/// An attestation window that is open while the case runs, so what refuses a
/// submission is the identifier it names and never the clock.
fn open_window() -> (SystemTime, SystemTime) {
    let now = SystemTime::now();
    (
        now - Duration::from_secs(24 * 60 * 60),
        now + Duration::from_secs(365 * 24 * 60 * 60),
    )
}

/// Record the contract every stored-contract case addresses, with one
/// investment summary awarding one outcome-based investment, and answer the
/// contract's ARN and the id printed on its document.
fn seed(engine: &Arc<engine::InMemoryEngine>) -> (String, String) {
    let contract = eligible(
        CONTRACT_ID,
        "2026-01-01T00:00:00Z",
        "2027-12-31T23:59:59Z",
        Some("Cross-Service"),
    );
    let arn = contract.arn.clone();
    let document_id = contract.contract_document_id.clone();
    record(engine, std::slice::from_ref(&contract));

    let window = open_window();
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    assert!(
        state.record_contractual_investment_summary(ContractualInvestmentSummary {
            contract_arn: arn.clone(),
            investment_summary_id: SUMMARY_ID.to_string(),
            investment_name: "outcomes under test".to_string(),
            investment_type: INVESTMENT_TYPE_OUTCOME_BASED.to_string(),
            max_allowed_disbursement: None,
            investments: vec![ContractualInvestment {
                investment_id: INVESTMENT_ID.to_string(),
                currency_code: "USD".to_string(),
                terms: ContractualInvestmentTerms::OutcomeBased(OutcomeBasedTerms {
                    outcome_description: "complete the outcome".to_string(),
                    attestation_window_start: window.0,
                    attestation_window_end: window.1,
                    multipliers: Vec::new(),
                    restriction_caps_minor: vec![1_000_000],
                    disbursed_value_minor: 0,
                }),
            }],
        }),
        "the store must take the investment summary of {arn:?}"
    );
    drop(state);
    (arn, document_id)
}

/// Assert one refusal: the modeled 404, the fixed sentence, and the identifier
/// and kind the error's own members report.
fn assert_not_found(
    case: &str,
    status: u16,
    body: &Value,
    resource_id: &str,
    resource_type: &str,
) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected the modeled 404 ResourceNotFoundException, got {status} {body}"
    );
    assert_eq!(
        message(body),
        NOT_FOUND_MESSAGE,
        "case {case:?}: expected this surface's fixed not-found sentence, got {:?}",
        message(body)
    );
    // A value long enough not to occur inside an English sentence by chance is
    // also checked not to appear in it, so a refusal cannot smuggle the
    // identifier into the text instead of into `resourceId`.
    if resource_id.len() >= 8 {
        assert!(
            !message(body).contains(resource_id),
            "case {case:?}: the sentence is fixed text and names nothing of the request, got {:?}",
            message(body)
        );
    }
    assert_eq!(
        (body["resourceId"].as_str(), body["resourceType"].as_str()),
        (Some(resource_id), Some(resource_type)),
        "case {case:?}: expected the refusal to report what resolved to nothing, got {body}"
    );
}

#[tokio::test]
async fn every_operation_refuses_an_unstored_contract_arn_with_the_one_sentence() {
    let (router, engine) = emulator();
    // A contract of this account IS stored, so each refusal below is about the
    // ARN the request named and not about an empty store.
    let (_, document_id) = seed(&engine);

    for (operation, request_of) in operations() {
        for (form, contract_id) in absent_contract_ids() {
            let arn = contract_arn(&contract_id);
            let case = format!("{operation}: {form}");
            let (status, body) = call(&router, operation, &request_of(&arn, &document_id)).await;
            assert_not_found(&case, status, &body, &arn, CONTRACT_RESOURCE_TYPE);
        }
    }
}

#[tokio::test]
async fn an_identifier_under_a_stored_contract_is_refused_with_the_same_sentence() {
    let (router, engine) = emulator();
    let (arn, document_id) = seed(&engine);

    for (form, identifier) in absent_identifiers() {
        // Columns: the operation, the request naming the identifier that
        // resolves to nothing, and the kind of resource it addressed.
        let rows: Vec<(&str, Value, &str)> = vec![
            (
                "ListContractualInvestments",
                json!({ "contractArn": arn, "investmentSummaryId": identifier }),
                INVESTMENT_SUMMARY_RESOURCE_TYPE,
            ),
            (
                "ListContractualInvestmentAttestations",
                json!({ "contractArn": arn, "investmentSummaryId": identifier }),
                INVESTMENT_SUMMARY_RESOURCE_TYPE,
            ),
            (
                "CreateContractualInvestmentAttestation",
                submission(&arn, &document_id, &identifier, INVESTMENT_ID),
                INVESTMENT_SUMMARY_RESOURCE_TYPE,
            ),
            (
                "CreateContractualInvestmentAttestation",
                submission(&arn, &document_id, SUMMARY_ID, &identifier),
                INVESTMENT_RESOURCE_TYPE,
            ),
            (
                "CancelContractualInvestmentAttestation",
                json!({
                    "contractArn": arn,
                    "attestationId": identifier,
                    "reason": "the outcome was withdrawn",
                }),
                ATTESTATION_RESOURCE_TYPE,
            ),
        ];

        for (operation, request, resource_type) in rows {
            let case = format!("{operation}: {form} as the {resource_type}");
            let (status, body) = call(&router, operation, &request).await;
            assert_not_found(&case, status, &body, &identifier, resource_type);
        }
    }
}

#[tokio::test]
async fn the_identifiers_that_do_resolve_are_not_refused() {
    // The positive control: with every identifier resolvable, the same requests
    // are answered rather than refused, so the refusals above are about what did
    // not resolve and not a blanket 404.
    let (router, engine) = emulator();
    let (arn, document_id) = seed(&engine);

    for (operation, request) in [
        (
            "ListContractualInvestments",
            json!({ "contractArn": arn, "investmentSummaryId": SUMMARY_ID }),
        ),
        (
            "ListContractualInvestmentAttestations",
            json!({ "contractArn": arn, "investmentSummaryId": SUMMARY_ID }),
        ),
        (
            "ListContractualInvestmentSummaries",
            json!({ "contractArn": arn }),
        ),
        ("GetContractInformation", json!({ "contractArn": arn })),
    ] {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected the stored contract to be reported, got {status} {body}"
        );
    }

    // The writer too: the submission that names the stored summary and
    // investment is taken, and the attestation it mints is then cancellable by
    // the id it answered with — so an `attestationId` that resolves is not the
    // refusal above either.
    let (status, body) = call(
        &router,
        "CreateContractualInvestmentAttestation",
        &submission(&arn, &document_id, SUMMARY_ID, INVESTMENT_ID),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a submission naming the stored investment\": expected it to be taken, got \
         {status} {body}"
    );
    let attestation_id = body["attestationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !attestation_id.is_empty(),
        "case \"a submission naming the stored investment\": expected the minted attestation id, \
         got {body}"
    );
    let (status, body) = call(
        &router,
        "CancelContractualInvestmentAttestation",
        &json!({
            "contractArn": arn,
            "attestationId": attestation_id,
            "reason": "the outcome was withdrawn",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"cancelling the attestation that was minted\": expected it to be cancelled, got \
         {status} {body}"
    );
}
