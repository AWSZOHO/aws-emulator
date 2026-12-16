// SPDX-License-Identifier: CC0-1.0

//! WHERE one investigation's text `Summary` comes from, end to end over the wire (the
//! harness lives in the `detector_lifecycle` suite).
//!
//! The rule under test, asserted over a TABLE of evidence sets rather than over one
//! recorded call: `Summary` carries "a summary of the investigation results as text, up to
//! 262,144 characters … Returned only when the investigation status is `COMPLETED`"
//! (`smithy_query(query="doc",shape="Investigation",member="Summary")`), and the model
//! states nothing about the WORDS of that text — GuardDuty composes them per
//! investigation. What is required of the member is therefore that it be the summary of
//! THIS investigation's own ended pass, computed from what that pass read:
//!
//! 1. computed, not drawn from the clock or from a minted identifier: two investigations
//!    that asked the same thing of the same stored evidence serve the same text, though
//!    they are different investigations created at different instants;
//! 2. a function of the EVIDENCE: passes that analysed different findings do not serve the
//!    same text;
//! 3. independent of the READ: the default read, a `STRING` read and a later repeat of
//!    either serve one text, and reading never changes it;
//! 4. bounded and complete: however much evidence the pass analysed — up to every finding
//!    type this service can sample — the text stays within the modelled 262,144 characters
//!    of `InvestigationSummaryText` and still reports the finding total its structured
//!    projection counts.
//!
//! The rows differ along what the rule generalises over: how much evidence the detector
//! held when the pass ran (none, one finding, three over three resource types, and the
//! whole supported finding-type catalogue).
//!
//! The agreement between the two formats member by member is the
//! `investigation_summary_formats` suite's rule, and what the text STATES is the
//! `investigation_summary_report` suite's; this suite owns where the text comes from.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, investigation_detector, new_router, Router};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::INVESTIGATION_RUNNING;

/// The modelled maximum of `InvestigationSummaryText`, the shape
/// `Investigation$Summary` targets (`len 0..262144`,
/// `smithy_query(shape="InvestigationSummaryText")`).
const SUMMARY_TEXT_MAX: usize = 262_144;

/// How long a poll may wait for the clock to end an analysis before the test gives up.
/// Generous on purpose: the loop ends on the CONDITION it looks for, never on a duration,
/// so a loaded host takes more attempts rather than a different outcome.
const ENDED_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll pauses between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The request every row initiates its investigations with: an account-wide one, so the
/// pass resolves the account as its subject and the rows differ in their EVIDENCE alone.
const PROMPT: &str = "Investigate this account";

/// One row: what it exercises and the sample finding types the detector is given —
/// `None` asking for every type this service supports, which is what
/// `CreateSampleFindings` generates for a request that names none
/// (`smithy_query(query="doc",shape="CreateSampleFindings")`).
struct Row {
    case: &'static str,
    finding_types: Option<&'static [&'static str]>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a detector holding no findings",
            finding_types: Some(&[]),
        },
        Row {
            case: "a detector holding one finding",
            finding_types: Some(&["Recon:EC2/Portscan"]),
        },
        Row {
            case: "a detector holding three findings over three resource types",
            finding_types: Some(&[
                "AttackSequence:IAM/CompromisedCredentials",
                "Policy:S3/BucketAnonymousAccessGranted",
                "Impact:EC2/PortSweep",
            ]),
        },
        Row {
            case: "a detector holding every finding type this service can sample",
            finding_types: None,
        },
    ]
}

/// Give `detector_id` the row's findings: one sample per named type, or one per supported
/// type when the row names none.
async fn create_samples(
    router: &Router,
    detector_id: &str,
    types: Option<&[&str]>,
    case: &str,
) {
    let body = match types {
        Some([]) => return,
        Some(types) => json!({ "findingTypes": types }),
        None => json!({}),
    };
    let (status, body) = call(
        router,
        "POST",
        &format!("/detector/{detector_id}/findings/create"),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: create-sample-findings expected 200, got {status} {body:?}"
    );
}

/// Initiate one investigation with [`PROMPT`] and return its id.
async fn initiate(router: &Router, detector_id: &str, case: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/detector/{detector_id}/investigation"),
        Some(json!({ "triggerPrompt": PROMPT })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: create-investigation expected 200, got {status} {body:?}"
    );
    body["investigationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an investigationId, got {body:?}"))
        .to_string()
}

