// SPDX-License-Identifier: CC0-1.0

//! What `DeleteSdiSource` does to `ListSdiSources`, end to end over the restJson1
//! wire.
//!
//! The rule under test: a listing reports the resources the account HAS
//! (`ListSdiSources` "List all the SdiSources in the AWS account"), so a source
//! whose delete has completed is no longer returned by it on any page, while the
//! delete's own answer and `DescribeSdiSource` go on reporting that source's final
//! projection through the id it was deleted by, and every untouched sibling stays
//! listed exactly as it was.
//!
//! The rows differ along what the rule generalises over: how many sources the
//! account holds, WHERE in the mint order the deleted one sits (first, middle,
//! last), how many of them are deleted (one, several, all), whether the deleted
//! one was renamed first, and the page size the listing is walked with (one page
//! for everything, and one source per page so the deletion has to be skipped
//! while a `NextToken` walk is in flight).
//!
//! The call and the source helpers are the ones the lifecycle suite already owns
//! ([`crate::sdi_source_lifecycle`]), so every id here is an id the store really
//! minted and the listing is paged the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::sdi_source_lifecycle::{created, delete_source, describe_source, listed_ids};
use crate::wire::{call, medialive};

/// The collection URI the sources are reached through
/// (`smithy_query(query="operation", operation="ListSdiSources")`:
/// `GET /prod/sdiSources`).
const SDI_SOURCES: &str = "/prod/sdiSources";

/// One row: how many sources the account holds, which of them are deleted, and
/// whether the deleted ones are renamed first.
struct Row {
    case: &'static str,
    /// How many sources the row creates, in mint order.
    count: usize,
    /// The positions in that order the row deletes.
    deleted: &'static [usize],
    /// Whether each deleted source is renamed through `UpdateSdiSource` before it
    /// is deleted, so the rule holds for a source whose settings changed too.
    rename_first: bool,
}

/// `UpdateSdiSource`, asserted to have been accepted.
async fn renamed(router: &MultiServiceRouter, case: &str, id: &str, name: &str) {
    let (status, body) = call(
        router,
        "PUT",
        &format!("{SDI_SOURCES}/{id}"),
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateSdiSource to answer 200, got {status}: {body}"
    );
}

/// The `(name, type, mode)` a listed or described source reports — what a client
/// reading the listing as its inventory takes out of it.
fn settings(source: &Value) -> (Value, Value, Value) {
    (
        source["name"].clone(),
        source["type"].clone(),
        source["mode"].clone(),
    )
}

