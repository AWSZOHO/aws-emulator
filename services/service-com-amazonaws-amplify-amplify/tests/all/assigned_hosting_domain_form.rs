// SPDX-License-Identifier: CC0-1.0

//! The FORM of the domain an app's hosting is ANNOUNCED under: `App$defaultDomain`, whichever
//! projection reports it and whatever address the create was reached at.
//!
//! RULE: a member that publishes where a resource's data plane is reached carries a host a
//! client of THIS emulator can reach, stated as a bare, port-free HOST — no scheme, no
//! userinfo, no port and no URI path in it. `App$defaultDomain` is "the default domain for the
//! Amplify app" (`smithy_query(query="doc",shape="App",member="defaultDomain")`) and
//! `Branch$displayName` "is used as the default domain prefix"
//! (`(shape="Branch",member="displayName")`), so a client composes
//! `https://<displayName>.<defaultDomain>/` on the member and asks a resolver about the host it
//! composed: a value carrying a port or a path does not come out a host at all once a label is
//! prefixed to it, and a value naming a zone nothing on this machine resolves — AWS's own
//! hosting zone, or one this emulator invented for itself — is one no client here can reach,
//! while the control plane reports a healthy app.
//!
//! So the value is the HOST of the endpoint this emulator answered the create at. It is the
//! APP's record rather than the minting call's: every later read reports the same string,
//! whatever address that read was addressed at. What the host cannot carry — which port this
//! emulator answers on, WHICH app and which of its branches — is carried in the PATH this plane
//! also serves every site under.
//!
//! The rows span the class the rule generalises over:
//!
//! * the endpoint the create was REACHED at — the IPv4 loopback address, the loopback name and a
//!   bracketed IPv6 literal, each on a port of its own, and this service's published host, which
//!   is the caller that resolves AWS's own hostnames and is answered the address this process is
//!   served at instead;
//! * the PROJECTION the value is read from — `CreateApp`'s own answer, `GetApp` read at the
//!   create's endpoint and at another, and `ListApps`;
//! * the app `name` the request carried, which the value follows in no way at all.
//!
//! What the composed host RESOLVES to, and that the site really answers there, is
//! [`crate::announced_hosting_address`]'s; what this suite pins is the FORM of the value the
//! control plane reports and that every projection reports the one value.
//!
//! The harness is [`crate::app_branch_lifecycle`]'s, reused rather than copied.

use serde_json::{json, Value};

use crate::app_branch_lifecycle::{
    announced_domain, list_member, string_member, Emulator, HOSTING_LABEL, REGION,
};

/// The endpoints a row's create is addressed at: every spelling of the emulator's own endpoint a
/// client is configured with, and this service's published host beside them.
fn endpoints() -> Vec<(&'static str, String)> {
    vec![
        (
            "the IPv4 loopback address with a port",
            "127.0.0.1:44285".to_string(),
        ),
        (
            "the loopback name with another port",
            "localhost:9297".to_string(),
        ),
        ("a bracketed IPv6 loopback", "[::1]:38199".to_string()),
        (
            "this service's published host",
            format!("amplify.{REGION}.amazonaws.com"),
        ),
    ]
}

/// The app names a row creates under: a plain one, one carrying digits, hyphens and mixed case,
/// and the ends of the member's own `length 1..255`
/// (`smithy_query(query="shape",shape="CreateAppRequest")`).
fn names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "announced-domain-plain".to_string()),
        (
            "a name carrying digits, hyphens and mixed case",
            "Announced-Domain-2nd-9".to_string(),
        ),
        ("the shortest name a request may send", "a".to_string()),
        ("the longest name a request may send", "n".repeat(255)),
    ]
}

/// Assert `reported` is a bare, port-free host — the name a client prefixes a branch's label to
/// — and names no zone this emulator does not serve.
fn assert_is_a_bare_reachable_authority(case: &str, reported: &str, app_id: &str) {
    assert!(
        !reported.is_empty(),
        "case {case}: every app announces a domain, got {reported:?}"
    );
    for carried in ["://", "/", "?", "#", " ", "@"] {
        assert!(
            !reported.contains(carried),
            "case {case}: a host a branch's label is prefixed to carries no {carried:?}, got \
             {reported:?}"
        );
    }
    // Port-free: the colons of a bracketed IPv6 literal are the address's own, and a port would
    // follow the bracket that closes it.
    let after_the_host = match reported.find(']') {
        Some(end) => &reported[end + 1..],
        None => reported,
    };
    assert!(
        !after_the_host.contains(':'),
        "case {case}: a host a branch's label is prefixed to carries no port, got {reported:?}"
    );
    // Not a name in the zone AWS publishes its own hosting under, and not one this emulator
    // invented for itself beneath its hosting label either: neither resolves to this process.
    assert!(
        !reported.contains(&format!("{app_id}.{HOSTING_LABEL}")),
        "case {case}: expected an address this emulator answers on rather than a name under its \
         own hosting label, got {reported:?}"
    );
    assert!(
        !reported.to_ascii_lowercase().ends_with(".amazonaws.com"),
        "case {case}: expected an address this emulator answers on rather than one of AWS's own \
         hosts, got {reported:?}"
    );
}

/// Every `CreateApp` announces the app's hosting at a bare, port-free host this emulator
/// answers on, whatever address it was reached at and whatever the request carried — and every
/// projection of the app reports that one value.
#[tokio::test]
async fn every_app_announces_its_hosting_at_a_bare_address_this_emulator_answers_on() {
    for (name_case, name) in names() {
        for (endpoint_case, endpoint) in endpoints() {
            let case = format!("{name_case} at {endpoint_case}");
            // One emulator per row: the rows differ in the endpoint the create is reached at.
            let emulator = Emulator::new();
            let created = emulator
                .call_at(&endpoint, "POST", "/apps", Some(&json!({ "name": name })))
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200 from CreateApp, got {created:?}"
            );
            let app = created.member("app");
            let app_id = string_member(&app, "appId");
            let reported = string_member(&app, "defaultDomain");

            assert_is_a_bare_reachable_authority(&case, &reported, &app_id);
            let expected = announced_domain(&endpoint);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the host this emulator answered the create at \
                 ({expected:?}), got {reported:?}"
            );

            // ROUND TRIP: the record's own value, reported by every reader — including one
            // addressed somewhere else, because the value is not a function of the reading
            // request.
            let read = emulator.get_app(&app_id).await;
            assert_eq!(
                string_member(&read.member("app"), "defaultDomain"),
                reported,
                "case {case:?}: expected GetApp to report {reported:?}, got {read:?}"
            );
            let at_the_creates_endpoint = emulator
                .call_at(&endpoint, "GET", &format!("/apps/{app_id}"), None)
                .await;
            assert_eq!(
                string_member(&at_the_creates_endpoint.member("app"), "defaultDomain"),
                reported,
                "case {case:?}: expected a read addressed as the create was to report \
                 {reported:?}, got {at_the_creates_endpoint:?}"
            );
            let listed = emulator.list_apps("").await;
            let found = list_member(&listed.body, "apps")
                .iter()
                .find(|entry| entry.get("appId").and_then(Value::as_str) == Some(app_id.as_str()))
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: ListApps must report the created app"));
            assert_eq!(
                string_member(&found, "defaultDomain"),
                reported,
                "case {case:?}: expected ListApps to report {reported:?}, got {found:?}"
            );
        }
    }
}
