// SPDX-License-Identifier: CC0-1.0

//! The form and the HOST of the endpoint URLs a web app reports.
//!
//! RULE under test: a web-app endpoint member the model documents as a URL is reported
//! as an ABSOLUTE `https://` URL carrying exactly one scheme, and its HOST is the
//! address this emulator ANSWERED the call on — never a host in a zone AWS serves and
//! never a name this emulator invented — with the web app's own id carried in the PATH,
//! so two web apps still get distinct, stable URLs under that one host. A create that
//! named no custom `AccessEndpoint` reports that same URL for both members.
//!
//! The rows span what the rule generalises over: whether the create names a custom
//! `AccessEndpoint`, which `EndpointType` the endpoint configuration selects, which
//! Region the call is signed for, which endpoint the emulator is served at, which host
//! the caller addressed it at, how many web apps the store holds, and which reader
//! projects the record (`DescribeWebApp`, `ListWebApps`).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{announced_web_app_url, member_of, Emulator, EMULATOR_BASE, REGION, ROLE};

/// The scheme both documented URL members carry.
const SCHEME: &str = "https://";

/// An IAM Identity Center instance ARN satisfying `IdentityCenterInstanceArn`'s
/// modelled pattern `^arn:[\w-]+:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}$`.
const INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-1234567890abcdef";

/// The `IdentityProviderDetails` union every create must send — the union is
/// `@required` and `IdentityCenterConfig` is its only member.
fn identity_provider_details() -> Value {
    json!({"IdentityCenterConfig": {"InstanceArn": INSTANCE_ARN, "Role": ROLE}})
}

/// A create request carrying the required identity provider plus `extra`'s members.
fn create_request(extra: Value) -> Value {
    let mut request = json!({"IdentityProviderDetails": identity_provider_details()});
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    request
}

/// Create one web app in `region` and hand back its `WebAppId`.
async fn create_web_app(emulator: &Emulator, case: &str, region: &str, request: Value) -> String {
    let answer = emulator.call_in(region, "CreateWebApp", request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected CreateWebApp 200, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .get("WebAppId")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a WebAppId, got {}", answer.body))
        .to_string()
}

/// Describe one web app in `region` through `emulator` and hand back the `WebApp`
/// structure.
async fn describe_web_app(
    emulator: &Emulator,
    case: &str,
    region: &str,
    web_app_id: &str,
) -> Value {
    let answer = emulator
        .call_in(region, "DescribeWebApp", json!({"WebAppId": web_app_id}))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected DescribeWebApp 200, got {} with body {}",
        answer.status, answer.body
    );
    answer.get("WebApp").clone()
}

/// The string a member carries, or a panic naming the case.
fn text(case: &str, record: &Value, member: &str) -> String {
    member_of(record, member)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {record}"))
        .to_string()
}

/// Assert `url` is an absolute `https://` URL carrying exactly one scheme.
fn assert_absolute_https(case: &str, member: &str, url: &str) {
    assert!(
        url.starts_with(SCHEME),
        "case {case:?}: expected {member} to be an absolute {SCHEME} URL, got {url:?}"
    );
    assert_eq!(
        url.matches("://").count(),
        1,
        "case {case:?}: expected exactly one scheme in {member}, got {url:?}"
    );
    let host = url
        .trim_start_matches(SCHEME)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    assert!(
        !host.is_empty() && !host.contains(' '),
        "case {case:?}: expected {member} to name a host, got {url:?}"
    );
}

// ---------------------------------------------------------------------------
// Both documented URL members, over the create's whole surface
// ---------------------------------------------------------------------------

