// SPDX-License-Identifier: CC0-1.0

//! The value `DescribeInstancePatches` NAMES a patch's compliance state by, and the value its
//! `State` filter narrows by — one spelling for both, over the whole modelled state class.
//!
//! The model's `PatchComplianceDataState` enum lists the state SYMBOLS (`INSTALLED`,
//! `INSTALLED_OTHER`, …) and pins no spelling for the value itself. The one place the model
//! writes such a value out is the `State` key of this read's own filters, whose sample values
//! are the camel-case spelling of those symbols ("Sample values: `Installed` |
//! `InstalledOther` | `InstalledPendingReboot`",
//! `smithy_query(query="doc",shape="DescribeInstancePatchesRequest",member="Filters")`), so
//! that is the spelling a record carries and the spelling a filter is written in. The two
//! cannot differ: a client drills from the counters of `DescribeInstancePatchStates` into the
//! records behind them by grouping the records by their state and by filtering on it, and both
//! are keyed by that one name.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol").
//!
//! The reports are seeded through the service's own state
//! (`state::ComAmazonawsSsmAmazonssmState::insert_instance_patch_state`, the one store both
//! patch reads project), because patch compliance is gathered ON a node by the patching
//! operation Patch Manager runs there — the same reason the sibling patch-state suites seed
//! that store. Seeding is also what lets ONE case span the whole state class: a scan reaches
//! only the states its baseline and the node's package database produce, while the rule is
//! about every state a record can be in. What a real scan reports is the subject of
//! `all/patch_baseline_runs.rs` and `all/patch_scan_reads_the_node_package_database.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::ops::types::PATCH_COMPLIANCE_DATA_STATE_VALUES;
use service_com_amazonaws_ssm_amazonssm::state::instance_patch_states::{
    InstancePatchStateRecord, OPERATION_SCAN,
};
use service_com_amazonaws_ssm_amazonssm::state::instance_patches as patches;
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request signs for, deliberately not the emulator's default so a read here
/// proves the Region came from the request's SigV4 credential scope.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "AmazonSSM";

/// The node every case reads (an EC2 node id with the 8-character suffix the modelled
/// `InstanceId` pattern admits).
const NODE: &str = "i-00000001";

/// The patch group the seeded report carries.
const GROUP: &str = "production";

/// A baseline id of the documented spelling (`pb-` and 17 hex digits), which is also the floor
/// of the modelled `BaselineId` length of 20..128.
const BASELINE: &str = "pb-0123456789abcdef0";

/// One state of the class: the symbol the model's enum lists for it, the value this service
/// holds for that symbol, the name a read must report it under and a filter must narrow by,
/// the counter of `InstancePatchState` that is the tally of exactly those records, and how
/// many records this suite seeds in it — a different count per state, so a tally that
/// resolved to the wrong state could not pass.
#[derive(Debug, Clone, Copy)]
struct StateCase {
    /// The symbol `PatchComplianceDataState` lists (`PATCH_COMPLIANCE_DATA_STATE_VALUES`),
    /// which is NOT what the value is named by on the wire.
    symbol: &'static str,
    /// The value this service holds for that state.
    held: &'static str,
    /// The name a record carries and a filter narrows by: the camel-case spelling of the
    /// symbol, as the `State` filter's sample values give it.
    named: &'static str,
    /// The counter the summary reports the tally of these records as.
    counter: &'static str,
    /// How many records of this suite's node are in this state.
    records: usize,
}

