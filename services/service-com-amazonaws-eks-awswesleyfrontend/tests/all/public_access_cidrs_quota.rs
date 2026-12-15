// SPDX-License-Identifier: CC0-1.0

//! The QUOTA on how many CIDR ranges a cluster's public Kubernetes API server endpoint may
//! be reached from.
//!
//! RULE: Amazon EKS bounds the `publicAccessCidrs` allow-list of ONE cluster at a fixed,
//! non-adjustable quota of 40 ranges, and that bound is judged on the list's SIZE before any
//! of its entries is read — so a request carrying more is refused 400
//! `InvalidParameterException` with the sentence stating the quota, whatever the entries
//! say, and the refused create leaves no cluster behind.
//!
//! Source for the limit: the published Amazon EKS service quota "Public endpoint access CIDR
//! ranges per cluster", read here through
//! [`service_com_amazonaws_eks_awswesleyfrontend::state::MAX_PUBLIC_ACCESS_CIDRS`] so the
//! sentence and the check cannot state different numbers.
//!
//! The rows span what the rule generalises over: the SIZE of the list on each side of the
//! quota (one, one below it, exactly it, one past it, far past it), whether an entry is
//! itself invalid (which the quota outranks), and WHICH call carries the list — the create
//! that sets the allow-list and the update that replaces it.

use std::collections::BTreeSet;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    public_access_cidrs_ceiling_message, MAX_PUBLIC_ACCESS_CIDRS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{describe, describe_when_active, minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// `count` distinct host CIDR blocks, which is what a caller's allow-list is made of.
fn cidrs(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("198.51.{}.{}/32", index / 256, index % 256))
        .collect()
}

/// A `CreateCluster` body whose `resourcesVpcConfig` carries `entries` as its
/// `publicAccessCidrs`.
fn create_request(name: &str, entries: &[String]) -> serde_json::Value {
    let mut body = minimal_request(name);
    body["resourcesVpcConfig"]["publicAccessCidrs"] = serde_json::json!(entries);
    body
}

async fn create(router: &MultiServiceRouter, body: &serde_json::Value) -> Answer {
    call(router, REGION, "POST", "/clusters", &body.to_string()).await
}

async fn update_config(
    router: &MultiServiceRouter,
    name: &str,
    entries: &[String],
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/update-config", encode_label(name)),
        &serde_json::json!({
            "resourcesVpcConfig": { "publicAccessCidrs": entries },
        })
        .to_string(),
    )
    .await
}