/// Rule: a deleted source leaves the listing on every page size, the surviving
/// siblings stay listed unchanged, and the deleted source's own projection stays
/// readable through `DescribeSdiSource`.
#[tokio::test]
async fn a_deleted_sdi_source_leaves_the_listing() {
    let table = [
        Row {
            case: "one source of one deleted",
            count: 1,
            deleted: &[0],
            rename_first: false,
        },
        Row {
            case: "the first of three deleted",
            count: 3,
            deleted: &[0],
            rename_first: false,
        },
        Row {
            case: "the middle of three deleted",
            count: 3,
            deleted: &[1],
            rename_first: false,
        },
        Row {
            case: "the last of three deleted",
            count: 3,
            deleted: &[2],
            rename_first: false,
        },
        Row {
            case: "two of four deleted",
            count: 4,
            deleted: &[0, 2],
            rename_first: false,
        },
        Row {
            case: "every source deleted",
            count: 2,
            deleted: &[0, 1],
            rename_first: false,
        },
        Row {
            case: "a renamed source deleted",
            count: 3,
            deleted: &[1],
            rename_first: true,
        },
        Row {
            case: "nothing deleted at all",
            count: 2,
            deleted: &[],
            rename_first: false,
        },
    ];

    for Row {
        case,
        count,
        deleted,
        rename_first,
    } in table
    {
        let router = medialive();

        // One source per position, each carrying settings of its own so a
        // surviving sibling can be shown to be reported unchanged. The two
        // enum members are the model's own (`SdiSourceType`: SINGLE | QUAD,
        // `SdiSourceMode`: QUADRANT | INTERLEAVE).
        let mut ids: Vec<String> = Vec::new();
        for index in 0..count {
            let source = created(
                &router,
                case,
                json!({
                    "name": format!("source-{index}"),
                    "type": if index % 2 == 0 { "SINGLE" } else { "QUAD" },
                    "mode": if index % 2 == 0 { "QUADRANT" } else { "INTERLEAVE" },
                }),
            )
            .await;
            ids.push(source["id"].as_str().unwrap_or_default().to_string());
        }

        // Every source the account holds is listed before any of them is
        // deleted, so what the rows below assert is the DELETE's effect.
        assert_eq!(
            listed_ids(&router, None).await,
            ids,
            "case {case:?}: expected every created source to be listed first"
        );

        // What each surviving sibling reports before the deletes, read out of
        // the listing itself.
        let before: Vec<(String, (Value, Value, Value))> = crate::sdi_source_lifecycle::listed_sources(&router, None)
            .await
            .iter()
            .map(|source| {
                (
                    source["id"].as_str().unwrap_or_default().to_string(),
                    settings(source),
                )
            })
            .collect();

        for position in deleted {
            let id = &ids[*position];
            if rename_first {
                renamed(&router, case, id, &format!("renamed-{position}")).await;
            }
            let (status, answered) = delete_source(&router, id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DeleteSdiSource to answer 200, got {status}: {answered}"
            );
            // The delete answers the source's own final projection, in the
            // terminal state the model gives it.
            assert_eq!(
                answered["id"],
                json!(id),
                "case {case:?}: expected the delete to answer with the source it removed, \
                 got {answered}"
            );
            assert_eq!(
                answered["state"],
                json!("DELETED"),
                "case {case:?}: expected the deleted source to be DELETED, got {:?}",
                answered["state"]
            );
        }

        let survivors: Vec<String> = ids
            .iter()
            .enumerate()
            .filter(|(position, _)| !deleted.contains(position))
            .map(|(_, id)| id.clone())
            .collect();

        // The listing now reports exactly the survivors, whichever page size it
        // is walked with — including one source per page, so a deleted source
        // has to be skipped while a `NextToken` walk is in flight.
        for max_results in [None, Some(1), Some(2)] {
            let listed = listed_ids(&router, max_results).await;
            assert_eq!(
                listed, survivors,
                "case {case:?}: with maxResults {max_results:?}: expected the surviving sources \
                 {survivors:?}, got {listed:?}"
            );
        }

        // Each survivor is reported exactly as it was before the deletes.
        let after: Vec<(String, (Value, Value, Value))> = crate::sdi_source_lifecycle::listed_sources(&router, None)
            .await
            .iter()
            .map(|source| {
                (
                    source["id"].as_str().unwrap_or_default().to_string(),
                    settings(source),
                )
            })
            .collect();
        let expected: Vec<(String, (Value, Value, Value))> = before
            .iter()
            .filter(|(id, _)| survivors.contains(id))
            .cloned()
            .collect();
        assert_eq!(
            after, expected,
            "case {case:?}: expected every untouched sibling to stay listed unchanged, \
             got {after:?}"
        );

        // And the deleted record is not LOST: its own reader still reports it,
        // which is what tells a deleted source apart from an id nothing minted.
        for position in deleted {
            let id = &ids[*position];
            let (status, described) = describe_source(&router, id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the deleted record to stay readable, got {status}: \
                 {described}"
            );
            assert_eq!(
                described["state"],
                json!("DELETED"),
                "case {case:?}: expected the readable record to be DELETED, got {:?}",
                described["state"]
            );
        }

        // Reading the listing changed nothing a later caller sees.
        assert_eq!(
            listed_ids(&router, None).await,
            survivors,
            "case {case:?}: expected a second listing to report the same sources"
        );
    }
}
