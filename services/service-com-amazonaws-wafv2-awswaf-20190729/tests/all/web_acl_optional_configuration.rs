// SPDX-License-Identifier: CC0-1.0

//! What a save WRITES for an optional web ACL configuration the request does not state,
//! end to end over the wire.
//!
//! The rule asserted here: `CreateWebACL` and `UpdateWebACL` replace the web ACL's
//! configuration wholesale — "this operation completely replaces the mutable
//! specifications that you already have for the web ACL with the ones that you provide to
//! this call" (`UpdateWebACL`'s own doc) — so an OPTIONAL member the request omits leaves
//! the web ACL with no such configuration at all, and a read afterwards does not report
//! that member. Where the model documents what WAF does for an omitted configuration
//! (security analytics is "disabled by default when you omit this configuration" for a
//! regional web ACL), that default governs what the service DOES and is not a value the
//! save writes onto the resource.
//!
//! The table spans the optional configurations a web ACL carries, each a different shape
//! of value: a configuration object with an enum member, a list of protections, an
//! immunity time, a per-resource-type body limit and a list of names. Every row is driven
//! three ways — stated at create, omitted on update, and stated again on update — so the
//! member is shown to be written, cleared and written again rather than merely missing.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{visibility, Waf};

/// The namespace these web ACLs live in.
const SCOPE: &str = "REGIONAL";

/// One optional configuration of a web ACL, and a value a save may state for it.
struct Case {
    /// The member, as the API spells it.
    member: &'static str,
    /// A value a save may state for it.
    stated: fn() -> Value,
}

/// The optional configurations under test, each with a value the API takes for it.
///
/// Source: the input members `smithy_query(query="operation",operation="UpdateWebACL")`
/// lists as optional structures and lists — the ones a caller configures, as opposed to
/// the members WAF derives server-side (`Capacity`, `LabelNamespace`).
const CASES: &[Case] = &[
    Case {
        member: "AnalyticsConfig",
        stated: || json!({ "Mode": "CROSS_REGION" }),
    },
    Case {
        member: "DataProtectionConfig",
        stated: || {
            json!({
                "DataProtections": [{
                    "Field": { "FieldType": "SINGLE_HEADER", "FieldKeys": ["authorization"] },
                    "Action": "SUBSTITUTION",
                    // `DataProtection`'s two exceptions declare `Default: FALSE`, so a
                    // save that states neither stores them as the default and a read
                    // reports them.
                    "ExcludeRuleMatchDetails": false,
                    "ExcludeRateBasedDetails": false,
                }],
            })
        },
    },
    Case {
        member: "CaptchaConfig",
        stated: || json!({ "ImmunityTimeProperty": { "ImmunityTime": 300 } }),
    },
    Case {
        member: "ChallengeConfig",
        stated: || json!({ "ImmunityTimeProperty": { "ImmunityTime": 400 } }),
    },
    Case {
        member: "AssociationConfig",
        stated: || {
            json!({
                "RequestBody": {
                    "API_GATEWAY": { "DefaultSizeInspectionLimit": "KB_16" },
                },
            })
        },
    },
    Case {
        member: "TokenDomains",
        stated: || json!(["example.com"]),
    },
];

/// The body of a save that states `extra` on top of the members every web ACL carries.
fn save(name: &str, extra: &[(&str, Value)]) -> Value {
    let mut body = json!({
        "Name": name,
        "Scope": SCOPE,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [],
    });
    for (member, value) in extra {
        body[*member] = value.clone();
    }
    body
}

/// The stored web ACL, and the lock token a next update has to present.
async fn read_back(waf: &Waf, scope: &str, arn: &str) -> (Value, String) {
    let read = waf
        .ok("GetWebACL", json!({ "Scope": scope, "ARN": arn })).await;
    let token = read["LockToken"]
        .as_str()
        .unwrap_or_else(|| panic!("GetWebACL must answer a LockToken, got {read}"))
        .to_string();
    (read["WebACL"].clone(), token)
}

/// An optional configuration is stored when a save states it, is GONE from the stored web
/// ACL after a save that omits it, and comes back when a later save states it again.
#[tokio::test]
async fn a_save_that_omits_an_optional_configuration_clears_it() {
    let waf = Waf::new();
    for (row, case) in CASES.iter().enumerate() {
        let name = format!("optional-{row}");
        let member = case.member;
        let stated = (case.stated)();

        // Created WITH the configuration: a read reports exactly what the save stated.
        let created = waf
            .ok("CreateWebACL", save(&name, &[(member, stated.clone())]))
            .await;
        let arn = created["Summary"]["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("case {member:?}: CreateWebACL must answer Summary.ARN"))
            .to_string();
        let (web_acl, lock_token) = read_back(&waf, SCOPE, &arn).await;
        assert_eq!(
            web_acl[member], stated,
            "case {member:?} stated at create: expected {stated}, got {}",
            web_acl[member]
        );
        let id = web_acl["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {member:?}: the stored web ACL must carry an Id"))
            .to_string();

        // Updated WITHOUT it: the update replaces the configuration wholesale, so the
        // member is gone rather than kept or defaulted.
        let mut update = save(&name, &[]);
        update["Id"] = json!(id);
        update["LockToken"] = json!(lock_token);
        waf.ok("UpdateWebACL", update.clone()).await;
        let (cleared, next_token) = read_back(&waf, SCOPE, &arn).await;
        assert_eq!(
            cleared[member],
            Value::Null,
            "case {member:?} omitted on update: expected no member at all, got {cleared}"
        );

        // And stated again: the clearing is the save's doing and not a one-way door.
        update["LockToken"] = json!(next_token);
        update[member] = stated.clone();
        waf.ok("UpdateWebACL", update).await;
        let (restated, _) = read_back(&waf, SCOPE, &arn).await;
        assert_eq!(
            restated[member], stated,
            "case {member:?} stated again on update: expected {stated}, got {}",
            restated[member]
        );
    }
}

/// The table above spans more than one shape of value, so no row's outcome can come from
/// one member's handling alone.
#[test]
fn the_table_spans_the_optional_configurations() {
    assert!(
        CASES.len() >= 5
            && CASES.iter().any(|case| case.member == "AnalyticsConfig")
            && CASES.iter().any(|case| (case.stated)().is_array()),
        "the table must span several optional configurations, including a list-valued \
         one, got {} row(s)",
        CASES.len()
    );
}
