// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule about the lens library Amazon Web Services publishes:
//! every lens of that library is one row of the catalog this service serves, listed at the
//! library's own OFFSET and carrying the identity AWS publishes for the lens there — its
//! `LensAlias`, its full `LensName` and its partition-global `LensArn`, as an AWS-published
//! lens.
//!
//! The model enumerates no catalog — `ListLensesOutput$LensSummaries` is a list of
//! `LensSummary` with no published order and `LensAlias` is bounded only by length
//! (`smithy_query(query="shape", shape="LensSummary,LensAlias")`) — so what is pinned here is
//! WHICH lenses the library holds and WHERE each sits in it, the reading a client makes when
//! it indexes into a discovery call or diffs a page against the one AWS serves. A lens missing
//! from the catalog does not merely vanish: the offset it should occupy reports the next lens
//! up, every lens behind it moves one offset forward, and the last lens of the library drops
//! off the end of the page — which is what pairing the offset with the lens's own name, alias
//! and ARN catches.
//!
//! The table is the published library itself, read from
//! `super::official_lens_published_catalog::PUBLISHED_CATALOG_ORDER` — the one place this
//! crate's suites state AWS's library and the order it is served in, so this rule and the
//! paging rules beside it cannot disagree about the lens at an offset. Its rows are every
//! lens AWS publishes, including lenses no issue cited.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`.

use std::collections::BTreeSet;

use serde_json::Value;

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::official_lens_published_catalog::PUBLISHED_CATALOG_ORDER;
use super::workload_harness::{official_lens_arn, Client, SIGNED_REGION};

/// The page a listing is asked for: `MaxResults`'s modelled ceiling
/// (`@range(min: 1, max: 50)`), which holds the whole AWS-official library at once.
const FULL_PAGE: usize = 50;

/// One member of a JSON object as a string, empty when the object carries none.
fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `ListLenses` over the AWS-official half of the catalog, at a page that holds all of it.
async fn official_summaries(client: &Client, case: &str) -> Vec<Value> {
    let answer = client
        .send(
            "GET",
            &format!(
                "/lenses?LensType={}&MaxResults={FULL_PAGE}",
                state::LENS_TYPE_AWS_OFFICIAL
            ),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListLenses 200, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("NextToken"),
        None,
        "case {case:?}: one page must hold the whole published library, got {answer:?}"
    );
    answer
        .body
        .get("LensSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The rule, over every lens of the published library: the lens AWS publishes at an offset is
/// the lens served there, with that lens's own published identity.
#[tokio::test]
async fn every_lens_of_the_library_is_listed_with_its_published_identity_at_its_own_offset() {
    let client = Client::new();
    let library = official_summaries(&client, "offsets").await;

    assert_eq!(
        library.len(),
        PUBLISHED_CATALOG_ORDER.len(),
        "case \"offsets\": expected one summary per lens AWS publishes, got {} summaries",
        library.len()
    );

    for (offset, (alias, name)) in PUBLISHED_CATALOG_ORDER.iter().enumerate() {
        let case = format!("{alias}@{offset}");
        let summary = library.get(offset).cloned().unwrap_or_else(|| {
            panic!("case {case:?}: the library must hold a lens at this offset, got {library:?}")
        });
        for (member, expected) in [
            ("LensAlias", (*alias).to_string()),
            ("LensName", (*name).to_string()),
            ("LensArn", official_lens_arn(SIGNED_REGION, alias)),
            ("LensType", state::LENS_TYPE_AWS_OFFICIAL.to_string()),
            ("LensStatus", state::LENS_STATUS_PUBLISHED.to_string()),
            ("Owner", state::AWS_OFFICIAL_LENS_OWNER.to_string()),
        ] {
            assert_eq!(
                text(&summary, member),
                expected,
                "case {case:?}: expected the {member} AWS publishes at this offset, got \
                 {summary:?}"
            );
        }
    }

    // Each lens once: a library a client indexes into cannot repeat one.
    let aliases: Vec<String> = library
        .iter()
        .map(|summary| text(summary, "LensAlias"))
        .collect();
    let unique: BTreeSet<String> = aliases.iter().cloned().collect();
    assert_eq!(
        unique.len(),
        aliases.len(),
        "case \"offsets\": a lens is listed once, got {aliases:?}"
    );
}
