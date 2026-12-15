// SPDX-License-Identifier: CC0-1.0

//! ONE comparison decides whether two host DNS hostnames are the same name, wherever the
//! service asks.
//!
//! The rule under test: a `hostName` is a DNS hostname — "The DNS hostname of the host.
//! DNS hostnames for hosts must be unique across Amazon EVS environments and within VCF"
//! (`smithy_query(query="shape",shape="HostInfoForCreate")`) — and a DNS name is
//! case-insensitive, so two spellings that differ only in ASCII case are one name and two
//! spellings that differ by anything else are two names. The modelled `HostName` pattern
//! `^([a-zA-Z0-9\-]*)$` (`smithy_query(query="shape",shape="HostName")`) admits upper and
//! lower case alike, so the boundary validator passes either spelling and the service is
//! what decides.
//!
//! What this suite adds to its sibling `tests/all/host_name_case.rs`, which owns the
//! behaviour of each site on its own: the two readings `CreateEnvironment` makes of that
//! one rule — an entry against the hosts the service already holds, and an entry against
//! the other entries of the SAME request — answer the same question the same way, because
//! they now ask it in the same place. Each row below is put to BOTH readings and must get
//! the same verdict out of each.
//!
//! What the rule generalises over, and so what the table spans: the case transformation
//! between the two spellings (identical, upper from lower, lower from upper, alternating),
//! the form and length of the name (a plain label, a label carrying digits and hyphens, a
//! single character, a 63-character label), and the contrast rows that differ by more than
//! case and so name two hosts.
//!
//! The refusal SHAPE is asserted with the crate's own
//! [`crate::create_environment_validation::assert_aggregated_refusal`], so this suite states
//! only which member each reading refuses and with which clause.

use serde_json::{json, Value};

use crate::create_environment_validation::{assert_aggregated_refusal, environment_count};
use crate::environment_lifecycle::{
    call, create_settled, emulator, error_type, settle, Emulator, HOST_KEY_PAIR_NAME,
};

/// One row: the case, a name a host carries, a second spelling of a name, and whether the
/// two spellings are ONE DNS hostname.
struct Pair {
    case: &'static str,
    held: String,
    asked: String,
    one_name: bool,
}

/// `name` with its case alternating character by character, so the second spelling is
/// neither the first one nor a uniform transformation of it.
fn alternating_case(name: &str) -> String {
    name.char_indices()
        .map(|(index, character)| {
            if index % 2 == 0 {
                character.to_ascii_uppercase()
            } else {
                character.to_ascii_lowercase()
            }
        })
        .collect()
}

fn pairs() -> Vec<Pair> {
    // The longest a single DNS label can be, to span a length the rule is indifferent to;
    // the modelled `HostName` declares no length bound at all.
    let long_label = "dns".to_string() + &"b".repeat(60);
    vec![
        Pair {
            case: "the identical spelling",
            held: "dns-twin".to_string(),
            asked: "dns-twin".to_string(),
            one_name: true,
        },
        Pair {
            case: "a lower-case name spelled in upper case",
            held: "dns-up".to_string(),
            asked: "DNS-UP".to_string(),
            one_name: true,
        },
        Pair {
            case: "an upper-case name spelled in lower case",
            held: "DNS-DOWN".to_string(),
            asked: "dns-down".to_string(),
            one_name: true,
        },
        Pair {
            case: "a name spelled in alternating case",
            held: "dns-alt".to_string(),
            asked: alternating_case("dns-alt"),
            one_name: true,
        },
        Pair {
            case: "a name carrying digits and hyphens, spelled in upper case",
            held: "dns-09-az-7".to_string(),
            asked: "DNS-09-AZ-7".to_string(),
            one_name: true,
        },
        Pair {
            case: "a single-character name spelled in upper case",
            held: "q".to_string(),
            asked: "Q".to_string(),
            one_name: true,
        },
        Pair {
            case: "a 63-character label spelled in upper case",
            held: long_label.clone(),
            asked: long_label.to_ascii_uppercase(),
            one_name: true,
        },
        // TWO names: the contrast rows, differing by more than case.
        Pair {
            case: "names differing in their last character",
            held: "dns-near-1".to_string(),
            asked: "dns-near-2".to_string(),
            one_name: false,
        },
        Pair {
            case: "a longer name carrying the other as its prefix",
            held: "dns-pre".to_string(),
            asked: "dns-pre-x".to_string(),
            one_name: false,
        },
        Pair {
            case: "a name differing in a digit as well as in case",
            held: "dns-07".to_string(),
            asked: "DNS-08".to_string(),
            one_name: false,
        },
    ]
}

/// One `hosts` entry.
fn host_entry(host_name: &str) -> Value {
    json!({
        "hostName": host_name,
        "keyName": HOST_KEY_PAIR_NAME,
        "instanceType": "i4i.metal",
    })
}

