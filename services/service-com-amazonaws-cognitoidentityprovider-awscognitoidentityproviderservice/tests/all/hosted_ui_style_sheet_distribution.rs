// SPDX-License-Identifier: CC0-1.0

//! WHICH authority the hosted UI (classic) STYLE SHEET of a level of a user pool
//! is published under, driven through the router exactly as an SDK and a browser
//! drive it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`, then an anonymous `GET` of the
//! published path), on the harness [`super::hosted_ui_asset_domain`] already
//! builds for these operations.
//!
//! The rule the rows assert, one level above the recorded case (one write and
//! one read of a pool-level customization whose `CSSUrl` had to be fetched from
//! the process holding the document):
//!
//! > The style sheet of a level is a document only THIS emulator holds, so the
//! > locator published for it — on the write's own answer and on every later read
//! > — is rooted at the endpoint of this emulator the request being answered
//! > reached, exactly as the locator of the uploaded LOGO beside it is. Only a
//! > caller that reached no endpoint of this emulator at all is published the
//! > pool's hosted UI asset distribution — the host a read of the pool's domain
//! > reports as `DomainDescriptionType.CloudFrontDistribution` — since there is
//! > then no address of this process to name.
//!
//! `UICustomizationType` models no `CSSUrl`
//! (`smithy_query(query="shape",shape="UICustomizationType")`), so what that
//! member carries is recorded behaviour: an absolute `https` locator of the
//! stored document, which for this emulator is an address it answers on — a
//! client that follows the locator has to reach the process that holds the bytes
//! rather than leave the endpoint it is talking to.
//!
//! The rows span what the rule generalises over: WHICH address the call reached
//! (the served data port, the loopback name, a bracketed IPv6 literal, and a host
//! AWS publishes this service at, which is no endpoint of this emulator), WHICH
//! level holds the customization (the pool-level `ALL` default or one app
//! client), and WHICH operation answered it (the write and the read-back).
//!
//! Each assertion names the case it is about and reports the value it saw.

use serde_json::{json, Value};

use crate::hosted_ui_asset_domain::{
    authority, call_on, client, fetch, hosted_domain_distribution, path, pool, router, set_request,
    ALL_CLIENTS, VERSION_PLACEHOLDER,
};

/// A host AWS itself publishes this service at, which is no endpoint of this
/// emulator: the caller that resolves AWS's own hostnames.
const AWS_ENDPOINT: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The path segment the style sheet of a level is served on, under the level and
/// the version in force.
const CSS_FILE: &str = "assets/CSS/custom-css.css";

/// One row: the endpoint the branding calls are addressed to, whether that host
/// is an address this emulator answers on, and the level the customization is
/// stored at.
struct Row {
    case: &'static str,
    endpoint: &'static str,
    /// Whether the endpoint is one of this emulator's own addresses, which is
    /// what decides the authority of both asset locators.
    own_endpoint: bool,
    client_level: bool,
}

/// The table. The endpoint forms span the shapes this emulator's own listener is
/// addressed by beside the host AWS publishes this service at.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the data port of this emulator, pool-level",
            endpoint: "127.0.0.1:9297",
            own_endpoint: true,
            client_level: false,
        },
        Row {
            case: "the loopback name and a port, at an app client",
            endpoint: "localhost:14443",
            own_endpoint: true,
            client_level: true,
        },
        Row {
            case: "a bracketed IPv6 literal, at an app client",
            endpoint: "[::1]:9297",
            own_endpoint: true,
            client_level: true,
        },
        Row {
            case: "a host AWS publishes this service at, pool-level",
            endpoint: AWS_ENDPOINT,
            own_endpoint: false,
            client_level: false,
        },
    ]
}

