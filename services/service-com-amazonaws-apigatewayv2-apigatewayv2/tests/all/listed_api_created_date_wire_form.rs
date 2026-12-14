// SPDX-License-Identifier: CC0-1.0

//! The TEXT a `GetApis` page states for an api's `createdDate`.
//!
//! RULE: a response member whose target carries `@timestampFormat("date-time")` travels on
//! this service's restJson1 wire as the RFC 3339 / ISO-8601 UTC date-time naming the instant
//! the service holds for it, stated to the MILLISECOND — the template
//! `YYYY-MM-DDTHH:MM:SS.mmmZ`, exactly three fractional-second digits and the literal `Z`
//! offset — and one record's instant reads as the SAME text on every path that reports it,
//! so enumerating resources through a list reader and reading one through its per-resource
//! reader answer one value rather than two renderings of one moment.
//!
//! `Api$CreatedDate` targets `com.amazonaws.apigatewayv2#__timestampIso8601`, which carries
//! `@timestampFormat("date-time")` (`smithy_query(query="shape",
//! shape="Api,__timestampIso8601")`), and `GetApisResponse$Items` (wire key `items`) carries
//! that same `Api` as its element — so the list path reports the member through a LIST
//! ELEMENT, which is the place a per-shape rendering is easiest to miss.
//!
//! What the rows vary, one level above any single recorded listing: the path that minted the
//! api (`CreateApi`, `ImportApi`), its protocol type (`HTTP`, `WEBSOCKET`), whether the
//! request carried the optional members, where in the page the item sits and how the page was
//! cut (unpaged, and chained at `maxResults` 1 and 2), and — in the second test — whether the
//! record was patched or re-imported after it was minted.
//!
//! `iso8601_timestamp_members.rs` pins the rule shape by shape (and the width digit for digit,
//! by rendering chosen instants through the codec); this suite pins the part that is about
//! two PATHS agreeing — the listed item against the per-api read and against the answer the
//! mint itself gave — and drives the signed HTTP request path the harness in
//! `api_lifecycle.rs` already builds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator};

/// The template this service states a `date-time` member at, written with `D` for a decimal
/// digit: a date, the `T` separator, a time of day, a fractional second of exactly three
/// digits and the `Z` offset.
const MILLISECOND_TEMPLATE: &str = "DDDD-DD-DDTDD:DD:DD.DDDZ";

/// Whether `text` states that template: the literal separators where the template has them
/// and a digit everywhere it has a `D`, so a wider (microsecond) or missing fractional second
/// fails here.
fn states_the_millisecond_template(text: &str) -> bool {
    text.len() == MILLISECOND_TEMPLATE.len()
        && text
            .bytes()
            .zip(MILLISECOND_TEMPLATE.bytes())
            .all(|(got, want)| match want {
                b'D' => got.is_ascii_digit(),
                separator => got == separator,
            })
}

/// Assert the `createdDate` of `document` is that text, and answer it.
///
/// The two ways the rule is broken are named apart: a member that is not a string at all
/// (which is what the protocol default's epoch NUMBER is) and a string stated at another
/// width or without the `Z` offset.
fn created_date(case: &str, document: &Value) -> String {
    let value = document
        .get("createdDate")
        .unwrap_or_else(|| panic!("case {case:?}: expected a createdDate, got {document}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected createdDate to be an RFC 3339 date-time string and never \
             the protocol-default epoch number, got {value}"
        )
    });
    assert!(
        states_the_millisecond_template(text),
        "case {case:?}: expected createdDate to state the instant as {MILLISECOND_TEMPLATE} \
         (exactly three fractional-second digits, closed by Z), got {text:?}"
    );
    // And the text really is a date-time, not merely digits in the right places: an
    // impossible month or second fails to parse.
    aws_smithy_types::DateTime::from_str(text, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected createdDate {text:?} to parse as a date-time: {error}")
        });
    text.to_string()
}

/// One api this suite minted: how it was minted, its id, and the `createdDate` the minting
/// response stated for it.
struct Minted {
    case: &'static str,
    api_id: String,
    created_date: String,
}

/// The OpenAPI definition the import rows carry: one path served by one HTTP-proxy
/// integration.
fn definition(title: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": title, "version": "1" },
        "paths": {
            "/items": {
                "get": {
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "GET",
                        "uri": "https://items.example.com/items"
                    }
                }
            }
        }
    })
    .to_string()
}

/// Mint one api through `method` `uri` and answer it with the instant that answer stated.
async fn mint(
    emulator: &MultiServiceRouter,
    case: &'static str,
    method: &str,
    uri: &str,
    body: Value,
    expected_status: u16,
) -> Minted {
    let (status, minted) = call(emulator, method, uri, Some(body)).await;
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected {expected_status} from the minting call, got {status} {minted}"
    );
    Minted {
        case,
        api_id: as_str(&minted, "apiId"),
        created_date: created_date(case, &minted),
    }
}

/// Every api of the account, read through `GetApis` with `uri`'s page size and chained to the
/// end, keyed by `ApiId`.
async fn enumerate(
    emulator: &MultiServiceRouter,
    label: &str,
    page_size: Option<usize>,
) -> Vec<Value> {
    let mut seen: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    // One more turn than pages are possible, so a token that never clears is caught here
    // instead of looping for ever.
    for _ in 0..32 {
        let uri = match (page_size, &token) {
            (Some(size), Some(carried)) => {
                format!("/v2/apis?maxResults={size}&nextToken={carried}")
            }
            (Some(size), None) => format!("/v2/apis?maxResults={size}"),
            (None, Some(carried)) => format!("/v2/apis?nextToken={carried}"),
            (None, None) => "/v2/apis".to_string(),
        };
        let (status, body) = call(emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from GetApis, got {status} {body}"
        );
        seen.extend(body["items"].as_array().cloned().unwrap_or_default());
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "case {label:?}: expected the page chain to end, got a NextToken {token:?} after {} items",
        seen.len()
    );
    seen
}

