// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH metadata categories `CompareDomainConfiguration` can read, and
//! for what it reports about one it cannot.
//!
//! Every case drives the real wire path — a signed `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees,
//! not what a handler returns. The harness is this crate's own
//! ([`super::domain_lifecycle`] for the control plane, [`super::domain_replication`] for the
//! call itself and its published category catalogue, and
//! [`super::fgac_internal_user_database`] for a domain with fine-grained access control and
//! its master credential); this suite adds no second copy of any of them.
//!
//! The RULES under test:
//!
//! * the security categories are the configuration of a domain's SECURITY PLUGIN, which
//!   fine-grained access control is what switches on, so a comparison can read them only
//!   where BOTH sides run that plugin — on any other pair those categories report the status
//!   that says the category could not be read (`error`), naming no item and counting nothing,
//!   rather than a comparison of configuration that was never examined;
//! * a category the comparison DID read reports its counts and the names behind them, on the
//!   same pair that cannot read the security ones;
//! * `Truncated` says that `Items` omits differences the answer could not carry, so it is
//!   reported only where that happened and omitted otherwise.
//!
//! The cases span the pairs the first rule generalises over: neither side with the plugin,
//! both sides with it, and each of the two mixed pairs — each read over EVERY category of the
//! supported catalogue rather than over the ones one recorded call named.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator};
use super::domain_replication::{
    compare, given_domain, given_domain_created_with, SUPPORTED_CATEGORIES,
};
use super::domain_rest_data_plane::endpoint_of;
use super::fgac_internal_user_database::{create_body, rest, MASTER, MASTER_PASSWORD};

/// How the categories a domain's security plugin holds are named — the four the catalogue
/// publishes (`security_role_mappings`, `security_internal_users`, `security_roles`,
/// `security_action_groups`) share this prefix, and "the set of categories grows over time".
const SECURITY_PREFIX: &str = "security_";

/// `DiffStatus`'s two values
/// (`smithy_query(query="shape",shape="DiffStatus")`): "`compared` means the result is
/// complete; `error` means the category could not be read".
const COMPARED: &str = "compared";
/// See [`COMPARED`].
const ERROR: &str = "error";

/// The status, the four counts, whether `Items` NAMES anything and whether `Truncated` was
/// reported — one category's result, flattened so a whole answer compares in one assertion.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    status: Option<String>,
    in_sync: Option<i64>,
    source_only: Option<i64>,
    target_only: Option<i64>,
    diverged: Option<i64>,
    /// `None` where no `Items` was reported at all, `Some(true)` where it carries the three
    /// lists of names, and `Some(false)` where it carries none of them.
    items_named: Option<bool>,
    truncated: Option<bool>,
}

/// What a category the comparison READ reports, with the counts a row expects.
fn compared(in_sync: i64, source_only: i64, target_only: i64, diverged: i64) -> Reported {
    Reported {
        status: Some(COMPARED.to_string()),
        in_sync: Some(in_sync),
        source_only: Some(source_only),
        target_only: Some(target_only),
        diverged: Some(diverged),
        items_named: Some(true),
        truncated: None,
    }
}

/// What a category the comparison could NOT read reports: the status that says so, an `Items`
/// container that names nothing, no truncation claim and nothing counted.
fn unread() -> Reported {
    Reported {
        status: Some(ERROR.to_string()),
        in_sync: Some(0),
        source_only: Some(0),
        target_only: Some(0),
        diverged: Some(0),
        items_named: Some(false),
        truncated: None,
    }
}

