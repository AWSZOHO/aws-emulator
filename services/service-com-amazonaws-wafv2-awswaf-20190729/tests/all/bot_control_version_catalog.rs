// SPDX-License-Identifier: CC0-1.0

//! The version catalogue of the Bot Control managed rule group, end to end over the wire.
//!
//! The rule asserted here: `ListAvailableManagedRuleGroupVersions` reports the static
//! versions a vendor PUBLISHES for one of its groups and names "the version that's
//! currently set as the default" among them
//! (`smithy_query(query="operation",operation="ListAvailableManagedRuleGroupVersions")`),
//! and every version it lists can be described —
//! `DescribeManagedRuleGroup$VersionName` is "the version of the rule group. You can only
//! use a version that is not scheduled for expiration" — which reports that group's rules,
//! the labels they add and the capacity it costs to run. A vendor keeps releasing, so the
//! ladder a caller discovers is not frozen at the version that opened a major series: a
//! client that pins "the current static version" has to find one, and a client that reads
//! the catalogue to discover the newest version has to be given it.
//!
//! The rows below are the published surface of the Bot Control group: its version ladder
//! and the two protection levels of its rule list. Source: the WAF Developer Guide's
//! version history and rule list for `AWSManagedRulesBotControlRuleSet` — the group's
//! COMMON protection level (the bot category and bot signal rules) and its TARGETED level,
//! whose rules are named `TGT_…` and whose labels sit under the group's `targeted:`
//! namespace. The rules asserted here are ones no recorded request names, so the
//! catalogue is checked against the publisher rather than against itself.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::Waf;

/// The vendor that publishes the group.
const VENDOR: &str = "AWS";

/// The group under test.
const GROUP: &str = "AWSManagedRulesBotControlRuleSet";

/// The version that opened the group's current major series, which the catalogue has to
/// offer versions PAST: a client pinning a current static version cannot pin one that
/// does not exist.
const SERIES_OPENING_VERSION: &str = "Version_3.0";

/// The namespace every label this group's rules add carries: a vendor publishes its
/// group's labels FULLY QUALIFIED, so a describe reports each one with this prefix and
/// states no separate namespace of its own.
///
/// Source: the guide's label texts for the group
/// (`awswaf:managed:aws:bot-control:bot:category:…`).
const GROUP_LABEL_NAMESPACE: &str = "awswaf:managed:aws:bot-control:";

/// Rules the group publishes at its TARGETED protection level, each with the label its own
/// detection adds, relative to the group's own label namespace.
///
/// Source: the guide's rule list for the group. The fully qualified label is the group's
/// namespace followed by this text, which is what
/// `DescribeManagedRuleGroupResponse$AvailableLabels` reports.
const TARGETED_RULES: &[(&str, &str)] = &[
    (
        "TGT_SignalBrowserInconsistency",
        "targeted:signal:browser_inconsistency",
    ),
    ("TGT_TokenReuseIp", "targeted:signal:token_reuse:ip"),
    (
        "TGT_ML_CoordinatedActivityHigh",
        "targeted:aggregate:coordinated_activity:high",
    ),
];