/// Every state of the class, each with the name it is reported under. The names are the
/// camel-case spelling of the symbols, the three the model writes out verbatim
/// (`Installed`, `InstalledOther`, `InstalledPendingReboot`) among them, and the counters are
/// the members of `InstancePatchState`
/// (`smithy_query(query="shape",shape="InstancePatchState")`).
const STATES: &[StateCase] = &[
    StateCase {
        symbol: "INSTALLED",
        held: patches::STATE_INSTALLED,
        named: "Installed",
        counter: "InstalledCount",
        records: 3,
    },
    StateCase {
        symbol: "INSTALLED_OTHER",
        held: patches::STATE_INSTALLED_OTHER,
        named: "InstalledOther",
        counter: "InstalledOtherCount",
        records: 1,
    },
    StateCase {
        symbol: "INSTALLED_PENDING_REBOOT",
        held: patches::STATE_INSTALLED_PENDING_REBOOT,
        named: "InstalledPendingReboot",
        counter: "InstalledPendingRebootCount",
        records: 2,
    },
    StateCase {
        symbol: "INSTALLED_REJECTED",
        held: patches::STATE_INSTALLED_REJECTED,
        named: "InstalledRejected",
        counter: "InstalledRejectedCount",
        records: 5,
    },
    StateCase {
        symbol: "MISSING",
        held: patches::STATE_MISSING,
        named: "Missing",
        counter: "MissingCount",
        records: 4,
    },
    StateCase {
        symbol: "NOT_APPLICABLE",
        held: patches::STATE_NOT_APPLICABLE,
        named: "NotApplicable",
        counter: "NotApplicableCount",
        records: 7,
    },
    StateCase {
        symbol: "FAILED",
        held: patches::STATE_FAILED,
        named: "Failed",
        counter: "FailedCount",
        records: 6,
    },
    StateCase {
        symbol: "AVAILABLE_SECURITY_UPDATE",
        held: patches::STATE_AVAILABLE_SECURITY_UPDATE,
        named: "AvailableSecurityUpdate",
        counter: "AvailableSecurityUpdateCount",
        records: 8,
    },
];

/// A router with just this service mounted, and the engine it was mounted on — the handle a
/// case seeds a patch report through.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what this suite is about; the router still reads the SigV4
    // credential scope below, which is where the Region a report is read through comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call `operation` signed for [`REGION`], returning `(status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// Every record `DescribeInstancePatches` reports for [`NODE`] under `filters`, following the
/// read's own token so a case compares the WHOLE record set rather than its first page.
async fn records(router: &MultiServiceRouter, case: &str, filters: &Value) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "InstanceId": NODE });
        if !filters.is_null() {
            body["Filters"] = filters.clone();
        }
        if let Some(token) = token.as_deref() {
            body["NextToken"] = json!(token);
        }
        let (status, parsed) = call(router, "DescribeInstancePatches", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to be served, got {status} with {parsed}"
        );
        rows.extend(parsed["Patches"].as_array().cloned().unwrap_or_default());
        match parsed["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return rows,
        }
        assert!(
            rows.len() < 1_000,
            "case {case:?}: the paged read must terminate, got {} records",
            rows.len()
        );
    }
}