/// The listed item whose `ApiId` is `api_id`.
fn listed<'page>(label: &str, page: &'page [Value], api_id: &str) -> &'page Value {
    page.iter()
        .find(|item| as_str(item, "apiId") == api_id)
        .unwrap_or_else(|| panic!("case {label:?}: expected {api_id} among the listed apis"))
}

/// One api's `createdDate`, read through `GetApi`.
async fn read_created_date(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> String {
    let (status, fetched) = call(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
    );
    created_date(case, &fetched)
}

#[tokio::test]
async fn every_get_apis_item_states_the_created_date_the_api_s_own_reader_states() {
    let emulator = emulator();

    let minted = vec![
        mint(
            &emulator,
            "CreateApi, an HTTP api carrying only the required members",
            "POST",
            "/v2/apis",
            json!({ "name": "listed-minimal-http", "protocolType": "HTTP" }),
            201,
        )
        .await,
        mint(
            &emulator,
            "CreateApi, a WebSocket api",
            "POST",
            "/v2/apis",
            json!({
                "name": "listed-socket",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": "$request.body.action"
            }),
            201,
        )
        .await,
        mint(
            &emulator,
            "CreateApi, an HTTP api carrying the optional members too",
            "POST",
            "/v2/apis",
            json!({
                "name": "listed-complete-http",
                "protocolType": "HTTP",
                "description": "an api whose request carried every optional member",
                "version": "2024-01-01",
                "disableExecuteApiEndpoint": true,
                "corsConfiguration": { "allowOrigins": ["https://example.com"] },
                "tags": { "owner": "timestamps" }
            }),
            201,
        )
        .await,
        mint(
            &emulator,
            "ImportApi, an api minted from a definition document",
            "PUT",
            "/v2/apis",
            json!({ "body": definition("listed-imported") }),
            200,
        )
        .await,
    ];

    // Every page cut the rule has to hold across: the whole collection in one answer, and the
    // chain at a page size that puts each item first on a page of its own and at one that
    // pairs them up.
    for (label, page_size) in [
        ("unpaged", None),
        ("maxResults=1", Some(1_usize)),
        ("maxResults=2", Some(2)),
    ] {
        let page = enumerate(&emulator, label, page_size).await;
        assert_eq!(
            page.len(),
            minted.len(),
            "case {label:?}: expected the chain to report every minted api, got {page:?}"
        );
        for api in &minted {
            let case = format!("{}, listed {label}", api.case);
            let item = listed(&case, &page, &api.api_id);
            let on_the_list = created_date(&case, item);
            assert_eq!(
                on_the_list, api.created_date,
                "case {case:?}: expected the listed item to state the instant the minting call \
                 stated, got {on_the_list:?} against {:?}",
                api.created_date
            );
            let on_the_read = read_created_date(&emulator, &case, &api.api_id).await;
            assert_eq!(
                on_the_read, api.created_date,
                "case {case:?}: expected GetApi to state the same instant as the listing, got \
                 {on_the_read:?} against {:?}",
                api.created_date
            );
        }
    }
}

#[tokio::test]
async fn a_listed_created_date_is_the_creation_instant_across_later_writes() {
    let emulator = emulator();

    // A patched api and a re-imported one: both keep the instant they were created at, so the
    // listing restates that instant rather than re-rendering the clock of the last write.
    let patched = mint(
        &emulator,
        "CreateApi then UpdateApi",
        "POST",
        "/v2/apis",
        json!({ "name": "patched-api", "protocolType": "HTTP" }),
        201,
    )
    .await;
    let (status, updated) = call(
        &emulator,
        "PATCH",
        &format!("/v2/apis/{}", patched.api_id),
        Some(json!({ "description": "a patch keeps the creation instant" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201 from UpdateApi, got {status} {updated}",
        patched.case
    );
    assert_eq!(
        created_date(patched.case, &updated),
        patched.created_date,
        "case {:?}: expected UpdateApi to state the creation instant",
        patched.case
    );

    let imported = mint(
        &emulator,
        "ImportApi then ReimportApi",
        "PUT",
        "/v2/apis",
        json!({ "body": definition("reimported-api") }),
        200,
    )
    .await;
    let (status, reimported) = call(
        &emulator,
        "PUT",
        &format!("/v2/apis/{}", imported.api_id),
        Some(json!({ "body": definition("reimported-api-again") })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200 from ReimportApi, got {status} {reimported}",
        imported.case
    );
    assert_eq!(
        created_date(imported.case, &reimported),
        imported.created_date,
        "case {:?}: expected ReimportApi to state the creation instant",
        imported.case
    );

    let page = enumerate(&emulator, "after the later writes", None).await;
    for api in [&patched, &imported] {
        let case = format!("{}, listed after the write", api.case);
        let on_the_list = created_date(&case, listed(&case, &page, &api.api_id));
        assert_eq!(
            on_the_list, api.created_date,
            "case {case:?}: expected the listing to state the creation instant, got \
             {on_the_list:?} against {:?}",
            api.created_date
        );
    }

    // A listing is a report: asked again it states the same text, so nothing about the
    // instant is minted per read.
    let again = enumerate(&emulator, "asked again", None).await;
    assert_eq!(
        again, page,
        "expected a repeated GetApis to state what the first one did"
    );
}
