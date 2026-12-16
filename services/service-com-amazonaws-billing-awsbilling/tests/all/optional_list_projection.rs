// SPDX-License-Identifier: CC0-1.0

//! What an empty stored list projects to, over the awsJson1_0 wire, in every
//! read of this crate that holds a list beside a record and reports it on an
//! optional modelled member.
//!
//! One rule, stated once in `crate::state::optional_list` and asserted here
//! through an operation of each read that calls it: a record with NOTHING
//! recorded in such a list is reported with that member ABSENT rather than as an
//! empty list, and a record that has entries reports them exactly as they are
//! recorded, in order. The table's rows differ along everything the rule
//! generalises over: the operation (`GetCredits`, `GetContractInformation`,
//! `ListContractualInvestments`, `ListContractualInvestmentAttestations`), the
//! member, the entry type (strings, modelled structures, amounts), how many
//! entries are recorded (none, one, several), and whether the answer carries the
//! record in a top-level list, in a union member or in a page of items.
//!
//! A credit is minted by the billing systems rather than by an API of this
//! service, and a private pricing contract, its investment terms and the
//! attestations against them are negotiated outside this API, so — as the suites
//! for those reads do — the cases put the records in state directly, through the
//! same shared engine the router hands every handler, and then read them back
//! over the wire.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    contract_arn, AttestationApprover, AttestedDistribution, Credit, ContractualInvestment,
    ContractualInvestmentAttestation, ContractualInvestmentSummary, ContractualInvestmentTerms,
    InvestmentMultiplierTerm, MultiplierKind, OutcomeBasedTerms, PrivatePricingContract,
    ATTESTATION_STATUS_PENDING_REVIEW, ATTESTATION_STATUS_REJECTED,
    CONTRACT_RESTRICTION_ATTESTATION_SELF_SERVICE_BLOCKED, INVESTMENT_TYPE_OUTCOME_BASED,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;

use crate::billing_views::{call, standalone_emulator_with_engine, ACCOUNT_ID};
// The credit the store is seeded with, the write that puts it there and the
// `GetCredits` request body already exist in this test crate, so this module
// starts from them rather than writing a second copy of either.
use crate::credits::{credit, request as credits_request, seed as seed_credits};

/// The credit that records none of its optional lists, and the one that records
/// all three. A `creditId` is "1-32 characters" of digits (`CreditId`).
const BARE_CREDIT_ID: &str = "900";
const LISTED_CREDIT_ID: &str = "901";

/// The contract carrying no restriction, and the one carrying the single
/// restriction the model's `ContractRestriction` enum declares.
const BARE_CONTRACT_ID: &str = "ppa-no-restrictions";
const RESTRICTED_CONTRACT_ID: &str = "ppa-restricted";

/// The investment summary the contract above records its investment terms
/// under, and the two investments it lists: one that caps and multiplies
/// nothing, one that records both.
const SUMMARY_ID: &str = "summary-optional-lists";
const BARE_INVESTMENT_ID: &str = "outcome-bare";
const RECORDED_INVESTMENT_ID: &str = "outcome-capped";

/// The attestations recorded against those investments: one nothing has
/// rejected, and one rejected with reasons.
const BARE_ATTESTATION_ID: &str = "att-pending";
const REJECTED_ATTESTATION_ID: &str = "att-rejected";

/// An account the contract makes eligible to receive an investment, and a
/// second one — both 12-digit ids that are not the caller.
const INVESTMENT_ACCOUNT: &str = "111122223333";
const SECOND_INVESTMENT_ACCOUNT: &str = "444455556666";

/// How far back the `GetCredits` window reaches, in days: wider than the seeded
/// credits' own validity, so every case reads a credit whose life overlaps it.
const LOOKBACK_DAYS: u64 = 60;