/// The one summary `DescribeInstancePatchStates` reports for [`NODE`].
async fn summary(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, parsed) = call(
        router,
        "DescribeInstancePatchStates",
        &json!({ "InstanceIds": [NODE] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the summary to be served, got {status} with {parsed}"
    );
    parsed["InstancePatchStates"]
        .as_array()
        .and_then(|states| states.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: expected a summary for {NODE}, got {parsed}"))
}

/// The state every record of `rows` carries, in the order they were reported.
fn reported_states(rows: &[Value]) -> Vec<String> {
    rows.iter()
        .map(|row| row["State"].as_str().unwrap_or("<unset>").to_string())
        .collect()
}

/// Seed one report for [`NODE`] holding [`StateCase::records`] records in each state of
/// [`STATES`], each naming a patch of its own.
fn seed(engine: &Arc<engine::InMemoryEngine>) {
    let ran = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut rows = Vec::new();
    for case in STATES {
        for index in 0..case.records {
            let patch_id = format!("{}-{index}", case.symbol.to_ascii_lowercase());
            rows.push(patches::PatchComplianceRow {
                title: format!("Update {patch_id}"),
                kb_id: format!("KB{patch_id}"),
                patch_id,
                classification: "SecurityUpdates".to_string(),
                severity: "Critical".to_string(),
                state: case.held.to_string(),
                installed_time: ran,
                compliance_level: Some("CRITICAL".to_string()),
            });
        }
    }
    let report = InstancePatchStateRecord::from_rows(
        NODE,
        GROUP,
        BASELINE,
        OPERATION_SCAN,
        ran,
        ran + Duration::from_secs(97),
        rows,
    );
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_instance_patch_state(REGION, report),
        "a seeded report must carry the node id it is stored under"
    );
}

/// RULE: a record names its compliance state by the camel-case spelling of the modelled state
/// symbol — the spelling the `State` filter's sample values are written in — so the per-state
/// tally of the records reproduces the summary's counter of the same state, and a filter
/// written in that spelling selects exactly those records.
#[tokio::test]
async fn every_state_is_reported_by_the_name_its_filter_narrows_by() {
    let (router, engine) = service();
    seed(&engine);

    let case = "the whole state class";
    let all = records(&router, case, &Value::Null).await;
    let summary = summary(&router, case).await;
    let seeded: usize = STATES.iter().map(|state| state.records).sum();
    assert_eq!(
        all.len(),
        seeded,
        "case {case:?}: expected a record per seeded patch, got {:?}",
        reported_states(&all)
    );

    for state in STATES {
        let named = reported_states(&all)
            .iter()
            .filter(|reported| *reported == state.named)
            .count();
        assert_eq!(
            named,
            state.records,
            "case {:?}: expected {} records named {:?}, got {:?}",
            state.symbol,
            state.records,
            state.named,
            reported_states(&all)
        );
        // The counter of the same state is the tally of exactly those records: the drill from
        // the summary into the records behind it is keyed by that one name.
        assert_eq!(
            summary[state.counter].as_i64(),
            Some(i64::try_from(state.records).unwrap_or(i64::MAX)),
            "case {:?}: expected {} to be the tally of the records named {:?}, got {summary}",
            state.symbol,
            state.counter,
            state.named
        );
        // And the same name, sent back as the value of a `State` filter, selects them.
        let filtered = records(
            &router,
            state.symbol,
            &json!([{ "Key": "State", "Values": [state.named] }]),
        )
        .await;
        assert_eq!(
            reported_states(&filtered),
            vec![state.named.to_string(); state.records],
            "case {:?}: expected a filter on {:?} to select its own records, got {:?}",
            state.symbol,
            state.named,
            reported_states(&filtered)
        );
    }

    // Every record is named under exactly one state of the class, so nothing is reported
    // under a name no filter of this read can be written in.
    let named: Vec<&str> = STATES.iter().map(|state| state.named).collect();
    assert!(
        reported_states(&all)
            .iter()
            .all(|reported| named.contains(&reported.as_str())),
        "case {case:?}: expected every record to be named by one state of the class {named:?}, \
         got {:?}",
        reported_states(&all)
    );
}

/// RULE: the symbol the model's enum lists is NOT a value of this read — a filter written in
/// it names a state no record is in, so it selects nothing rather than the records of the
/// state whose symbol it is.
#[tokio::test]
async fn the_modelled_symbol_is_not_the_name_a_record_is_reported_under() {
    let (router, engine) = service();
    seed(&engine);

    for state in STATES {
        assert_ne!(
            state.symbol, state.named,
            "case {:?}: the symbol and the name it is reported under differ",
            state.symbol
        );
        let selected = records(
            &router,
            state.symbol,
            &json!([{ "Key": "State", "Values": [state.symbol] }]),
        )
        .await;
        assert!(
            selected.is_empty(),
            "case {:?}: expected the symbol spelling to select no record, got {:?}",
            state.symbol,
            reported_states(&selected)
        );
    }
}

/// RULE: the class this suite spans IS the modelled one — every symbol
/// `PatchComplianceDataState` lists has a row above, so no state of the enum is left without a
/// name a read reports it under.
#[test]
fn the_table_spans_every_modelled_state() {
    for symbol in PATCH_COMPLIANCE_DATA_STATE_VALUES {
        assert!(
            STATES.iter().any(|state| state.symbol == *symbol),
            "case {symbol:?}: every modelled state needs a row, held by {:?}",
            STATES.iter().map(|state| state.symbol).collect::<Vec<_>>()
        );
    }
    assert_eq!(
        STATES.len(),
        PATCH_COMPLIANCE_DATA_STATE_VALUES.len(),
        "the table holds one row per modelled state, got {} rows against {} states",
        STATES.len(),
        PATCH_COMPLIANCE_DATA_STATE_VALUES.len()
    );
}