/// Read one investigation, with `query` appended to the request (the `summaryFormat` the
/// read asks for, or nothing at all).
async fn investigation(
    router: &Router,
    detector_id: &str,
    id: &str,
    query: &str,
    case: &str,
) -> Value {
    let (status, body) = call(
        router,
        "GET",
        &format!("/detector/{detector_id}/investigation/{id}{query}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: get-investigation{query} expected 200, got {status} {body:?}"
    );
    body["investigation"].clone()
}

/// Read the investigation until its pass has ended, or until [`ENDED_DEADLINE`] passes.
async fn ended(router: &Router, detector_id: &str, id: &str, case: &str) -> Value {
    let deadline = std::time::Instant::now() + ENDED_DEADLINE;
    loop {
        let got = investigation(router, detector_id, id, "", case).await;
        if got["status"] != json!(INVESTIGATION_RUNNING) {
            return got;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the analysis never ended within {ENDED_DEADLINE:?}, last read {got}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `count` with the noun that agrees with it — how every count in the text summary is
/// worded.
fn counted(count: i64, singular: &str, plural: &str) -> String {
    match count {
        1 => format!("1 {singular}"),
        count => format!("{count} {plural}"),
    }
}

/// The text summary one ENDED investigation serves, asserted to be the same text whichever
/// way the read asks for it and however often it is read (RULE 3).
async fn served_text(router: &Router, detector_id: &str, id: &str, case: &str) -> String {
    let first = ended(router, detector_id, id, case).await;
    let text = first["summary"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a summary on the ended investigation, got {first}")
        })
        .to_string();
    for query in ["", "?summaryFormat=STRING", ""] {
        let again = investigation(router, detector_id, id, query, case).await;
        assert_eq!(
            again["summary"].as_str(),
            Some(text.as_str()),
            "case {case:?}: a read{query} reports the text the pass produced, got {again}"
        );
    }
    text
}

/// The total number of findings the STRUCTURED projection of the same pass counts, read
/// off whichever analysis that projection carries.
async fn counted_findings(router: &Router, detector_id: &str, id: &str, case: &str) -> i64 {
    let data = investigation(
        router,
        detector_id,
        id,
        "?summaryFormat=STRUCTURED",
        case,
    )
    .await["summaryData"]
        .clone();
    let analysis = match data["accountAnalysis"].is_null() {
        false => data["accountAnalysis"].clone(),
        true => data["organizationAnalysis"].clone(),
    };
    analysis["findingsSummary"]["totalFindings"]
        .as_i64()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the structured summary to count the findings, got {data}")
        })
}

#[tokio::test]
async fn a_summary_is_the_text_of_this_investigations_own_pass() {
    // The text each row's evidence produces, for RULE 2 below.
    let mut per_row: BTreeMap<&'static str, String> = BTreeMap::new();

    for Row {
        case,
        finding_types,
    } in rows()
    {
        // A store per row, so one row's findings cannot explain another's summary.
        let router = new_router();
        let detector_id = investigation_detector(&router).await;
        create_samples(&router, &detector_id, finding_types, case).await;

        // TWO investigations of the same account, asking the same thing of the same
        // stored evidence: different investigations, minted at different instants.
        let mut texts: Vec<String> = Vec::new();
        for round in 0..2 {
            let id = initiate(&router, &detector_id, case).await;
            let text = served_text(&router, &detector_id, &id, case).await;

            // RULE 4: within the modelled bound, and reporting the total its structured
            // projection counts, whatever that total is.
            assert!(
                !text.is_empty() && text.chars().count() <= SUMMARY_TEXT_MAX,
                "case {case:?} (investigation {round}): expected a summary within the modelled \
                 {SUMMARY_TEXT_MAX} characters, got {} characters",
                text.chars().count()
            );
            let total = counted_findings(&router, &detector_id, &id, case).await;
            let reported = match total {
                0 => "no findings".to_string(),
                total => counted(total, "finding", "findings"),
            };
            assert!(
                text.contains(reported.as_str()),
                "case {case:?} (investigation {round}): the summary reports the pass's own \
                 {reported:?}, got {text:?}"
            );
            texts.push(text);
        }

        // RULE 1: the text is a function of the pass — the evidence it read and the
        // request it answers — so the two investigations read alike, though neither the
        // instant they were created at nor the id they were minted with is shared.
        assert_eq!(
            texts[0], texts[1],
            "case {case:?}: two investigations of one request over one set of findings serve one \
             summary, got {:?} and {:?}",
            texts[0], texts[1]
        );
        per_row.insert(case, texts.remove(0));
    }

    // RULE 2: passes that analysed different findings do not serve the same text, so the
    // member reports the evidence rather than a fixed narrative.
    for (case, text) in &per_row {
        for (other_case, other) in &per_row {
            if case == other_case {
                continue;
            }
            assert_ne!(
                text, other,
                "case {case:?}: a summary of this pass cannot repeat the summary of {other_case:?}, \
                 got {text:?}"
            );
        }
    }
}