/// The versions a listing reports, in the order it reports them.
fn listed_versions(response: &Value) -> Vec<String> {
    response["Versions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|version| version["Name"].as_str().map(str::to_string))
        .collect()
}

/// The `(major, minor)` a `Version_<major>.<minor>` name states, for comparing two
/// versions by RELEASE rather than lexically (`Version_10.0` follows `Version_9.0`).
fn version_order(name: &str) -> (u32, u32) {
    let digits = name.trim_start_matches("Version_");
    let (major, minor) = digits.split_once('.').unwrap_or((digits, "0"));
    (
        major.parse::<u32>().unwrap_or_default(),
        minor.parse::<u32>().unwrap_or_default(),
    )
}

/// Every version the group offers, by paging the listing the way a paginator does.
async fn every_offered_version(waf: &Waf, page_size: i32) -> Vec<String> {
    let mut offered: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    // A paginator stops on the page that carries no marker; the bound is the whole
    // catalogue, so a listing that never ends fails the test instead of hanging.
    for _ in 0..64 {
        let mut body = json!({
            "Scope": "REGIONAL",
            "VendorName": VENDOR,
            "Name": GROUP,
            "Limit": page_size,
        });
        if let Some(marker) = marker.as_deref() {
            body["NextMarker"] = json!(marker);
        }
        let page = waf
            .ok("ListAvailableManagedRuleGroupVersions", body)
            .await;
        let names = listed_versions(&page);
        offered.extend(names.iter().cloned());
        match page["NextMarker"].as_str() {
            Some(next) if !names.is_empty() => marker = Some(next.to_string()),
            _ => return offered,
        }
    }
    panic!("the versions listing must terminate, got {offered:?}");
}

/// The catalogue offers a version past the one that opened the group's current series,
/// names a current default among the versions it offers, and offers that default as its
/// newest version — whichever page size a caller walks the ladder with.
#[tokio::test]
async fn the_catalogue_offers_a_version_past_the_series_opening_one() {
    let waf = Waf::new();
    for page_size in [1, 2, 100] {
        let offered = every_offered_version(&waf, page_size).await;
        let newer: Vec<&String> = offered
            .iter()
            .filter(|name| version_order(name) > version_order(SERIES_OPENING_VERSION))
            .collect();
        assert!(
            !newer.is_empty(),
            "case a page size of {page_size}: expected a version past \
             {SERIES_OPENING_VERSION}, got {offered:?}"
        );
        // Every version is listed once, whatever the page size: a marker names the
        // position after the last version of the page it ended.
        let mut unique = offered.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            unique.len(),
            offered.len(),
            "case a page size of {page_size}: expected each version once, got {offered:?}"
        );

        let first_page = waf
            .ok(
                "ListAvailableManagedRuleGroupVersions",
                json!({
                    "Scope": "REGIONAL",
                    "VendorName": VENDOR,
                    "Name": GROUP,
                    "Limit": page_size,
                }),
            )
            .await;
        let current = first_page["CurrentDefaultVersion"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            offered.contains(&current),
            "case a page size of {page_size}: expected the current default version to be \
             one of {offered:?}, got {current:?}"
        );
        let newest = offered
            .iter()
            .max_by_key(|name| version_order(name))
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            current, newest,
            "case a page size of {page_size}: expected the newest offered version to be \
             the default, got {current:?} with {offered:?}"
        );
    }
}

/// Every version the catalogue offers can be described, and the describe reports the
/// group's rules, the labels they add and the capacity it costs.
///
/// The TARGETED protection level is asserted for the versions from
/// [`SERIES_OPENING_VERSION`] on, which are the ones whose protection level this
/// catalogue publishes: it holds ONE rule inventory per group, because the guide
/// publishes a version history per group and no per-version rule list, so the assertion
/// is scoped to the rungs the level belongs to rather than pinning what a describe of an
/// older rung reports.
#[tokio::test]
async fn every_offered_version_describes_the_groups_rules_and_labels() {
    let waf = Waf::new();
    let offered = every_offered_version(&waf, 100).await;
    for version in &offered {
        let described = waf
            .ok(
                "DescribeManagedRuleGroup",
                json!({
                    "Scope": "REGIONAL",
                    "VendorName": VENDOR,
                    "Name": GROUP,
                    "VersionName": version,
                }),
            )
            .await;
        assert_eq!(
            described["VersionName"].as_str(),
            Some(version.as_str()),
            "case {version:?}: expected the describe to report the version asked for, got \
             {described}"
        );
        assert!(
            described["Capacity"].as_i64().unwrap_or_default() > 0,
            "case {version:?}: expected the capacity it costs to run the group, got \
             {described}"
        );
        let rules: Vec<String> = described["Rules"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|rule| rule["Name"].as_str().map(str::to_string))
            .collect();
        let labels: Vec<String> = described["AvailableLabels"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|label| label["Name"].as_str().map(str::to_string))
            .collect();
        assert!(
            !rules.is_empty(),
            "case {version:?}: expected the rules the group runs, got {described}"
        );
        if version_order(version) < version_order(SERIES_OPENING_VERSION) {
            continue;
        }
        for (rule, label) in TARGETED_RULES {
            assert!(
                rules.iter().any(|named| named == rule),
                "case {version:?}: expected the targeted rule {rule:?} among {rules:?}"
            );
            let qualified = format!("{GROUP_LABEL_NAMESPACE}{label}");
            assert!(
                labels.contains(&qualified),
                "case {version:?}: expected the label {qualified:?} among {labels:?}"
            );
        }
    }
    assert!(
        !offered.is_empty(),
        "the group must offer versions to describe"
    );
}
