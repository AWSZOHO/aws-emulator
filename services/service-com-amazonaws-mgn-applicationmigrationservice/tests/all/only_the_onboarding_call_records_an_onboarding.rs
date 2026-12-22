// SPDX-License-Identifier: CC0-1.0

//! WHAT WRITES the account-initialization record this service's gate reads, end to end over
//! HTTP.
//!
//! THE RULE UNDER TEST: an account this service holds no onboarding of is initialized only once
//! `InitializeService` — the sole onboarding operation
//! (`smithy_query(query="operation",operation="InitializeService")`: no input or output
//! members, `http` code 204) — has concluded for it. Nothing ELSE records an onboarding: not
//! an operation this service serves without the gate, not one the gate refuses, and not one the
//! front end refuses on a member value. So on a store holding no onboarding of the account the
//! requests act on, every operation whose model declares `UninitializedAccountException`
//! answers HTTP 400 with that shape and the fixed sentence `Account not initialized` however
//! many other calls were made first, and the onboarding call is what turns the same request
//! into the operation's own answer.
//!
//! A store that has merely come up holds the onboarding of the account this emulator presents
//! credentials for — that account's onboarding happened before any call a client makes, which
//! is `served_account_is_onboarded_without_a_call.rs` — so every row here starts by
//! WITHDRAWING that record (`Mgn::withdraw_initialization`, the one seam this target uses for
//! it), which is what puts the account in the position this rule is about.
//!
//! The rows differ along what the rule generalises over: WHICH call is made ahead of the probe
//! (an un-gated operation this service serves, a gated create, a gated listing, a gated read
//! carrying filters, a gated update and a gated delete naming a well-formed id nothing holds,
//! and a create the front end refuses on a member outside its modelled pattern) and therefore
//! WHICH answer that call gets — a 200, the account refusal or the value refusal. None of them
//! may leave the account onboarded.
//!
//! What this suite adds to its siblings: they read what the gate ANSWERS before and after an
//! onboarding (`account_gate_needs_onboarding.rs`,
//! `onboarding_is_recorded_not_assumed.rs`); this one reads the RECORD itself out of the
//! store after each kind of call, so a gate opened by any call but the onboarding one — or by
//! a store's own contents — is caught where it happens rather than only where it shows.
//!
//! Every call goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`,
//! the account constants) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};

/// The modelled refusal of an account this service holds no onboarding of, the status the
/// model states for it (`smithy_query(query="operation",operation="ListApplications")`:
/// `UninitializedAccountException`, `httpError` 400) and the one sentence it carries, which is
/// wholly fixed text.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The code this service's REST front end refuses a body failing the model's member value
/// constraints with, and the status it answers (`tests/all/request_body_validation.rs` states
/// that rule over its own rows).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The un-gated control: `ListNetworkMigrationDefinitions` models `AccessDeniedException`
/// (403) and nothing else
/// (`smithy_query(query="operation",operation="ListNetworkMigrationDefinitions")`), so this
/// service serves it whether or not the account has been onboarded — and its modelled HTTP
/// binding is a POST to this path rather than to `/<Operation>`.
const UNGATED_PATH: &str = "/network-migration/ListNetworkMigrationDefinitions";

/// The probe every row ends on: a gated listing of the account the request is signed for,
/// refused while no onboarding is recorded and answered with its items list once one is.
const PROBE: &str = "ListApplications";

/// What a call made ahead of the probe is answered with — the three kinds of answer the rows
/// span, each of which must leave the onboarding record untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The operation's own answer, for a call the gate does not front.
    Served(u16),
    /// The account refusal, for a call the gate fronts.
    AccountRefusal,
    /// The front end's value refusal, decided ahead of the gate.
    ValueRefusal,
}

/// One call made on a store nothing has onboarded: the case, its modelled HTTP binding, the
/// request, and the answer it owes.
struct Preceding {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    body: Value,
    answer: Answer,
}

