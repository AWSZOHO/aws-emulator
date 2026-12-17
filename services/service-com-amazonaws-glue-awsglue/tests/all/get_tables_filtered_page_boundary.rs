// SPDX-License-Identifier: CC0-1.0

//! Where one page of a FILTERED `GetTables` listing ends.
//!
//! RULE: a paginated catalog listing pages the records its request SELECTS. `Expression` is
//! what selects them — "only those tables whose names match the pattern are returned"
//! (`GetTablesRequest$Expression`) — and `MaxResults` is "the maximum number of tables to
//! return in a single response" (`GetTablesRequest$MaxResults`), so one response carries the
//! next that many MATCHING tables in the catalog's own name order, a table the pattern leaves
//! out is passed over rather than taking a matching table's place on the page, and a
//! `NextToken` comes back exactly while the selection holds a table after the page. Every page
//! of a walk is therefore full until the matches run out, and a walk that stops at the first
//! page with no token has seen every match exactly once. This is how the other paginated
//! listings of this catalog answer as well (`GetPartitions` pages the partitions its own
//! `Expression` selects, `GetDatabases` the databases its `ResourceShareType` does), so two
//! listings of one selection can never disagree about where a page ends.
//!
//! The rows differ along what the rule generalises over: how many tables are stored, where
//! the tables the pattern leaves out sit in the catalog's order (first, last, between two
//! matches, and alternating with them), the page size asked for (one, one that divides the
//! selection, one that does not, one larger than the whole selection), and the shape of the
//! pattern (a suffix, a prefix, an exact name, everything, nothing).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, table_names};

/// The database each row pages over.
const DATABASE: &str = "page_boundary_warehouse";

/// One row of the table below.
struct Boundary {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The tables the database holds, created in this order (the catalog keeps them in its
    /// own name order, which is the order a page is cut from).
    stored: &'static [&'static str],
    /// The `Expression` the listing selects by.
    expression: &'static str,
    /// The `MaxResults` every call of the walk asks for.
    page_size: i64,
    /// The tables each response must report, in order: one entry per page of the walk.
    pages: &'static [&'static [&'static str]],
}

/// The rows.
const BOUNDARIES: &[Boundary] = &[
    Boundary {
        case: "a non-matching table between two matches, one match per page",
        stored: &["alpha_logs", "beta_sales", "gamma_logs"],
        expression: "*_logs",
        page_size: 1,
        pages: &[&["alpha_logs"], &["gamma_logs"]],
    },
    Boundary {
        case: "a non-matching table between two matches, both on one page",
        stored: &["alpha_logs", "beta_sales", "gamma_logs"],
        expression: "*_logs",
        page_size: 2,
        pages: &[&["alpha_logs", "gamma_logs"]],
    },
    Boundary {
        case: "the non-matching tables first in the catalog's order",
        stored: &["aaa_sales", "bbb_sales", "ccc_logs", "ddd_logs"],
        expression: "*_logs",
        page_size: 1,
        pages: &[&["ccc_logs"], &["ddd_logs"]],
    },
    Boundary {
        case: "the non-matching tables last in the catalog's order",
        stored: &["aaa_logs", "bbb_logs", "yyy_sales", "zzz_sales"],
        expression: "*_logs",
        page_size: 1,
        pages: &[&["aaa_logs"], &["bbb_logs"]],
    },
    Boundary {
        case: "matches alternating with the tables left out, a page size that divides them",
        stored: &[
            "a_logs", "b_sales", "c_logs", "d_sales", "e_logs", "f_sales",
        ],
        expression: "*_logs",
        page_size: 3,
        pages: &[&["a_logs", "c_logs", "e_logs"]],
    },
    Boundary {
        case: "matches alternating with the tables left out, a page size that does not",
        stored: &[
            "a_logs", "b_sales", "c_logs", "d_sales", "e_logs", "f_sales",
        ],
        expression: "*_logs",
        page_size: 2,
        pages: &[&["a_logs", "c_logs"], &["e_logs"]],
    },
    Boundary {
        case: "a page larger than the whole selection",
        stored: &["a_logs", "b_sales", "c_logs"],
        expression: "*_logs",
        page_size: 50,
        pages: &[&["a_logs", "c_logs"]],
    },
    Boundary {
        case: "a prefix pattern",
        stored: &["events_one", "events_two", "orders", "shipments"],
        expression: "events*",
        page_size: 1,
        pages: &[&["events_one"], &["events_two"]],
    },
    Boundary {
        case: "an exact name",
        stored: &["events_one", "events_two", "orders"],
        expression: "orders",
        page_size: 1,
        pages: &[&["orders"]],
    },
    Boundary {
        case: "a pattern that selects everything",
        stored: &["events_one", "orders", "shipments"],
        expression: "*",
        page_size: 2,
        pages: &[&["events_one", "orders"], &["shipments"]],
    },
    Boundary {
        case: "a pattern that selects nothing",
        stored: &["events_one", "orders", "shipments"],
        expression: "sales*",
        page_size: 1,
        pages: &[&[]],
    },
];

/// Create `DATABASE` holding `stored`.
async fn given_tables(router: &MultiServiceRouter, stored: &[&str]) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    for table in stored {
        ok(
            router,
            "CreateTable",
            &json!({ "DatabaseName": DATABASE, "TableInput": { "Name": table } }),
        )
        .await;
    }
}

/// A page of a filtered listing holds the next `MaxResults` MATCHING tables, and carries a
/// continuation token exactly while the selection holds one after it.
#[tokio::test]
async fn a_filtered_page_holds_the_next_matching_tables_and_nothing_else() {
    for Boundary {
        case,
        stored,
        expression,
        page_size,
        pages,
    } in BOUNDARIES
    {
        let router = emulator();
        given_tables(&router, stored).await;

        let mut token: Option<String> = None;
        let mut walked: Vec<String> = Vec::new();
        for (index, expected) in pages.iter().enumerate() {
            let mut body = json!({
                "DatabaseName": DATABASE,
                "Expression": expression,
                "MaxResults": page_size,
            });
            if let Some(cursor) = &token {
                body["NextToken"] = json!(cursor);
            }

            let answered = ok(&router, "GetTables", &body).await;
            let reported = table_names(&answered);
            assert_eq!(
                reported,
                expected
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<String>>(),
                "case {case}: page {index} must report the next matching tables, got {answered}"
            );
            assert!(
                i64::try_from(reported.len()).unwrap_or(i64::MAX) <= *page_size,
                "case {case}: page {index} must hold at most {page_size} tables, got {reported:?}"
            );
            walked.extend(reported);

            token = answered
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            assert_eq!(
                token.is_some(),
                index + 1 < pages.len(),
                "case {case}: page {index} carries a NextToken exactly while the selection has \
                 a table after it, and this walk is {} page(s) long, got {answered}",
                pages.len()
            );
        }

        // The walk reported every matching table exactly once, and nothing the pattern left
        // out: the page boundary moves records between pages, it never drops or repeats one.
        let selected: Vec<String> = pages
            .iter()
            .flat_map(|page| page.iter().map(|name| (*name).to_string()))
            .collect();
        assert_eq!(
            walked, selected,
            "case {case}: the walk must report the selection exactly once, in the catalog's \
             own order, got {walked:?}"
        );
    }
}
