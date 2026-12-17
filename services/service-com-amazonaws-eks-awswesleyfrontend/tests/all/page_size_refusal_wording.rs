// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a page size outside its published range is refused with, end to end over
//! the wire.
//!
//! RULE under test: **a `maxResults` outside the range its member publishes is refused with
//! this API's page-size sentence — the fixed text `maxResults needs to be between `, the
//! member's own published bounds and nothing after them — whichever listing took it and
//! whichever end of the range the value lay outside.**
//!
//! The sentence is recorded behaviour: the model declares the bounds
//! (`smithy_query(query="operation",operation="ListClusters,ListAddons")` reports
//! `maxResults` as `@range {min: 1, max: 100}`) and the service words the refusal of a value
//! outside them. The numbers in the sentence are therefore read off the published bounds
//! rather than spelled here, and only the FIXED text is written out.
//!
//! The rows span what the rule generalises over: which listing took the page size (a
//! listing of the account's clusters, two listings of one cluster's children addressed by a
//! cluster name, and the published cluster-version calendar), and which end of the range
//! the value lay outside (each published bound is accepted, and one past each is refused).

use service_com_amazonaws_eks_awswesleyfrontend::state::{MAX_LIST_MAX_RESULTS, MIN_LIST_MAX_RESULTS};

use crate::cluster_lifecycle::REGION;
use crate::wire::{call, emulator, error_code};

/// The class this API refuses a page size outside the published range under.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The FIXED half of the page-size sentence; the two numbers that follow are the published
/// bounds themselves.
const PAGE_SIZE_SENTENCE_OPENING: &str = "maxResults needs to be between ";

/// A cluster name no call in this suite creates: the page size is judged before the
/// cluster is resolved, so a listing of its children refuses the page rather than the
/// cluster.
const ABSENT_CLUSTER: &str = "page-size-wording-no-such-cluster";

/// The listings this suite asks for a page of, each addressed as the model binds it.
fn listings() -> Vec<(&'static str, String)> {
    vec![
        ("the account's clusters", "/clusters".to_string()),
        (
            "the published cluster-version calendar",
            "/cluster-versions".to_string(),
        ),
        (
            "a cluster's add-ons",
            format!("/clusters/{ABSENT_CLUSTER}/addons"),
        ),
        (
            "a cluster's node groups",
            format!("/clusters/{ABSENT_CLUSTER}/node-groups"),
        ),
    ]
}

/// RULE: a page size outside the published range earns the page-size sentence, stated with
/// the published bounds and nothing after them.
#[tokio::test]
async fn a_page_size_outside_the_published_range_is_refused_in_one_sentence() {
    let router = emulator();
    let expected = format!("{PAGE_SIZE_SENTENCE_OPENING}{MIN_LIST_MAX_RESULTS} and {MAX_LIST_MAX_RESULTS}");

    for (what, path) in listings() {
        // One past each published bound, and a value far outside each.
        for page_size in [
            MIN_LIST_MAX_RESULTS - 1,
            -MAX_LIST_MAX_RESULTS,
            MAX_LIST_MAX_RESULTS + 1,
            10 * MAX_LIST_MAX_RESULTS,
        ] {
            let case = format!("{what} at maxResults={page_size}");
            let answer = call(
                &router,
                REGION,
                "GET",
                &format!("{path}?maxResults={page_size}"),
                "",
            )
            .await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {answer:?}"
            );
            let code = error_code(&answer);
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {code:?} in {answer:?}"
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );
        }
    }
}

/// The CONTROL: each published bound itself is INSIDE the range, so the sentence above
/// reports a value outside the bounds rather than any page size at all.
#[tokio::test]
async fn each_published_bound_is_a_page_size_this_api_accepts() {
    let router = emulator();

    for page_size in [MIN_LIST_MAX_RESULTS, MAX_LIST_MAX_RESULTS] {
        let case = format!("the account's clusters at maxResults={page_size}");
        let answer = call(
            &router,
            REGION,
            "GET",
            &format!("/clusters?maxResults={page_size}"),
            "",
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200 for a page size inside the published range, got \
             {answer:?}"
        );
    }
}