/// RULE: `WebAppEndpoint` and `AccessEndpoint` are both absolute `https://` URLs whose
/// host is the address this emulator is reached at, the web app's own id is carried in
/// the path so no two web apps share a URL, and a create that named no custom access URL
/// reports the two members as the SAME single-scheme URL.
#[tokio::test]
async fn both_web_app_endpoint_members_are_absolute_https_urls() {
    let emulator = Emulator::new();

    // The rows differ along the custom access URL (none, a bare host URL, one with a
    // path), the endpoint configuration that selects `EndpointType`, and the other
    // create members that travel beside them.
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        ("a create naming nothing beyond the identity provider", json!({}), None),
        (
            "a create naming a custom access URL",
            json!({"AccessEndpoint": "https://files.example.invalid"}),
            Some("https://files.example.invalid"),
        ),
        (
            "a custom access URL carrying a path",
            json!({"AccessEndpoint": "https://portal.example.invalid/sftp"}),
            Some("https://portal.example.invalid/sftp"),
        ),
        (
            "a VPC-hosted web app with no custom access URL",
            json!({"EndpointDetails": {"Vpc": {
                "VpcId": "vpc-0123456789abcdef0",
                "SubnetIds": ["subnet-0123456789abcdef0"],
            }}}),
            None,
        ),
        (
            "a provisioned web app with a FIPS endpoint policy",
            json!({"WebAppUnits": {"Provisioned": 2}, "WebAppEndpointPolicy": "FIPS"}),
            None,
        ),
    ];

    let mut endpoints: BTreeSet<String> = BTreeSet::new();

    for (case, extra, custom) in rows {
        let web_app_id = create_web_app(&emulator, case, REGION, create_request(extra)).await;
        let record = describe_web_app(&emulator, case, REGION, &web_app_id).await;

        let web_app_endpoint = text(case, &record, "WebAppEndpoint");
        let access_endpoint = text(case, &record, "AccessEndpoint");
        assert_absolute_https(case, "WebAppEndpoint", &web_app_endpoint);
        assert_absolute_https(case, "AccessEndpoint", &access_endpoint);

        // The web app's own endpoint is announced on the address this emulator is
        // served at, with the web app's id in the path, so it is unique to this web app
        // and reaches the emulator that reported it.
        assert_eq!(
            web_app_endpoint,
            announced_web_app_url(EMULATOR_BASE, &web_app_id),
            "case {case:?}: expected the endpoint URL announced on this emulator's own \
             endpoint, got {web_app_endpoint:?}"
        );
        assert!(
            endpoints.insert(web_app_endpoint.clone()),
            "case {case:?}: expected an endpoint URL no other web app reports, got the \
             repeat {web_app_endpoint:?}"
        );

        match custom {
            // No custom URL: the access URL IS the web app's own endpoint URL, with the
            // one scheme that URL already carries.
            None => assert_eq!(
                access_endpoint, web_app_endpoint,
                "case {case:?}: expected the default AccessEndpoint to be the web app's own \
                 endpoint URL {web_app_endpoint:?}, got {access_endpoint:?}"
            ),
            // A custom URL is stored as given, untouched by the default.
            Some(sent) => assert_eq!(
                access_endpoint, sent,
                "case {case:?}: expected the custom AccessEndpoint as sent, got \
                 {access_endpoint:?}"
            ),
        }

        // `ListWebApps` projects the SAME record, so both members agree across readers.
        let listed = emulator.call_in(REGION, "ListWebApps", json!({})).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListWebApps 200, got {} with body {}",
            listed.status, listed.body
        );
        let entry = member_of(&listed.body, "WebApps")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| member_of(entry, "WebAppId").as_str() == Some(web_app_id.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {web_app_id} listed, got {}", listed.body)
            });
        for member in ["WebAppEndpoint", "AccessEndpoint"] {
            assert_eq!(
                member_of(&entry, member),
                member_of(&record, member),
                "case {case:?}: expected both readers to report the same {member}, got {entry}"
            );
        }
    }
}

/// RULE: the endpoint URL names the address this emulator is reached at whatever Region
/// the create was signed for — the Region decides the ARN, not where the web app answers
/// — and stays an absolute `https://` URL in every one of them.
///
/// The rows are Regions in three different geographies, so a handler that put a Region
/// into the announced host fails.
#[tokio::test]
async fn the_endpoint_url_names_this_emulator_in_every_signing_region() {
    let emulator = Emulator::new();

    for region in ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-2"] {
        let case = format!("a web app created in {region}");
        let web_app_id = create_web_app(&emulator, &case, region, create_request(json!({}))).await;
        let record = describe_web_app(&emulator, &case, region, &web_app_id).await;

        let web_app_endpoint = text(&case, &record, "WebAppEndpoint");
        assert_absolute_https(&case, "WebAppEndpoint", &web_app_endpoint);
        assert_eq!(
            web_app_endpoint,
            announced_web_app_url(EMULATOR_BASE, &web_app_id),
            "case {case:?}: expected the endpoint URL to name this emulator, got \
             {web_app_endpoint:?}"
        );
        assert_eq!(
            text(&case, &record, "AccessEndpoint"),
            web_app_endpoint,
            "case {case:?}: expected the default AccessEndpoint to be that same URL"
        );
    }
}

