// SPDX-License-Identifier: CC0-1.0

//! Every response that describes a WORKLOAD IDENTITY reports its
//! `allowedResourceOauth2ReturnUrls`.
//!
//! The rule under test, one sentence: the member is reported by the create, the
//! read and the update as the list the identity HOLDS — the empty list for an
//! identity whose create or update supplied none — rather than being left out,
//! because absent and empty are different answers to a client that iterates the
//! list and what the identity holds is known either way.
//!
//! The rows span what the rule generalises over: whether the request supplied no
//! list at all, the empty list or a list of one, two or three entries; the scheme
//! forms a `ResourceOauth2ReturnUrlListType` entry takes; and which call reports
//! it — the create, the read that follows it, and an update that replaces the
//! list with another, with the empty one, or with none at all.

use serde_json::{json, Value};

use super::harness::{create_identity, expected_url_list, get_identity, router, update_identity};

/// The modelled success statuses of the three calls
/// (`smithy_query operation=CreateWorkloadIdentity,GetWorkloadIdentity,
/// UpdateWorkloadIdentity`: `http.code`).
const CREATE_STATUS: u16 = 201;
const READ_STATUS: u16 = 200;
const UPDATE_STATUS: u16 = 200;

/// The member under test.
const RETURN_URLS: &str = "allowedResourceOauth2ReturnUrls";

/// One list a request may supply, by the index below: none at all, the empty
/// list, and lists of one, two and three entries — including an order no sort
/// would produce and each scheme form an entry takes (https, loopback http, a
/// custom application scheme).
fn url_list(choice: usize) -> Option<Vec<&'static str>> {
    match choice {
        0 => None,
        1 => Some(vec![]),
        2 => Some(vec!["https://example.com/oauth2/callback"]),
        3 => Some(vec![
            "https://example.com/zulu",
            "http://localhost:8080/return",
            "myapp://auth/return",
        ]),
        _ => Some(vec!["myapp://auth/return", "https://example.com/alpha"]),
    }
}

/// How many candidate lists [`url_list`] offers.
const URL_LIST_COUNT: usize = 5;

/// The create and the read that follows it both report the list the identity
/// holds, for every list a request can supply.
#[tokio::test]
async fn the_create_and_the_read_report_the_list_the_identity_holds() {
    let router = router();

    for choice in 0..URL_LIST_COUNT {
        let urls = url_list(choice);
        let name = format!("return-urls-{choice}");
        let case = format!("created with {urls:?}");
        let expected = expected_url_list(urls.as_ref());

        let mut body = json!({"name": name});
        if let Some(urls) = &urls {
            body[RETURN_URLS] = json!(urls);
        }
        let (status, created) = create_identity(&router, &body).await;
        assert_eq!(
            status, CREATE_STATUS,
            "case {case:?}: expected HTTP {CREATE_STATUS}, got {status} ({created})"
        );
        assert_eq!(
            created[RETURN_URLS], expected,
            "case {case:?}: expected the create to report {expected}, got {}",
            created[RETURN_URLS]
        );
        assert!(
            created[RETURN_URLS].is_array(),
            "case {case:?}: expected a list rather than an absent member, got {}",
            created[RETURN_URLS]
        );

        let (status, read) = get_identity(&router, &name).await;
        assert_eq!(
            status, READ_STATUS,
            "case {case:?}: expected HTTP {READ_STATUS} from the read, got {status} ({read})"
        );
        assert_eq!(
            read[RETURN_URLS], expected,
            "case {case:?}: expected the read to report {expected}, got {}",
            read[RETURN_URLS]
        );
    }
}

/// An update reports the list it replaced the stored one with, and so does the
/// read after it — including the update that supplies none, which leaves the
/// identity holding no URL rather than reporting no member.
#[tokio::test]
async fn an_update_reports_the_list_it_left_on_the_identity() {
    let router = router();

    for created_choice in 0..URL_LIST_COUNT {
        for updated_choice in 0..URL_LIST_COUNT {
            let created_urls = url_list(created_choice);
            let updated_urls = url_list(updated_choice);
            let name = format!("updated-urls-{created_choice}-{updated_choice}");
            let case = format!("created with {created_urls:?}, updated to {updated_urls:?}");
            let expected = expected_url_list(updated_urls.as_ref());

            let mut body = json!({"name": name});
            if let Some(urls) = &created_urls {
                body[RETURN_URLS] = json!(urls);
            }
            let (status, created) = create_identity(&router, &body).await;
            assert_eq!(
                status, CREATE_STATUS,
                "case {case:?}: expected HTTP {CREATE_STATUS}, got {status} ({created})"
            );

            let (status, updated) = update_identity(&router, &name, updated_urls.as_ref()).await;
            assert_eq!(
                status, UPDATE_STATUS,
                "case {case:?}: expected HTTP {UPDATE_STATUS}, got {status} ({updated})"
            );
            assert_eq!(
                updated[RETURN_URLS], expected,
                "case {case:?}: expected the update to report {expected}, got {}",
                updated[RETURN_URLS]
            );

            let (status, read) = get_identity(&router, &name).await;
            assert_eq!(
                (status, read[RETURN_URLS].clone()),
                (READ_STATUS, expected.clone()),
                "case {case:?}: expected the read after the update to report {expected}, got \
                 {status} ({read})"
            );
            assert_eq!(
                read[RETURN_URLS].as_array().map(Vec::len),
                Some(updated_urls.as_ref().map_or(0, Vec::len)),
                "case {case:?}: expected the list to hold exactly what the update supplied, got {}",
                read[RETURN_URLS]
            );
            assert_ne!(
                read[RETURN_URLS],
                Value::Null,
                "case {case:?}: the member is never absent, got {}",
                read[RETURN_URLS]
            );
        }
    }
}