/// Call `operation` on `endpoint`, requiring success.
async fn ok_on(case: &str, router: &smithy_server_runtime::MultiServiceRouter, endpoint: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call_on(router, endpoint, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

#[tokio::test]
async fn a_style_sheet_is_published_at_the_endpoint_the_call_reached() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = router();
        let user_pool_id = pool(&router, &format!("css-distribution-{index}")).await;
        let app_client = client(&router, &user_pool_id, &format!("css-client-{index}")).await;
        // The distribution the pool's own domain announces, read over the wire,
        // so this suite names no host of its own.
        let distribution =
            hosted_domain_distribution(&router, &user_pool_id, &format!("css-distribution-{index}"))
                .await;
        let level = if row.client_level {
            app_client.clone()
        } else {
            ALL_CLIENTS.to_string()
        };
        let css = format!(".case-{index} {{ color: #0d4f8b; }}");
        let logo: Vec<u8> = b"\x89PNG\r\n\x1a\n"
            .iter()
            .copied()
            .chain(format!("logo {index}").into_bytes())
            .collect();

        let written = ok_on(
            case,
            &router,
            row.endpoint,
            "SetUICustomization",
            &set_request(
                &user_pool_id,
                row.client_level.then_some(app_client.as_str()),
                Some(&css),
                Some(&logo),
            ),
        )
        .await;
        let written = written["UICustomization"].clone();
        let read = ok_on(
            case,
            &router,
            row.endpoint,
            "GetUICustomization",
            &json!({ "UserPoolId": user_pool_id, "ClientId": level }),
        )
        .await;
        let read = read["UICustomization"].clone();

        // The authority both locators are owed: the address this call reached,
        // and the pool's distribution for the caller that reached none of this
        // emulator's addresses.
        let expected_authority = if row.own_endpoint {
            row.endpoint.to_string()
        } else {
            distribution.clone()
        };

        for (answered_by, rendered) in [
            ("SetUICustomization", &written),
            ("GetUICustomization", &read),
        ] {
            let version = rendered["CSSVersion"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {answered_by} reports the CSS version, got {rendered}")
                })
                .to_string();
            let css_url = rendered["CSSUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} publishes CSSUrl, got {rendered}")
            });

            // The style sheet's authority is the address the call reached, so the
            // client handed it reaches the process that holds the document.
            assert_eq!(
                authority(case, css_url),
                expected_authority,
                "case {case:?}: {answered_by} must publish the style sheet at \
                 {expected_authority:?}, got {css_url}"
            );
            if !row.own_endpoint {
                assert_ne!(
                    authority(case, css_url),
                    row.endpoint,
                    "case {case:?}: {answered_by} must not publish the style sheet at the host \
                     the call addressed, got {css_url}"
                );
            }

            // The uploaded logo is held by the same process, so its locator names
            // the same authority as the style sheet's.
            let image_url = rendered["ImageUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} publishes ImageUrl, got {rendered}")
            });
            assert_eq!(
                authority(case, image_url),
                expected_authority,
                "case {case:?}: {answered_by} must publish the logo at \
                 {expected_authority:?}, got {image_url}"
            );

            // The path names this level's document: the write states where it is
            // published and leaves the version for a client to substitute, and
            // the read names the revision it answered.
            let version_segment = if answered_by == "SetUICustomization" {
                VERSION_PLACEHOLDER.to_string()
            } else {
                version.clone()
            };
            assert_eq!(
                path(case, css_url),
                format!("/{user_pool_id}/{level}/{version_segment}/{CSS_FILE}"),
                "case {case:?}: {answered_by} must address this level's style sheet, got {css_url}"
            );

            // The published locator leads to the stored document: a client
            // substitutes the version in force into the template it was handed.
            let followed = css_url.replace(VERSION_PLACEHOLDER, &version);
            let (status, served) = fetch(&router, case, &followed).await;
            assert_eq!(
                (status, served == css.clone().into_bytes()),
                (200, true),
                "case {case:?}: {answered_by}'s style sheet locator must serve the stored \
                 document, got {status} with {} bytes",
                served.len()
            );
        }
    }
}

#[tokio::test]
async fn two_callers_of_one_level_are_each_published_the_address_they_reached() {
    let case = "one level, two callers";
    let router = router();
    let user_pool_id = pool(&router, "css-distribution-shared").await;
    let distribution =
        hosted_domain_distribution(&router, &user_pool_id, "css-distribution-shared").await;
    let own_endpoint = "127.0.0.1:9297";
    ok_on(
        case,
        &router,
        AWS_ENDPOINT,
        "SetUICustomization",
        &set_request(
            &user_pool_id,
            None,
            Some(".shared { color: #114477; }"),
            None,
        ),
    )
    .await;

    // The document is one level's, but the address it is fetched at is the
    // caller's: the caller that reached this emulator is published that address,
    // and the one that reached none of them the pool's own distribution.
    let mut published: Vec<(String, String)> = Vec::new();
    for (endpoint, expected_authority) in [
        (AWS_ENDPOINT, distribution.as_str()),
        (own_endpoint, own_endpoint),
    ] {
        let read = ok_on(
            case,
            &router,
            endpoint,
            "GetUICustomization",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        let url = read["UICustomization"]["CSSUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the read at {endpoint} publishes CSSUrl"))
            .to_string();
        assert_eq!(
            authority(case, &url),
            expected_authority,
            "case {case:?}: the read at {endpoint} must publish the style sheet at \
             {expected_authority:?}, got {url}"
        );
        published.push((endpoint.to_string(), url));
    }
    // The authority alone follows the caller: both are published one and the same
    // document, at one path.
    assert_eq!(
        path(case, &published[0].1),
        path(case, &published[1].1),
        "case {case:?}: one level's style sheet has one path, got {published:?}"
    );
}