// ---------------------------------------------------------------------------
// The announced host FOLLOWS the address this emulator is reached at
// ---------------------------------------------------------------------------

/// RULE: the host both URL members name is the address this emulator answers on — the
/// endpoint it is served at, or the one the caller addressed it at where that names the
/// interface its listeners are bound on — so it is never a host in a zone AWS serves and
/// never a name of this emulator's own invention.
///
/// The rows span the endpoints an emulator is served at: served on no port at all, a
/// loopback address with a port, a loopback NAME with another port, and a routable
/// address — each a different authority, so a handler that wrote a fixed host fails on
/// every row but one.
#[tokio::test]
async fn the_announced_host_is_the_endpoint_this_emulator_is_served_at() {
    let served_bases: [(&str, &str); 4] = [
        ("an emulator served on no port", EMULATOR_BASE),
        ("a loopback address with a port", "https://127.0.0.1:9297"),
        ("a loopback name with another port", "https://localhost:39355"),
        ("a routable address", "https://198.51.100.7:8443"),
    ];

    for (case, base) in served_bases {
        let emulator = match base == EMULATOR_BASE {
            true => Emulator::new(),
            false => Emulator::served_at(base),
        };
        let web_app_id = create_web_app(&emulator, case, REGION, create_request(json!({}))).await;
        let record = describe_web_app(&emulator, case, REGION, &web_app_id).await;

        for member in ["WebAppEndpoint", "AccessEndpoint"] {
            let url = text(case, &record, member);
            assert_absolute_https(case, member, &url);
            assert_eq!(
                url,
                announced_web_app_url(base, &web_app_id),
                "case {case:?}: expected {member} announced on {base:?}, got {url:?}"
            );
            assert!(
                !host_of(&url).ends_with(".aws") && !host_of(&url).ends_with(".amazonaws.com"),
                "case {case:?}: expected {member} to name no host AWS serves, got {url:?}"
            );
        }
    }
}

/// RULE: a client that resolved and dialled this emulator at a host of its own is
/// announced THAT host, so the URL it is handed reaches the endpoint it is already
/// talking to.
///
/// The rows are the loopback interface written the three ways a client writes it, each
/// with a different port, on an emulator served at a different address again — so the
/// announced value can only come from the request.
#[tokio::test]
async fn the_announced_host_follows_the_endpoint_the_caller_addressed() {
    let emulator = Emulator::served_at("https://198.51.100.7:8443");

    for (case, addressed) in [
        ("a loopback address with a port", "127.0.0.1:9297"),
        ("the loopback name with another port", "localhost:44285"),
        ("an IPv6 loopback literal", "[::1]:9297"),
    ] {
        let created = emulator
            .call_addressed_at(addressed, "CreateWebApp", create_request(json!({})))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateWebApp 200, got {} with body {}",
            created.status, created.body
        );
        let web_app_id = created
            .get("WebAppId")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a WebAppId, got {}", created.body))
            .to_string();

        let record = describe_web_app(&emulator, case, REGION, &web_app_id).await;
        for member in ["WebAppEndpoint", "AccessEndpoint"] {
            let url = text(case, &record, member);
            assert_eq!(
                url,
                announced_web_app_url(&format!("{SCHEME}{addressed}"), &web_app_id),
                "case {case:?}: expected {member} announced on the addressed {addressed:?}, \
                 got {url:?}"
            );
        }
    }
}

/// The host of an absolute URL, without its scheme, path or query.
fn host_of(url: &str) -> String {
    url.trim_start_matches(SCHEME)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_string()
}