/// Compare `source` against `target` in every supported category and report what each one
/// answered, keyed by category.
async fn compared_categories(
    emulator: &Emulator,
    case: &str,
    source: &str,
    target: &str,
) -> BTreeMap<String, Reported> {
    let answer = compare(
        emulator,
        json!({
            "SourceDomainArn": source,
            "TargetDomainArn": target,
            "Categories": SUPPORTED_CATEGORIES,
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected CompareDomainConfiguration to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    SUPPORTED_CATEGORIES
        .into_iter()
        .map(|category| {
            let reported = &answer.body["Categories"][category];
            assert!(
                reported.is_object(),
                "case {case}: expected a result for {category}, got {:?}",
                answer.body["Categories"]
            );
            let items = &reported["Items"];
            // Which of the three lists of names `Items` carries: all of them for a category
            // that was read, none for one that was not.
            let items_named = (!items.is_null()).then(|| {
                ["SourceOnly", "TargetOnly", "Diverged"]
                    .into_iter()
                    .all(|list| items[list].is_array())
            });
            (
                category.to_string(),
                Reported {
                    status: reported["Status"].as_str().map(str::to_owned),
                    in_sync: reported["InSync"].as_i64(),
                    source_only: reported["SourceOnly"].as_i64(),
                    target_only: reported["TargetOnly"].as_i64(),
                    diverged: reported["Diverged"].as_i64(),
                    items_named,
                    truncated: reported["Truncated"].as_bool(),
                },
            )
        })
        .collect()
}

/// A domain with fine-grained access control switched on — the configuration that gives it a
/// security plugin to read — settled, so its own security API answers.
async fn given_fgac_domain(emulator: &Emulator, name: &str) -> String {
    let arn = given_domain_created_with(emulator, name, create_body(name)).await;
    settled_domain(emulator, name).await;
    arn
}

/// Write the security role `role` through `domain`'s OWN security API, as its master user —
/// the surface that holds a domain's security configuration.
async fn given_security_role(emulator: &Emulator, domain: &str, role: &str, permission: Value) {
    let host = endpoint_of(emulator, domain);
    let written = rest(
        emulator,
        &host,
        Some((MASTER, MASTER_PASSWORD)),
        "PUT",
        &format!("/_plugins/_security/api/roles/{role}"),
        Some(json!({ "index_permissions": [permission] })),
    )
    .await;
    assert_eq!(
        written.status, 201,
        "case writing role {role} on {domain}: expected 201, got {} with {:?}",
        written.status, written.body
    );
}

/// RULE: a comparison reads the security categories only where BOTH domains run the security
/// plugin fine-grained access control switches on; on every other pair those categories
/// report `error` naming no item and counting nothing, while the categories the cluster itself
/// holds are compared on every pair. `Truncated` is reported on none of them: no answer here
/// omits a difference.
#[tokio::test]
async fn the_security_categories_are_read_only_where_both_domains_run_the_plugin() {
    let emulator = Emulator::new();
    let plain_source = given_domain(&emulator, "plain-source").await;
    let plain_target = given_domain(&emulator, "plain-target").await;
    let secured_source = given_fgac_domain(&emulator, "secured-source").await;
    let secured_target = given_fgac_domain(&emulator, "secured-target").await;

    // (case, source, target, whether the security categories can be read)
    let rows = [
        (
            "neither side runs the security plugin",
            &plain_source,
            &plain_target,
            false,
        ),
        (
            "only the source runs it",
            &secured_source,
            &plain_target,
            false,
        ),
        (
            "only the target runs it",
            &plain_source,
            &secured_target,
            false,
        ),
        (
            "both sides run it",
            &secured_source,
            &secured_target,
            true,
        ),
    ];

    for (case, source, target, readable) in rows {
        let answered = compared_categories(&emulator, case, source, target).await;
        for category in SUPPORTED_CATEGORIES {
            let reported = &answered[category];
            let security = category.starts_with(SECURITY_PREFIX);
            if security && !readable {
                assert_eq!(
                    reported,
                    &unread(),
                    "case {case} ({category}): expected the category to report that it could \
                     not be read, got {reported:?}"
                );
            } else {
                assert_eq!(
                    (reported.status.as_deref(), reported.items_named),
                    (Some(COMPARED), Some(true)),
                    "case {case} ({category}): expected a complete comparison, got {reported:?}"
                );
            }
            assert_eq!(
                reported.truncated, None,
                "case {case} ({category}): expected no Truncated member on an answer that \
                 omits nothing, got {reported:?}"
            );
        }
    }
}

/// RULE: where both domains run the plugin, a security category is COMPARED out of what each
/// side holds — the role one domain's own security API was given counts on that side, and the
/// action groups both publish count in sync — and the same pair's answer still carries no
/// `Truncated`.
#[tokio::test]
async fn a_readable_security_category_counts_what_each_domain_holds() {
    let emulator = Emulator::new();
    let source = "secured-left";
    let target = "secured-right";
    let source_arn = given_fgac_domain(&emulator, source).await;
    let target_arn = given_fgac_domain(&emulator, target).await;

    // One role both domains hold alike, one only the source holds, and one both hold with
    // different content.
    let reader = json!({ "index_patterns": ["catalogue-*"], "allowed_actions": ["read"] });
    let writer = json!({ "index_patterns": ["catalogue-*"], "allowed_actions": ["write"] });
    given_security_role(&emulator, source, "shared-role", reader.clone()).await;
    given_security_role(&emulator, target, "shared-role", reader.clone()).await;
    given_security_role(&emulator, source, "source-only-role", reader.clone()).await;
    given_security_role(&emulator, source, "diverging-role", reader).await;
    given_security_role(&emulator, target, "diverging-role", writer).await;

    let answered =
        compared_categories(&emulator, "two domains behind the plugin", &source_arn, &target_arn)
            .await;

    assert_eq!(
        &answered["security_roles"],
        &compared(1, 1, 0, 1),
        "case the roles each domain holds: expected the shared role in sync, the source's own \
         counted on its side and the diverging one counted as diverged, got {:?}",
        answered["security_roles"]
    );

    // The action groups a domain's security plugin PUBLISHES are the same on every domain of
    // this service, so two domains behind the plugin agree on all of them — and there is at
    // least one to agree on.
    let groups = &answered["security_action_groups"];
    assert_eq!(
        (
            groups.status.as_deref(),
            groups.source_only,
            groups.target_only,
            groups.diverged,
            groups.truncated,
        ),
        (Some(COMPARED), Some(0), Some(0), Some(0), None),
        "case the published action groups: expected them compared and in agreement, got \
         {groups:?}"
    );
    assert!(
        groups.in_sync.unwrap_or_default() > 0,
        "case the published action groups: expected the plugin to publish at least one, got \
         {groups:?}"
    );

    // The names behind the counts: the role only the source holds is named on that side.
    let answer = compare(
        &emulator,
        json!({
            "SourceDomainArn": source_arn,
            "TargetDomainArn": target_arn,
            "Categories": ["security_roles"],
        }),
    )
    .await;
    let items = &answer.body["Categories"]["security_roles"]["Items"];
    let named_on_the_source = vec![json!("source-only-role")];
    assert_eq!(
        items["SourceOnly"].as_array(),
        Some(&named_on_the_source),
        "case the role only the source holds: expected it named on the source side, got {items:?}"
    );
}