/// An instant from fixed epoch seconds — never one the code under test computed.
fn at_secs(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

/// A contract of the caller's own account, carrying `contract_restrictions`.
fn recorded_contract(contract_id: &str, contract_restrictions: &[&str]) -> PrivatePricingContract {
    PrivatePricingContract {
        arn: contract_arn(contract_id),
        term_start: at_secs(1_735_689_600),
        term_end: at_secs(1_798_761_600),
        contract_type: Some("Cross-Service".to_string()),
        associated: true,
        last_associated_at: Some(at_secs(1_735_689_600)),
        contract_document_id: format!("CTR-{contract_id}"),
        investment_accounts: vec![
            INVESTMENT_ACCOUNT.to_string(),
            SECOND_INVESTMENT_ACCOUNT.to_string(),
        ],
        contract_restrictions: contract_restrictions
            .iter()
            .map(|restriction| (*restriction).to_string())
            .collect(),
        legal_entities: vec!["Example Holdings".to_string()],
    }
}

/// One outcome-based investment of that contract, capping its disbursement at
/// `restriction_caps_minor` and multiplying attestation input by `multipliers`.
fn outcome_investment(
    investment_id: &str,
    restriction_caps_minor: Vec<i64>,
    multipliers: Vec<InvestmentMultiplierTerm>,
) -> ContractualInvestment {
    ContractualInvestment {
        investment_id: investment_id.to_string(),
        currency_code: "USD".to_string(),
        terms: ContractualInvestmentTerms::OutcomeBased(OutcomeBasedTerms {
            outcome_description: format!("complete the {investment_id} outcome"),
            attestation_window_start: at_secs(1_735_689_600),
            attestation_window_end: at_secs(1_798_761_600),
            multipliers,
            restriction_caps_minor,
            disbursed_value_minor: 0,
        }),
    }
}

/// One multiplier term, on the hundredths scale this service holds every amount
/// and rate on.
fn multiplier(unit: &str, kind: MultiplierKind, value_minor: i64) -> InvestmentMultiplierTerm {
    InvestmentMultiplierTerm {
        attestation_input_unit: unit.to_string(),
        kind,
        value_minor,
    }
}

/// One attestation as the store holds it.
///
/// Every attestation distributes its value across at least one eligible
/// investment account — a submission that names none allocates the whole value
/// to the contract's single eligible account — so the rows below differ in how
/// MANY accounts carry it rather than in whether any does, and the empty case of
/// the rule is carried by the rejection reasons.
fn recorded_attestation(
    attestation_id: &str,
    status: &str,
    distributions: &[(&str, i64)],
    rejection_reasons: &[&str],
) -> ContractualInvestmentAttestation {
    ContractualInvestmentAttestation {
        attestation_id: attestation_id.to_string(),
        contract_arn: contract_arn(BARE_CONTRACT_ID),
        investment_summary_id: SUMMARY_ID.to_string(),
        investment_id: RECORDED_INVESTMENT_ID.to_string(),
        attested_at: at_secs(1_767_225_600),
        updated_at: at_secs(1_767_312_000),
        status: status.to_string(),
        investment_disbursed_at: None,
        currency_code: "USD".to_string(),
        attested_value_minor: distributions
            .iter()
            .map(|(_, amount_minor)| *amount_minor)
            .sum(),
        distributions: distributions
            .iter()
            .map(|(account_id, amount_minor)| AttestedDistribution {
                account_id: (*account_id).to_string(),
                amount_minor: *amount_minor,
            })
            .collect(),
        rejection_reasons: rejection_reasons
            .iter()
            .map(|reason| (*reason).to_string())
            .collect(),
        approver: AttestationApprover {
            name: "Dana Reyes".to_string(),
            title: "Chief Financial Officer".to_string(),
            email: "dana.reyes@example.com".to_string(),
        },
        additional_recipients: Vec::new(),
        client_token: None,
        // Nothing has asked for these records to be cancelled and no submission
        // put them there, so the clock owes neither of them a lifecycle step:
        // each carries the status its row states for as long as the case runs.
        cancellation_reason: None,
        cancellation_completes_at: None,
        lifecycle_due_at: None,
    }
}

/// The two credits: one recording none of its optional lists, one recording all
/// three.
fn seeded_credits() -> Vec<Credit> {
    let bare = credit(BARE_CREDIT_ID, ACCOUNT_ID);
    let mut listed = credit(LISTED_CREDIT_ID, ACCOUNT_ID);
    listed.applicable_product_names = vec![
        "AmazonEC2".to_string(),
        "AmazonS3".to_string(),
        "AWSLambda".to_string(),
    ];
    listed.shareable_accounts = vec![
        INVESTMENT_ACCOUNT.to_string(),
        SECOND_INVESTMENT_ACCOUNT.to_string(),
    ];
    // A `PurchaseType` is free text of 1-64 characters, not a modelled enum
    // (`smithy_query(query="shape", shape="PurchaseTypeApplications")`).
    listed.purchase_type_applications = vec!["All Upfront Reserved Instances".to_string()];
    vec![bare, listed]
}

/// Put every record the table reads in state, asserting the store took each.
fn seed_everything(engine: &Arc<engine::InMemoryEngine>) {
    seed_credits(engine, seeded_credits());

    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    for contract in [
        recorded_contract(BARE_CONTRACT_ID, &[]),
        recorded_contract(
            RESTRICTED_CONTRACT_ID,
            &[CONTRACT_RESTRICTION_ATTESTATION_SELF_SERVICE_BLOCKED],
        ),
    ] {
        let arn = contract.arn.clone();
        assert!(
            state.record_private_pricing_contract(contract),
            "the store must take the contract {arn:?}"
        );
    }
    assert!(
        state.record_contractual_investment_summary(ContractualInvestmentSummary {
            contract_arn: contract_arn(BARE_CONTRACT_ID),
            investment_summary_id: SUMMARY_ID.to_string(),
            investment_name: "2026 optional-list outcomes".to_string(),
            investment_type: INVESTMENT_TYPE_OUTCOME_BASED.to_string(),
            max_allowed_disbursement: None,
            investments: vec![
                outcome_investment(BARE_INVESTMENT_ID, Vec::new(), Vec::new()),
                outcome_investment(
                    RECORDED_INVESTMENT_ID,
                    vec![250_000, 500_000],
                    vec![
                        multiplier("hours", MultiplierKind::CurrencyAmountPerUnit, 1_500),
                        multiplier("spend", MultiplierKind::Percentage, 1_000),
                    ],
                ),
            ],
        }),
        "the store must take the investment summary {SUMMARY_ID:?}"
    );
    for attestation in [
        recorded_attestation(
            BARE_ATTESTATION_ID,
            ATTESTATION_STATUS_PENDING_REVIEW,
            &[(INVESTMENT_ACCOUNT, 100_000)],
            &[],
        ),
        recorded_attestation(
            REJECTED_ATTESTATION_ID,
            ATTESTATION_STATUS_REJECTED,
            &[
                (INVESTMENT_ACCOUNT, 100_000),
                (SECOND_INVESTMENT_ACCOUNT, 25_000),
            ],
            &[
                "the outcome evidence was incomplete",
                "the attested quantity could not be verified",
            ],
        ),
    ] {
        let id = attestation.attestation_id.clone();
        assert!(
            state.record_investment_attestation(attestation),
            "the store must take the attestation {id:?}"
        );
    }
}

/// The entry of `list` whose `key` member carries `value`, or `Value::Null`.
fn entry_of(list: &Value, key: &str, value: &str) -> Value {
    list.as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry[key].as_str() == Some(value))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `outcomeBasedInvestment` member of the reported investment `id`, or
/// `Value::Null`.
fn outcome_of(body: &Value, id: &str) -> Value {
    body["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["outcomeBasedInvestment"]["investmentId"].as_str() == Some(id))
        })
        .map(|item| item["outcomeBasedInvestment"].clone())
        .unwrap_or(Value::Null)
}

