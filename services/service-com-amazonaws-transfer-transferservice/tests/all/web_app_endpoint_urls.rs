// SPDX-License-Identifier: CC0-1.0

//! The form of the endpoint URLs a web app reports.
//!
//! RULE under test: a web-app endpoint member the model documents as a URL is reported
//! as an ABSOLUTE `https://` URL — never a bare host name a client would resolve
//! against its own base — and it carries exactly one scheme, so the default
//! `AccessEndpoint` of a web app whose create named no custom URL is the web app's own
//! endpoint URL itself rather than that URL with a second scheme prefixed onto it.
//!
//! The rows span what the rule generalises over: whether the create names a custom
//! `AccessEndpoint`, which `EndpointType` the endpoint configuration selects, which
//! Region the call is signed for, how many web apps the store holds, and which reader
//! projects the record (`DescribeWebApp`, `ListWebApps`).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{member_of, Emulator, REGION, ROLE};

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

/// Describe one web app in `region` and hand back the `WebApp` structure.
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

/// RULE: `WebAppEndpoint` and `AccessEndpoint` are both absolute `https://` URLs, the
/// web app's own endpoint URL names a host derived from its id and the signing Region,
/// and a create that named no custom access URL reports the two members as the SAME
/// single-scheme URL.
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

        // The web app's own endpoint names a host derived from its id and the Region
        // the create was signed for, so it is unique to this web app.
        assert_eq!(
            web_app_endpoint,
            format!("{SCHEME}{web_app_id}.transfer-webapp.{REGION}.on.aws"),
            "case {case:?}: expected the endpoint URL derived from the id and the Region, \
             got {web_app_endpoint:?}"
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

/// RULE: the endpoint URL carries the Region the create was signed for, and stays an
/// absolute `https://` URL in every one of them.
///
/// The rows are Regions in three different geographies, so a handler that hardcoded one
/// fails.
#[tokio::test]
async fn the_endpoint_url_carries_the_signing_region_under_one_scheme() {
    let emulator = Emulator::new();

    for region in ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-2"] {
        let case = format!("a web app created in {region}");
        let web_app_id = create_web_app(&emulator, &case, region, create_request(json!({}))).await;
        let record = describe_web_app(&emulator, &case, region, &web_app_id).await;

        let web_app_endpoint = text(&case, &record, "WebAppEndpoint");
        assert_absolute_https(&case, "WebAppEndpoint", &web_app_endpoint);
        assert_eq!(
            web_app_endpoint,
            format!("{SCHEME}{web_app_id}.transfer-webapp.{region}.on.aws"),
            "case {case:?}: expected the endpoint URL to carry the signing Region, got \
             {web_app_endpoint:?}"
        );
        assert_eq!(
            text(&case, &record, "AccessEndpoint"),
            web_app_endpoint,
            "case {case:?}: expected the default AccessEndpoint to be that same URL"
        );
    }
}
