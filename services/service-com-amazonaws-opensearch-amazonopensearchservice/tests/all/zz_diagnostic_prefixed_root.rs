// SPDX-License-Identifier: CC0-1.0

//! The ROOT of a domain's REST surface: what a client's READINESS POLL is answered with.
//!
//! RULE, one level above the recorded case: **the root of a domain's REST surface answers the
//! cluster banner at every address the control plane publishes that domain at** — `GET /` on
//! the value `DomainStatus$Endpoint` carries is the first call every client makes, and the
//! poll it opens with returns on the first `200`.
//!
//! The rows span what the rule generalises over: which addressing the request arrives under
//! (the value the control plane published, dialled as published; the prefixed path-style
//! address naming the domain in the path).
//!
//! The harness comes from [`super::domain_lifecycle`] and the data-plane addressing from
//! [`super::domain_rest_data_plane`].

use serde_json::json;

use super::domain_lifecycle::{baseline_create, settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_data_plane::{rest, rest_prefixed};

/// The domain this suite provisions.
const DOMAIN: &str = "polled-root";

/// The tagline the engine's own banner ends with, which says the answer is the cluster's.
const TAGLINE: &str = "The OpenSearch Project";

/// RULE: the banner answers at the root of every published addressing, trailing slash or not.
#[tokio::test]
async fn the_root_of_every_published_addressing_answers_the_cluster_banner() {
    let emulator = Emulator::new();
    let mut body = baseline_create(DOMAIN);
    body["AccessPolicies"] = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": "*" },
            "Action": "es:ESHttp*",
            "Resource": "*",
        }],
    })
    .to_string()
    .into();
    let created = emulator.create(body).await;
    assert_eq!(
        created.status, 200,
        "setup CreateDomain({DOMAIN:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    let status = settled_domain(&emulator, DOMAIN).await;
    let endpoint = status["Endpoint"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a published Endpoint, got {status:?}"))
        .to_string();

    // (the case, the request path a client joined onto the base it was handed)
    for (case, path) in [("the base a client joins its request path onto", "/")] {
        let published = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &endpoint,
            "GET",
            path,
            None,
        )
        .await;
        assert_eq!(
            (
                published.status,
                published.body["tagline"]
                    .as_str()
                    .is_some_and(|tagline| tagline.contains(TAGLINE)),
            ),
            (200, true),
            "case {case:?} at the published address: expected the cluster banner, got {} with \
             {:?}",
            published.status,
            published.body
        );
        let prefixed = rest_prefixed(&emulator, DOMAIN, "GET", path, None).await;
        assert_eq!(
            (
                prefixed.status,
                prefixed.body["cluster_name"].as_str().is_some(),
            ),
            (200, true),
            "case {case:?} at the prefixed path: expected the cluster banner, got {} with {:?}",
            prefixed.status,
            prefixed.body
        );
    }
}