/// Every host name one environment holds, as `ListEnvironmentHosts` reports them.
async fn listed_names(router: &Emulator, case: &str, environment: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListEnvironmentHosts",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentHosts expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    let mut names: Vec<String> = body["environmentHosts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
        .iter()
        .map(|host| {
            host["hostName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed host carries a name: {host}"))
                .to_string()
        })
        .collect();
    names.sort();
    names
}

/// The sentence the refusal gives for `member`, or the empty string.
fn clause_for(body: &Value, member: &str) -> String {
    body["fieldList"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| entry["name"] == json!(member))
        .and_then(|entry| entry["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Put one pair to the reading `CreateEnvironment` makes of its OWN entries: a create
/// whose third `hosts` entry carries the second spelling of a name its first entry already
/// carries. Returns whether the create was refused for naming one host twice.
async fn one_request_names_both(pair: &Pair, index: usize) -> bool {
    let case = pair.case;
    let router = emulator();
    let before = environment_count(&router).await;
    let mut request = router.create_request(Some(&format!("dns-cmp-request-{index}")));
    request["hosts"] = json!([
        host_entry(&pair.held),
        host_entry(&format!("dns-fill-{index}-a")),
        host_entry(&pair.asked),
        host_entry(&format!("dns-fill-{index}-b")),
    ]);

    let (status, body) = call(&router, "CreateEnvironment", &request).await;

    if pair.one_name {
        // The whole refusal shape — HTTP 400, the `ValidationException`, its reason, one
        // `fieldList` entry per failed precondition and the joined top-level message — is
        // the crate's own assertion, so this suite states only WHICH entry is refused.
        assert_aggregated_refusal(case, status, &body, &["hosts[2].hostName"]);
        let clause = clause_for(&body, "hosts[2].hostName");
        assert!(
            clause.contains("is used by another host of this request"),
            "case {case:?}: expected the clause to say another host of this request took \
             the name, got {clause:?}"
        );
        assert_eq!(
            environment_count(&router).await,
            before,
            "case {case:?}: a refused create must persist no environment"
        );
        true
    } else {
        assert_eq!(
            status, 200,
            "case {case:?}: four distinct DNS hostnames must be served, got {status} ({}) \
             {body}",
            error_type(&body)
        );
        let created = body["environment"]["environmentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
            .to_string();
        settle(&router);
        let mut expected = vec![
            pair.held.clone(),
            pair.asked.clone(),
            format!("dns-fill-{index}-a"),
            format!("dns-fill-{index}-b"),
        ];
        expected.sort();
        assert_eq!(
            listed_names(&router, case, &created).await,
            expected,
            "case {case:?}: every entry must be materialised as its own host"
        );
        false
    }
}

/// Put the same pair to the reading made against the hosts the service ALREADY holds: an
/// environment holds a host under the first spelling, and a `CreateEnvironmentHost` names
/// the second. Returns whether that add was refused for naming a host that exists.
async fn a_stored_host_holds_the_name(pair: &Pair) -> bool {
    let case = pair.case;
    let router = emulator();
    let environment = create_settled(&router, Some("dns-cmp-store")).await;

    let (status, body) = call(
        &router,
        "CreateEnvironmentHost",
        &json!({ "environmentId": &environment, "host": host_entry(&pair.held) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: holding the name expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );

    let (status, body) = call(
        &router,
        "CreateEnvironmentHost",
        &json!({ "environmentId": &environment, "host": host_entry(&pair.asked) }),
    )
    .await;

    if pair.one_name {
        assert_aggregated_refusal(case, status, &body, &["host.hostName"]);
        let clause = clause_for(&body, "host.hostName");
        assert!(
            clause.contains("already used"),
            "case {case:?}: expected the clause to say the name is already used, got \
             {clause:?}"
        );
        assert_eq!(
            listed_names(&router, case, &environment).await,
            vec![pair.held.clone()],
            "case {case:?}: one DNS hostname must leave one host record"
        );
        true
    } else {
        assert_eq!(
            status, 200,
            "case {case:?}: another DNS hostname must be served, got {status} ({}) {body}",
            error_type(&body)
        );
        let mut expected = vec![pair.held.clone(), pair.asked.clone()];
        expected.sort();
        assert_eq!(
            listed_names(&router, case, &environment).await,
            expected,
            "case {case:?}: both hosts must be reported"
        );
        false
    }
}

#[tokio::test]
async fn both_host_name_readings_of_a_create_decide_one_dns_name_the_same_way() {
    for (index, pair) in pairs().iter().enumerate() {
        let case = pair.case;
        let within_request = one_request_names_both(pair, index).await;
        let against_the_store = a_stored_host_holds_the_name(pair).await;
        assert_eq!(
            within_request, against_the_store,
            "case {case:?}: the two readings of one DNS hostname must agree \
             (within one request: {within_request}, against the stored hosts: \
             {against_the_store})"
        );
        assert_eq!(
            within_request, pair.one_name,
            "case {case:?}: expected the two spellings to be one DNS hostname: \
             {}, got {within_request}",
            pair.one_name
        );
    }
}