/// The calls this suite makes ahead of the probe: one per KIND of answer a call can get on a
/// store nothing has onboarded, across creates, listings, a filtered read, an update and a
/// delete addressing a well-formed id nothing holds, and a create carrying a member outside
/// its modelled pattern.
fn preceding_calls() -> Vec<Preceding> {
    vec![
        Preceding {
            case: "an un-gated listing this service serves",
            method: "POST",
            path: UNGATED_PATH,
            body: json!({}),
            answer: Answer::Served(200),
        },
        Preceding {
            case: "a gated create",
            method: "POST",
            path: "/CreateApplication",
            body: json!({"name": "billing-app", "tags": {"env": "dev"}}),
            answer: Answer::AccountRefusal,
        },
        Preceding {
            case: "a gated create in another resource family",
            method: "POST",
            path: "/CreateWave",
            body: json!({"name": "cutover-wave"}),
            answer: Answer::AccountRefusal,
        },
        Preceding {
            case: "a gated listing",
            method: "POST",
            path: "/ListConnectors",
            body: json!({}),
            answer: Answer::AccountRefusal,
        },
        Preceding {
            case: "a gated read carrying filters",
            method: "POST",
            path: "/DescribeSourceServers",
            body: json!({"filters": {"isArchived": false}}),
            answer: Answer::AccountRefusal,
        },
        Preceding {
            case: "a gated update naming an id nothing holds",
            method: "POST",
            path: "/UpdateApplication",
            body: json!({"applicationID": "app-00000000000000000", "name": "renamed"}),
            answer: Answer::AccountRefusal,
        },
        Preceding {
            case: "a gated delete naming an id nothing holds",
            method: "POST",
            path: "/DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": "lct-00000000000000000"}),
            answer: Answer::AccountRefusal,
        },
        Preceding {
            // `ssmInstanceID` outside its modelled `@pattern`
            // `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`, so the front end refuses the
            // body ahead of the gate.
            case: "a create the front end refuses on a member value",
            method: "POST",
            path: "/CreateConnector",
            body: json!({"name": "migration-connector", "ssmInstanceID": "not-an-instance-id"}),
            answer: Answer::ValueRefusal,
        },
    ]
}

/// Whether this emulator's store holds an onboarding of the account the requests act on — the
/// record itself, read where the gate reads it.
fn onboarding_is_recorded(mgn: &Mgn) -> bool {
    mgn.store().lock().is_initialized(EMULATOR_ACCOUNT)
}

/// RULE: a call of any kind other than the onboarding one records NO onboarding — the store
/// holds none afterwards and the gated probe behind it is still refused with the modelled
/// shape, the status and the fixed sentence.
#[tokio::test]
async fn no_call_but_the_onboarding_one_records_an_onboarding() {
    for call in preceding_calls() {
        // A fresh emulator per row with the served account's own onboarding withdrawn and
        // NOTHING else called on it: the record the probe reads is the one this row's call did
        // or did not write.
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        assert!(
            !onboarding_is_recorded(&mgn),
            "case {:?}: a store whose onboarding was withdrawn must hold no onboarding",
            call.case
        );

        let (status, error_type, answer) = mgn
            .call_http(call.method, call.path, Some(&call.body))
            .await;
        match call.answer {
            Answer::Served(expected) => assert_eq!(
                status, expected,
                "case {:?}: an un-gated call must be answered {expected}, got {status} with \
                 {answer:?}",
                call.case
            ),
            Answer::AccountRefusal => assert_eq!(
                (status, error_code(&answer)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {:?}: a gated call must be refused about the account, got {status} with \
                 {answer:?}",
                call.case
            ),
            Answer::ValueRefusal => assert_eq!(
                (status, error_code(&answer)),
                (BAD_REQUEST_STATUS, BAD_REQUEST),
                "case {:?}: a malformed member must be the value refusal, got {status} with \
                 {answer:?}",
                call.case
            ),
        }
        let names_a_shape = !matches!(call.answer, Answer::Served(_));
        assert_eq!(
            error_type.is_some(),
            names_a_shape,
            "case {:?}: only a refusal names an error shape in the header, got {error_type:?}",
            call.case
        );

        assert!(
            !onboarding_is_recorded(&mgn),
            "case {:?}: the call must have recorded no onboarding, yet the store holds one",
            call.case
        );
        let (status, probe) = mgn.call(PROBE, &json!({})).await;
        assert_eq!(
            (status, error_code(&probe)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: the probe behind it must still be refused, got {status} with {probe:?}",
            call.case
        );
        assert_eq!(
            probe["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            call.case,
            probe["message"]
        );
    }
}

/// RULE: the onboarding call is what records the onboarding, so the SAME probe that was
/// refused before it is answered by the operation's own contract after it — and the record is
/// the one the gate reads, for the caller's account alone.
#[tokio::test]
async fn the_onboarding_call_is_what_records_it() {
    for call in preceding_calls() {
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let _ = mgn
            .call_http(call.method, call.path, Some(&call.body))
            .await;

        mgn.initialize().await;
        assert!(
            onboarding_is_recorded(&mgn),
            "case {:?}: the onboarding call must record the account's onboarding",
            call.case
        );
        let (status, probe) = mgn.call(PROBE, &json!({})).await;
        assert_eq!(
            (status, probe["items"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {:?}: the probe must be answered its own empty items list once the onboarding \
             is recorded, got {status} with {probe:?}",
            call.case
        );
        assert_eq!(
            mgn.store().lock().initialized_accounts.len(),
            1,
            "case {:?}: the onboarding call records the caller's account and no other, got {} \
             account(s)",
            call.case,
            mgn.store().lock().initialized_accounts.len()
        );
    }
}