/// The allow-list the cluster `name` reports now.
async fn reported_cidrs(router: &MultiServiceRouter, name: &str) -> BTreeSet<String> {
    let described = describe(router, name).await;
    described.cluster()["resourcesVpcConfig"]["publicAccessCidrs"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// RULE: a list longer than the quota is refused, and one inside it is accepted — on the
// create, with the quota's own sentence and no cluster left behind.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_public_access_allow_list_is_bounded_by_the_published_quota() {
    let router = emulator();

    // (case, how many entries, whether the create must be served)
    let rows: [(&str, usize, bool); 5] = [
        ("one entry", 1, true),
        ("one entry below the quota", MAX_PUBLIC_ACCESS_CIDRS - 1, true),
        ("exactly the quota", MAX_PUBLIC_ACCESS_CIDRS, true),
        ("one entry past the quota", MAX_PUBLIC_ACCESS_CIDRS + 1, false),
        ("far past the quota", MAX_PUBLIC_ACCESS_CIDRS * 3, false),
    ];

    for (index, (case, count, served)) in rows.into_iter().enumerate() {
        let name = format!("cidr-quota-{index}");
        let entries = cidrs(count);
        let answer = create(&router, &create_request(&name, &entries)).await;
        if served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a list inside the quota must be served, got {answer:?}"
            );
            assert_eq!(
                reported_cidrs(&router, &name).await,
                entries.iter().cloned().collect::<BTreeSet<String>>(),
                "case {case:?}: the cluster must report the allow-list it was created with"
            );
            continue;
        }
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a list past the quota must be refused, got {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "InvalidParameterException",
            "case {case:?}: expected the parameter error class, got {answer:?}"
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some(public_access_cidrs_ceiling_message(MAX_PUBLIC_ACCESS_CIDRS).as_str()),
            "case {case:?}: expected the quota sentence, got {:?}",
            answer.body["message"]
        );
        // The refused create left nothing: the name it asked for resolves to no cluster.
        let described = describe(&router, &name).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused create must leave no cluster behind, got {described:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the SIZE is judged before the entries, so a list that is both too long and carries
// a value that is not a CIDR block is refused for its length.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_quota_is_judged_before_the_entries_are_read() {
    let router = emulator();
    let mut entries = cidrs(MAX_PUBLIC_ACCESS_CIDRS + 1);
    entries[0] = "definitely-not-a-cidr".to_string();

    let answer = create(&router, &create_request("cidr-quota-and-entry", &entries)).await;
    assert_eq!(
        answer.status, 400,
        "case \"over the quota with an entry that is not a CIDR block\": expected HTTP 400, \
         got {answer:?}"
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(public_access_cidrs_ceiling_message(MAX_PUBLIC_ACCESS_CIDRS).as_str()),
        "case \"over the quota with an entry that is not a CIDR block\": expected the quota \
         sentence rather than the per-entry one, got {:?}",
        answer.body["message"]
    );

    // And the control: INSIDE the quota, the entry is what is reported.
    let mut entries = cidrs(MAX_PUBLIC_ACCESS_CIDRS);
    entries[0] = "definitely-not-a-cidr".to_string();
    let answer = create(&router, &create_request("cidr-entry-only", &entries)).await;
    assert_eq!(
        answer.status, 400,
        "case \"inside the quota with an entry that is not a CIDR block\": expected HTTP \
         400, got {answer:?}"
    );
    let message = answer.body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("definitely-not-a-cidr"),
        "case \"inside the quota with an entry that is not a CIDR block\": expected the \
         per-entry sentence naming the value, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: the same quota bounds the allow-list the UPDATE puts in force, and a refused
// update leaves the cluster's own allow-list as it was.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_quota_bounds_the_allow_list_an_update_puts_in_force() {
    let router = emulator();
    let name = "cidr-quota-update";
    let created = cidrs(2);
    let answer = create(&router, &create_request(name, &created)).await;
    assert_eq!(
        answer.status, 200,
        "setup: creating {name:?} must succeed, got {answer:?}"
    );
    let active = describe_when_active(&router, name).await;
    assert_eq!(
        active.cluster()["status"],
        serde_json::json!("ACTIVE"),
        "setup: {name:?} must become ACTIVE, got {active:?}"
    );

    let refused = update_config(&router, name, &cidrs(MAX_PUBLIC_ACCESS_CIDRS + 1)).await;
    assert_eq!(
        refused.status, 400,
        "case \"an update past the quota\": expected HTTP 400, got {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "InvalidParameterException",
        "case \"an update past the quota\": expected the parameter error class, got \
         {refused:?}"
    );
    assert_eq!(
        refused.body["message"].as_str(),
        Some(public_access_cidrs_ceiling_message(MAX_PUBLIC_ACCESS_CIDRS).as_str()),
        "case \"an update past the quota\": expected the quota sentence, got {:?}",
        refused.body["message"]
    );
    assert_eq!(
        reported_cidrs(&router, name).await,
        created.iter().cloned().collect::<BTreeSet<String>>(),
        "case \"an update past the quota\": the refused update must leave the allow-list as \
         it was"
    );

    // And the control: an update AT the quota is accepted.
    let accepted = update_config(&router, name, &cidrs(MAX_PUBLIC_ACCESS_CIDRS)).await;
    assert_eq!(
        accepted.status, 200,
        "case \"an update at the quota\": expected the update to be accepted, got \
         {accepted:?}"
    );
}