/// One row: a record read back through the operation that projects it, and the
/// entries the store holds in one of its optional list members.
struct Row {
    /// What the case is called in an assertion message.
    case: &'static str,
    /// The operation the record is read back through.
    operation: &'static str,
    /// Its request body.
    request: fn() -> Value,
    /// Where the projected record sits in the answer.
    projection: fn(&Value) -> Value,
    /// The optional modelled list member.
    member: &'static str,
    /// The entries the store holds in it. An EMPTY array is a record with
    /// nothing recorded there, whose member the answer must leave out.
    entries: fn() -> Value,
}

/// The multipliers the recorded investment's terms work out to on the wire.
fn recorded_multipliers() -> Value {
    json!([
        {
            "investmentAttestationInputUnit": "hours",
            "value": "15.00",
            "multiplierType": "CURRENCY_AMOUNT",
        },
        {
            "investmentAttestationInputUnit": "spend",
            "value": "10.00",
            "multiplierType": "PERCENTAGE",
        },
    ])
}

/// The table: every member of this crate that projects a stored list onto an
/// optional modelled one, with and without entries recorded.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a credit recording no applicable product",
            operation: "GetCredits",
            request: || credits_request(ACCOUNT_ID, LOOKBACK_DAYS),
            projection: |body| entry_of(&body["credits"], "creditId", BARE_CREDIT_ID),
            member: "applicableProductNames",
            entries: || json!([]),
        },
        Row {
            case: "a credit recording no shareable account",
            operation: "GetCredits",
            request: || credits_request(ACCOUNT_ID, LOOKBACK_DAYS),
            projection: |body| entry_of(&body["credits"], "creditId", BARE_CREDIT_ID),
            member: "shareableAccounts",
            entries: || json!([]),
        },
        Row {
            case: "a credit recording no purchase type",
            operation: "GetCredits",
            request: || credits_request(ACCOUNT_ID, LOOKBACK_DAYS),
            projection: |body| entry_of(&body["credits"], "creditId", BARE_CREDIT_ID),
            member: "purchaseTypeApplications",
            entries: || json!([]),
        },
        Row {
            case: "a credit recording three applicable products",
            operation: "GetCredits",
            request: || credits_request(ACCOUNT_ID, LOOKBACK_DAYS),
            projection: |body| entry_of(&body["credits"], "creditId", LISTED_CREDIT_ID),
            member: "applicableProductNames",
            entries: || json!(["AmazonEC2", "AmazonS3", "AWSLambda"]),
        },
        Row {
            case: "a credit recording two shareable accounts",
            operation: "GetCredits",
            request: || credits_request(ACCOUNT_ID, LOOKBACK_DAYS),
            projection: |body| entry_of(&body["credits"], "creditId", LISTED_CREDIT_ID),
            member: "shareableAccounts",
            entries: || json!([INVESTMENT_ACCOUNT, SECOND_INVESTMENT_ACCOUNT]),
        },
        Row {
            case: "a credit recording one purchase type",
            operation: "GetCredits",
            request: || credits_request(ACCOUNT_ID, LOOKBACK_DAYS),
            projection: |body| entry_of(&body["credits"], "creditId", LISTED_CREDIT_ID),
            member: "purchaseTypeApplications",
            entries: || json!(["All Upfront Reserved Instances"]),
        },
        Row {
            case: "a contract recording no restriction",
            operation: "GetContractInformation",
            request: || json!({ "contractArn": contract_arn(BARE_CONTRACT_ID) }),
            projection: |body| body["contract"]["privatePricingAddendum"].clone(),
            member: "contractRestrictions",
            entries: || json!([]),
        },
        Row {
            case: "a contract recording one restriction",
            operation: "GetContractInformation",
            request: || json!({ "contractArn": contract_arn(RESTRICTED_CONTRACT_ID) }),
            projection: |body| body["contract"]["privatePricingAddendum"].clone(),
            member: "contractRestrictions",
            entries: || json!([CONTRACT_RESTRICTION_ATTESTATION_SELF_SERVICE_BLOCKED]),
        },
        Row {
            case: "an investment capping nothing",
            operation: "ListContractualInvestments",
            request: || {
                json!({
                    "contractArn": contract_arn(BARE_CONTRACT_ID),
                    "investmentSummaryId": SUMMARY_ID,
                })
            },
            projection: |body| outcome_of(body, BARE_INVESTMENT_ID),
            member: "investmentRestrictions",
            entries: || json!([]),
        },
        Row {
            case: "an investment multiplying nothing",
            operation: "ListContractualInvestments",
            request: || {
                json!({
                    "contractArn": contract_arn(BARE_CONTRACT_ID),
                    "investmentSummaryId": SUMMARY_ID,
                })
            },
            projection: |body| outcome_of(body, BARE_INVESTMENT_ID),
            member: "investmentMultipliers",
            entries: || json!([]),
        },
        Row {
            case: "an investment recording two caps",
            operation: "ListContractualInvestments",
            request: || {
                json!({
                    "contractArn": contract_arn(BARE_CONTRACT_ID),
                    "investmentSummaryId": SUMMARY_ID,
                })
            },
            projection: |body| outcome_of(body, RECORDED_INVESTMENT_ID),
            member: "investmentRestrictions",
            entries: || {
                json!([
                    { "amount": { "currencyCode": "USD", "currencyAmount": "2500.00" } },
                    { "amount": { "currencyCode": "USD", "currencyAmount": "5000.00" } },
                ])
            },
        },
        Row {
            case: "an investment recording two multipliers",
            operation: "ListContractualInvestments",
            request: || {
                json!({
                    "contractArn": contract_arn(BARE_CONTRACT_ID),
                    "investmentSummaryId": SUMMARY_ID,
                })
            },
            projection: |body| outcome_of(body, RECORDED_INVESTMENT_ID),
            member: "investmentMultipliers",
            entries: recorded_multipliers,
        },
        Row {
            case: "an attestation nothing has rejected",
            operation: "ListContractualInvestmentAttestations",
            request: || json!({ "contractArn": contract_arn(BARE_CONTRACT_ID) }),
            projection: |body| entry_of(&body["items"], "attestationId", BARE_ATTESTATION_ID),
            member: "rejectionReasons",
            entries: || json!([]),
        },
        Row {
            case: "an attestation rejected with two reasons",
            operation: "ListContractualInvestmentAttestations",
            request: || json!({ "contractArn": contract_arn(BARE_CONTRACT_ID) }),
            projection: |body| entry_of(&body["items"], "attestationId", REJECTED_ATTESTATION_ID),
            member: "rejectionReasons",
            entries: || {
                json!([
                    "the outcome evidence was incomplete",
                    "the attested quantity could not be verified",
                ])
            },
        },
        Row {
            case: "an attestation distributing its value to one account",
            operation: "ListContractualInvestmentAttestations",
            request: || json!({ "contractArn": contract_arn(BARE_CONTRACT_ID) }),
            projection: |body| entry_of(&body["items"], "attestationId", BARE_ATTESTATION_ID),
            member: "investmentDistributions",
            entries: || {
                json!([
                    {
                        "accountId": INVESTMENT_ACCOUNT,
                        "investmentAmount": { "currencyCode": "USD", "currencyAmount": "1000.00" },
                    },
                ])
            },
        },
        Row {
            case: "an attestation distributing its value to two accounts",
            operation: "ListContractualInvestmentAttestations",
            request: || json!({ "contractArn": contract_arn(BARE_CONTRACT_ID) }),
            projection: |body| entry_of(&body["items"], "attestationId", REJECTED_ATTESTATION_ID),
            member: "investmentDistributions",
            entries: || {
                json!([
                    {
                        "accountId": INVESTMENT_ACCOUNT,
                        "investmentAmount": { "currencyCode": "USD", "currencyAmount": "1000.00" },
                    },
                    {
                        "accountId": SECOND_INVESTMENT_ACCOUNT,
                        "investmentAmount": { "currencyCode": "USD", "currencyAmount": "250.00" },
                    },
                ])
            },
        },
    ]
}

#[tokio::test]
async fn an_empty_stored_list_is_an_absent_member_in_every_read_that_projects_one() {
    let (router, engine) = standalone_emulator_with_engine();
    seed_everything(&engine);

    for row in rows() {
        let case = row.case;
        let request = (row.request)();
        let (status, body) = call(&router, row.operation, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to answer 200 for {request}, got {status} {body}",
            row.operation
        );

        let projected = (row.projection)(&body);
        assert!(
            projected.is_object(),
            "case {case:?}: expected {} to report the seeded record, got {body}",
            row.operation
        );

        let entries = (row.entries)();
        let expected = entries
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the row's entries are a list"));
        if expected.is_empty() {
            assert!(
                projected.get(row.member).is_none_or(Value::is_null),
                "case {case:?}: a record with nothing recorded in {:?} reports no such member, \
                 got {projected}",
                row.member
            );
        } else {
            assert_eq!(
                projected[row.member], entries,
                "case {case:?}: expected {:?} to carry the recorded entries in order, \
                 got {projected}",
                row.member
            );
        }
    }
}
