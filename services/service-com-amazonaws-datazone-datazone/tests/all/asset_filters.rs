// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for DataZone asset filters
//! (`CreateAssetFilter`/`GetAssetFilter`/`UpdateAssetFilter`/`DeleteAssetFilter`).
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router — and uses only the response body as evidence, so a handler that
//! answered from a hardcoded value instead of from the store would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `CreateAssetFilter` stores a filter under a persisted asset of a live domain and
//!    reports the VIEW its configuration defines: a column filter's
//!    `effectiveColumnNames` are the included columns the asset's schema has, a row
//!    filter's `effectiveRowFilter` is its expression as one predicate, and the other
//!    member stays absent.
//! 2. The filter is `VALID` exactly when every column it names is available in the
//!    asset's schema, and `INVALID` with an `errorMessage` naming the unavailable
//!    columns otherwise; an asset whose stored forms declare no columns constrains
//!    nothing, so a filter over it is valid.
//! 3. `GetAssetFilter` reports the stored record back, member for member, and changes
//!    nothing a later caller sees. The derived members follow the ASSET: a filter naming
//!    a column a later asset revision declares reports `VALID` from then on.
//! 4. The preconditions are refused with the operations' own modelled errors: a missing
//!    domain, asset or filter with `ResourceNotFoundException`, and a filter bigger than
//!    this emulator evaluates — nested past `MAX_ROW_FILTER_DEPTH`, holding more than
//!    `MAX_ROW_FILTER_NODES` expressions, or naming more than
//!    `MAX_INCLUDED_COLUMN_NAMES` columns — with `ValidationException`, storing nothing.
//! 5. A repeated `clientToken` returns the filter the first call created instead of a
//!    second one.
//! 6. `UpdateAssetFilter` is a PATCH: a member the request carries replaces the stored
//!    value, a member it omits leaves the stored value alone, the filter's identity is
//!    not what a PATCH changes, and the derived members follow the configuration the
//!    update left behind — so a later `GetAssetFilter` reports what the update wrote.
//! 7. `DeleteAssetFilter` removes the filter: the read, the update and a second delete
//!    all answer `ResourceNotFoundException` afterwards, and the filter beside it is
//!    untouched.
//! 8. A filter's NAME identifies it among the filters of the one asset it is a view of,
//!    so a CREATE that would give one asset two filters of a name is refused with
//!    `ConflictException` — while the same name on another asset, and the name of a filter
//!    a delete has removed, are free.
//! 9. That name is settled by the create: an UPDATE carrying a name that differs from the
//!    one the filter already holds is refused with `ValidationException` and writes
//!    nothing, while one repeating that name, or carrying none, is applied.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// The columns the fixture asset's relational-table form declares.
///
/// An asset's column schema lives in the content of a metadata form — DataZone's
/// relational table form carries a `columns` array whose entries name a `columnName` —
/// so this is the schema an asset filter over the fixture asset is judged against.
const SCHEMA_COLUMNS: [&str; 6] = [
    "order_id",
    "region",
    "amount",
    "ship_date",
    "customer_email",
    "status_code",
];

/// `FilterId`'s modelled pattern, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="FilterId").
fn is_filter_id(id: &str) -> bool {
    (1..=36).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A member of a body as a list of strings, or `None` when the member is absent.
fn strings(body: &Value, member: &str) -> Option<Vec<String>> {
    Some(
        body.get(member)?
            .as_array()?
            .iter()
            .map(|entry| entry.as_str().unwrap_or_default().to_string())
            .collect(),
    )
}

/// One asset: the domain it lives in, its id, and the filters URI of it.
struct Fixture {
    domain: String,
    /// An asset whose form declares [`SCHEMA_COLUMNS`].
    with_schema: String,
    /// An asset whose forms declare no `columns` array at all, so its schema is not
    /// known to the emulator.
    without_schema: String,
}

impl Fixture {
    /// The `CreateAssetFilter`/`ListAssetFilters` URI of one asset.
    fn filters_uri(&self, asset: &str) -> String {
        format!("/v2/domains/{}/assets/{asset}/filters", self.domain)
    }

    /// The `GetAssetFilter` URI of one filter.
    fn filter_uri(&self, asset: &str, filter: &str) -> String {
        format!(
            "/v2/domains/{}/assets/{asset}/filters/{filter}",
            self.domain
        )
    }
}

/// A settled domain, a project, and the two assets every case below filters.
async fn fixture(dz: &Emulator, domain_name: &str) -> Fixture {
    let domain = dz.available_domain(domain_name).await;
    let project = dz.project(&domain, "filter owner").await;
    let assets_uri = format!("/v2/domains/{domain}/assets");

    let columns: Vec<Value> = SCHEMA_COLUMNS
        .iter()
        .map(|name| json!({ "columnName": name, "dataType": "string" }))
        .collect();
    let schema = serde_json::to_string(&json!({ "columns": columns }))
        .expect("the form content serializes");
    let with_schema = dz
        .call(
            "POST",
            &assets_uri,
            Some(json!({
                "name": "orders",
                "typeIdentifier": "amazon.datazone.RelationalTable",
                "owningProjectIdentifier": project,
                "formsInput": [{
                    "formName": "RelationalTableForm",
                    "typeIdentifier": "amazon.datazone.RelationalTableFormType",
                    "content": schema,
                }],
            })),
        )
        .await;
    assert_eq!(
        with_schema.status, 201,
        "creating the asset with a schema: expected 201, got {} {:?}",
        with_schema.status, with_schema.body
    );

    let without_schema = dz
        .call(
            "POST",
            &assets_uri,
            Some(json!({
                "name": "unschemad",
                "typeIdentifier": "amazon.datazone.RelationalTable",
                "owningProjectIdentifier": project,
                "formsInput": [{
                    "formName": "OwnershipForm",
                    "content": "{\"owner\":\"data-eng\"}",
                }],
            })),
        )
        .await;
    assert_eq!(
        without_schema.status, 201,
        "creating the asset without a schema: expected 201, got {} {:?}",
        without_schema.status, without_schema.body
    );

    Fixture {
        domain,
        with_schema: with_schema.s("id"),
        without_schema: without_schema.s("id"),
    }
}

/// One `CreateAssetFilter` request and the view it must report back.
struct FilterCase {
    label: &'static str,
    /// Whether the filter is created on the asset that declares a schema.
    on_schema_asset: bool,
    /// The `configuration` union the request carries.
    configuration: Value,
    expect_status: &'static str,
    /// `effectiveColumnNames`, or `None` when the member must be absent.
    expect_columns: Option<Vec<&'static str>>,
    /// `effectiveRowFilter`, or `None` when the member must be absent.
    expect_row_filter: Option<&'static str>,
    /// The columns the `errorMessage` must name; empty for a valid filter, which
    /// carries no `errorMessage` at all.
    expect_missing: Vec<&'static str>,
}

/// The rows differ along what the rule generalises over: which member of the
/// configuration union is used, how many columns are named, whether the asset declares
/// a schema at all, whether a named column is in it, how deep the row filter nests, and
/// which comparison the expression makes.
fn filter_cases() -> Vec<FilterCase> {
    vec![
        FilterCase {
            label: "column filter over columns the schema has",
            on_schema_asset: true,
            configuration: json!({
                "columnConfiguration": { "includedColumnNames": ["order_id", "region"] },
            }),
            expect_status: "VALID",
            expect_columns: Some(vec!["order_id", "region"]),
            expect_row_filter: None,
            expect_missing: vec![],
        },
        FilterCase {
            label: "column filter naming every column of the schema, out of order",
            on_schema_asset: true,
            configuration: json!({
                "columnConfiguration": { "includedColumnNames": [
                    "status_code", "customer_email", "ship_date", "amount", "region", "order_id",
                ] },
            }),
            expect_status: "VALID",
            // Reported in the order the REQUEST named them, not the schema's.
            expect_columns: Some(vec![
                "status_code",
                "customer_email",
                "ship_date",
                "amount",
                "region",
                "order_id",
            ]),
            expect_row_filter: None,
            expect_missing: vec![],
        },
        FilterCase {
            label: "column filter repeating a column",
            on_schema_asset: true,
            configuration: json!({
                "columnConfiguration": { "includedColumnNames": ["amount", "amount", "region"] },
            }),
            expect_status: "VALID",
            expect_columns: Some(vec!["amount", "region"]),
            expect_row_filter: None,
            expect_missing: vec![],
        },
        FilterCase {
            label: "column filter naming one column the schema does not have",
            on_schema_asset: true,
            configuration: json!({
                "columnConfiguration": { "includedColumnNames": ["order_id", "ssn"] },
            }),
            expect_status: "INVALID",
            expect_columns: Some(vec!["order_id"]),
            expect_row_filter: None,
            expect_missing: vec!["ssn"],
        },
        FilterCase {
            label: "column filter naming only columns the schema does not have",
            on_schema_asset: true,
            configuration: json!({
                "columnConfiguration": { "includedColumnNames": ["ssn", "home_address"] },
            }),
            expect_status: "INVALID",
            expect_columns: Some(vec![]),
            expect_row_filter: None,
            expect_missing: vec!["ssn", "home_address"],
        },
        FilterCase {
            label: "column filter with no included column at all",
            on_schema_asset: true,
            configuration: json!({ "columnConfiguration": { "includedColumnNames": [] } }),
            expect_status: "VALID",
            expect_columns: Some(vec![]),
            expect_row_filter: None,
            expect_missing: vec![],
        },
        FilterCase {
            label: "column filter on an asset whose forms declare no columns",
            on_schema_asset: false,
            configuration: json!({
                "columnConfiguration": { "includedColumnNames": ["anything", "at_all"] },
            }),
            // An asset that declares no schema contradicts nothing.
            expect_status: "VALID",
            expect_columns: Some(vec!["anything", "at_all"]),
            expect_row_filter: None,
            expect_missing: vec![],
        },
        FilterCase {
            label: "row filter with one comparison over a column the schema has",
            on_schema_asset: true,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "expression": { "equalTo": {
                        "columnName": "region", "value": "us-west-2",
                    } } },
                    "sensitive": true,
                },
            }),
            expect_status: "VALID",
            expect_columns: None,
            expect_row_filter: Some("region = 'us-west-2'"),
            expect_missing: vec![],
        },
        FilterCase {
            label: "row filter with two comparisons joined by and",
            on_schema_asset: true,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "and": [
                        { "expression": { "greaterThan": {
                            "columnName": "amount", "value": "100",
                        } } },
                        { "expression": { "isNotNull": { "columnName": "ship_date" } } },
                    ] },
                    "sensitive": false,
                },
            }),
            expect_status: "VALID",
            expect_columns: None,
            expect_row_filter: Some("(amount > '100' AND ship_date IS NOT NULL)"),
            expect_missing: vec![],
        },
        FilterCase {
            label: "row filter nesting an or inside an and",
            on_schema_asset: true,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "and": [
                        { "or": [
                            { "expression": { "like": {
                                "columnName": "customer_email", "value": "%@example.com",
                            } } },
                            { "expression": { "in": {
                                "columnName": "status_code", "values": ["OPEN", "SHIPPED"],
                            } } },
                        ] },
                        { "expression": { "notEqualTo": {
                            "columnName": "region", "value": "eu-west-1",
                        } } },
                    ] },
                },
            }),
            expect_status: "VALID",
            expect_columns: None,
            expect_row_filter: Some(
                "((customer_email LIKE '%@example.com' OR status_code IN ('OPEN', 'SHIPPED')) \
                 AND region <> 'eu-west-1')",
            ),
            expect_missing: vec![],
        },
        FilterCase {
            label: "row filter with a single-member group",
            on_schema_asset: true,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "or": [
                        { "expression": { "isNull": { "columnName": "ship_date" } } },
                    ] },
                },
            }),
            expect_status: "VALID",
            expect_columns: None,
            expect_row_filter: Some("ship_date IS NULL"),
            expect_missing: vec![],
        },
        FilterCase {
            label: "row filter whose value carries a quote",
            on_schema_asset: true,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "expression": { "equalTo": {
                        "columnName": "customer_email", "value": "o'hara@example.com",
                    } } },
                },
            }),
            expect_status: "VALID",
            expect_columns: None,
            expect_row_filter: Some("customer_email = 'o''hara@example.com'"),
            expect_missing: vec![],
        },
        FilterCase {
            label: "row filter over a column the schema does not have",
            on_schema_asset: true,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "and": [
                        { "expression": { "equalTo": { "columnName": "region", "value": "us-east-1" } } },
                        { "expression": { "lessThan": { "columnName": "ssn", "value": "9" } } },
                    ] },
                },
            }),
            expect_status: "INVALID",
            expect_columns: None,
            // The predicate is still reported: it is what the filter says, whether or
            // not the asset has every column it names.
            expect_row_filter: Some("(region = 'us-east-1' AND ssn < '9')"),
            expect_missing: vec!["ssn"],
        },
        FilterCase {
            label: "row filter on an asset whose forms declare no columns",
            on_schema_asset: false,
            configuration: json!({
                "rowConfiguration": {
                    "rowFilter": { "expression": { "notLike": {
                        "columnName": "whatever", "value": "x%",
                    } } },
                },
            }),
            expect_status: "VALID",
            expect_columns: None,
            expect_row_filter: Some("whatever NOT LIKE 'x%'"),
            expect_missing: vec![],
        },
    ]
}

#[tokio::test]
async fn a_created_filter_reports_the_view_it_defines_and_is_read_back_by_get() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "asset-filter-domain").await;

    for (index, case) in filter_cases().into_iter().enumerate() {
        let asset = if case.on_schema_asset {
            fx.with_schema.clone()
        } else {
            fx.without_schema.clone()
        };
        let name = format!("view {index}");
        let created = dz
            .call(
                "POST",
                &fx.filters_uri(&asset),
                Some(json!({
                    "name": name,
                    "description": "a controlled view",
                    "configuration": case.configuration,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let id = created.s("id");
        assert!(
            is_filter_id(&id),
            "case {:?}: expected an id matching ^[a-zA-Z0-9_-]{{1,36}}$, got {id:?}",
            case.label
        );
        assert_eq!(
            created.s("assetId"),
            asset,
            "case {:?}: expected the filter on asset {asset}, got {:?}",
            case.label,
            created.body
        );
        assert_eq!(
            created.s("domainId"),
            fx.domain,
            "case {:?}: expected the filter in domain {}, got {:?}",
            case.label,
            fx.domain,
            created.body
        );
        assert_eq!(
            created.s("name"),
            name,
            "case {:?}: expected the requested name, got {:?}",
            case.label,
            created.body
        );
        assert_eq!(
            created.s("description"),
            "a controlled view",
            "case {:?}: expected the requested description, got {:?}",
            case.label,
            created.body
        );
        assert!(
            created.body.get("createdAt").is_some(),
            "case {:?}: expected a createdAt, got {:?}",
            case.label,
            created.body
        );
        assert_eq!(
            created.s("status"),
            case.expect_status,
            "case {:?}: expected status {}, got {:?}",
            case.label,
            case.expect_status,
            created.body
        );
        assert_eq!(
            strings(&created.body, "effectiveColumnNames"),
            case.expect_columns
                .as_ref()
                .map(|names| names.iter().map(|name| (*name).to_string()).collect()),
            "case {:?}: unexpected effectiveColumnNames in {:?}",
            case.label,
            created.body
        );
        assert_eq!(
            created.body.get("effectiveRowFilter").and_then(Value::as_str),
            case.expect_row_filter,
            "case {:?}: unexpected effectiveRowFilter in {:?}",
            case.label,
            created.body
        );
        let error_message = created.body.get("errorMessage").and_then(Value::as_str);
        if case.expect_missing.is_empty() {
            assert!(
                error_message.is_none(),
                "case {:?}: a valid filter carries no errorMessage, got {error_message:?}",
                case.label
            );
        } else {
            let message = error_message.unwrap_or_default();
            for missing in &case.expect_missing {
                assert!(
                    message.contains(missing),
                    "case {:?}: expected the errorMessage to name {missing:?}, got {message:?}",
                    case.label
                );
            }
            for present in SCHEMA_COLUMNS {
                assert!(
                    !message.contains(present),
                    "case {:?}: the errorMessage names the available column {present:?}: {message:?}",
                    case.label
                );
            }
        }

        // The round trip: the stored record, read back through the implemented reader.
        let read = dz.call("GET", &fx.filter_uri(&asset, &id), None).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected GetAssetFilter to answer 200, got {} {:?}",
            case.label, read.status, read.body
        );
        assert_eq!(
            read.body, created.body,
            "case {:?}: GetAssetFilter must report what CreateAssetFilter stored",
            case.label
        );
        // A read changes nothing a later caller sees.
        let again = dz.call("GET", &fx.filter_uri(&asset, &id), None).await;
        assert_eq!(
            again.body, read.body,
            "case {:?}: a second read answered differently",
            case.label
        );
    }
}

/// Every member of the modelled `RowFilterExpression` union, and the predicate it
/// renders as.
///
/// SOURCE: `smithy_query(query="shape", shape="RowFilterExpression")` — equalTo,
/// notEqualTo, greaterThan, lessThan, greaterThanOrEqualTo, lessThanOrEqualTo, isNull,
/// isNotNull, in, notIn, like, notLike. Each is exercised on a column the fixture
/// asset's schema declares, so the verdict is `VALID` for all of them.
fn expression_cases() -> Vec<(&'static str, Value, &'static str)> {
    vec![
        (
            "equalTo",
            json!({ "equalTo": { "columnName": "region", "value": "us-west-2" } }),
            "region = 'us-west-2'",
        ),
        (
            "notEqualTo",
            json!({ "notEqualTo": { "columnName": "region", "value": "us-west-2" } }),
            "region <> 'us-west-2'",
        ),
        (
            "greaterThan",
            json!({ "greaterThan": { "columnName": "amount", "value": "10" } }),
            "amount > '10'",
        ),
        (
            "lessThan",
            json!({ "lessThan": { "columnName": "amount", "value": "10" } }),
            "amount < '10'",
        ),
        (
            "greaterThanOrEqualTo",
            json!({ "greaterThanOrEqualTo": { "columnName": "amount", "value": "10" } }),
            "amount >= '10'",
        ),
        (
            "lessThanOrEqualTo",
            json!({ "lessThanOrEqualTo": { "columnName": "amount", "value": "10" } }),
            "amount <= '10'",
        ),
        (
            "isNull",
            json!({ "isNull": { "columnName": "ship_date" } }),
            "ship_date IS NULL",
        ),
        (
            "isNotNull",
            json!({ "isNotNull": { "columnName": "ship_date" } }),
            "ship_date IS NOT NULL",
        ),
        (
            "in",
            json!({ "in": { "columnName": "status_code", "values": ["OPEN"] } }),
            "status_code IN ('OPEN')",
        ),
        (
            "notIn",
            json!({ "notIn": { "columnName": "status_code", "values": ["OPEN", "CLOSED"] } }),
            "status_code NOT IN ('OPEN', 'CLOSED')",
        ),
        (
            "like",
            json!({ "like": { "columnName": "customer_email", "value": "a%" } }),
            "customer_email LIKE 'a%'",
        ),
        (
            "notLike",
            json!({ "notLike": { "columnName": "customer_email", "value": "a%" } }),
            "customer_email NOT LIKE 'a%'",
        ),
    ]
}

#[tokio::test]
async fn every_row_filter_expression_renders_as_one_predicate() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "row-filter-domain").await;

    for (index, (label, expression, predicate)) in expression_cases().into_iter().enumerate() {
        let created = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({
                    "name": format!("rows {index}"),
                    "configuration": { "rowConfiguration": {
                        "rowFilter": { "expression": expression },
                    } },
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {label:?}: expected 201, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.s("effectiveRowFilter"),
            predicate,
            "case {label:?}: unexpected effectiveRowFilter in {:?}",
            created.body
        );
        assert_eq!(
            created.s("status"),
            "VALID",
            "case {label:?}: every column named is in the schema, so the filter is valid: {:?}",
            created.body
        );
        assert!(
            created.body.get("effectiveColumnNames").is_none(),
            "case {label:?}: a row filter names no columns, got {:?}",
            created.body.get("effectiveColumnNames")
        );
    }
}

#[tokio::test]
async fn a_filter_needs_a_live_domain_an_asset_and_its_own_id() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-precondition-domain").await;
    let configuration = json!({
        "columnConfiguration": { "includedColumnNames": ["order_id"] },
    });

    // A domain nothing created: a permission is held ON a domain, so the caller holds
    // none there and authorization decides the create before any lookup.
    let no_domain = dz
        .call(
            "POST",
            "/v2/domains/dzd_00000000000000000000/assets/aaaaaaaaaa/filters",
            Some(json!({ "name": "view", "configuration": configuration })),
        )
        .await;
    assert_eq!(
        (
            no_domain.status,
            no_domain.error_code.as_str(),
            no_domain.s("message")
        ),
        (
            403,
            "AccessDeniedException",
            "User is not permitted to perform operation: CreateAssetFilter".to_string()
        ),
        "a filter in a domain nothing created: got {} {:?}",
        no_domain.status,
        no_domain.body
    );

    // An asset nothing created, in a domain that exists.
    let no_asset = dz
        .call(
            "POST",
            &fx.filters_uri("deadbeef"),
            Some(json!({ "name": "view", "configuration": configuration.clone() })),
        )
        .await;
    assert_eq!(
        (no_asset.status, no_asset.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "a filter on an asset nothing created: got {} {:?}",
        no_asset.status,
        no_asset.body
    );

    // A filter id nothing created, on an asset that exists.
    let no_filter = dz
        .call("GET", &fx.filter_uri(&fx.with_schema, "deadbeef"), None)
        .await;
    assert_eq!(
        (no_filter.status, no_filter.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "reading a filter nothing created: got {} {:?}",
        no_filter.status,
        no_filter.body
    );

    // A filter of one asset is not a filter of another.
    let created = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({ "name": "scoped view", "configuration": configuration })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the scoped filter: expected 201, got {} {:?}",
        created.status, created.body
    );
    let elsewhere = dz
        .call(
            "GET",
            &fx.filter_uri(&fx.without_schema, &created.s("id")),
            None,
        )
        .await;
    assert_eq!(
        (elsewhere.status, elsewhere.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "a filter read through another asset: got {} {:?}",
        elsewhere.status,
        elsewhere.body
    );

    // A row filter nested deeper than this emulator evaluates is refused, not stored.
    // The bound itself is the service's own `MAX_ROW_FILTER_DEPTH`, so the case cannot
    // drift from the handler's rule; one level past it is what must be refused.
    let mut deep = json!({ "expression": { "isNull": { "columnName": "region" } } });
    for _ in 0..service_com_amazonaws_datazone_datazone::state::MAX_ROW_FILTER_DEPTH {
        deep = json!({ "and": [deep] });
    }
    let too_deep = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({
                "name": "deep view",
                "configuration": { "rowConfiguration": { "rowFilter": deep } },
            })),
        )
        .await;
    assert_eq!(
        (too_deep.status, too_deep.error_code.as_str()),
        (400, "ValidationException"),
        "a row filter nested past the bound: got {} {:?}",
        too_deep.status,
        too_deep.body
    );

    // A row filter with MORE EXPRESSIONS than this emulator evaluates is refused too:
    // nesting is only one of the two dimensions a request can grow in, and a single
    // shallow `and` group can carry any number of members. The bound is the service's
    // own `MAX_ROW_FILTER_NODES`, so the case cannot drift from the handler's rule.
    let members: Vec<Value> = (0..=service_com_amazonaws_datazone_datazone::state::MAX_ROW_FILTER_NODES)
        .map(|index| json!({ "expression": { "isNull": { "columnName": format!("c{index}") } } }))
        .collect();
    let too_wide = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({
                "name": "wide view",
                "configuration": { "rowConfiguration": { "rowFilter": { "and": members } } },
            })),
        )
        .await;
    assert_eq!(
        (too_wide.status, too_wide.error_code.as_str()),
        (400, "ValidationException"),
        "a row filter holding more expressions than the bound: got {} {:?}",
        too_wide.status,
        too_wide.body
    );

    // And a column filter naming more columns than this emulator evaluates.
    let names: Vec<Value> = (0
        ..=service_com_amazonaws_datazone_datazone::state::MAX_INCLUDED_COLUMN_NAMES)
        .map(|index| json!(format!("c{index}")))
        .collect();
    let too_many = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({
                "name": "many columns",
                "configuration": { "columnConfiguration": { "includedColumnNames": names } },
            })),
        )
        .await;
    assert_eq!(
        (too_many.status, too_many.error_code.as_str()),
        (400, "ValidationException"),
        "a column filter naming more columns than the bound: got {} {:?}",
        too_many.status,
        too_many.body
    );

    // Each refusal left nothing behind: the asset still takes a filter, and the
    // refusals above were not stored as one.
    let accepted = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({
                "name": "after refusals",
                "configuration": { "columnConfiguration": { "includedColumnNames": ["region"] } },
            })),
        )
        .await;
    assert_eq!(
        accepted.status, 201,
        "a filter inside every bound: expected 201, got {} {:?}",
        accepted.status, accepted.body
    );
}

#[tokio::test]
async fn a_filter_follows_the_schema_of_the_asset_it_views() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-revision-domain").await;

    // A filter naming a column the asset does not have yet.
    let created = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({
                "name": "pending view",
                "configuration": { "columnConfiguration": {
                    "includedColumnNames": ["region", "settled_at"],
                } },
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the filter: expected 201, got {} {:?}",
        created.status, created.body
    );
    let filter = created.s("id");
    assert_eq!(
        created.s("status"),
        "INVALID",
        "a filter naming a column the asset lacks is invalid: {:?}",
        created.body
    );
    assert_eq!(
        strings(&created.body, "effectiveColumnNames"),
        Some(vec!["region".to_string()]),
        "only the column the asset has is effective: {:?}",
        created.body
    );

    // A new revision of the asset declares that column, so the SAME filter is now
    // satisfied by the asset.
    let columns: Vec<Value> = SCHEMA_COLUMNS
        .iter()
        .chain(["settled_at"].iter())
        .map(|name| json!({ "columnName": name, "dataType": "string" }))
        .collect();
    let schema = serde_json::to_string(&json!({ "columns": columns }))
        .expect("the form content serializes");
    let revision = dz
        .call(
            "POST",
            &format!(
                "/v2/domains/{}/assets/{}/revisions",
                fx.domain, fx.with_schema
            ),
            Some(json!({
                "name": "orders",
                "formsInput": [{
                    "formName": "RelationalTableForm",
                    "typeIdentifier": "amazon.datazone.RelationalTableFormType",
                    "content": schema,
                }],
            })),
        )
        .await;
    assert_eq!(
        revision.status, 200,
        "recording the asset revision: expected 200, got {} {:?}",
        revision.status, revision.body
    );

    let read = dz
        .call("GET", &fx.filter_uri(&fx.with_schema, &filter), None)
        .await;
    assert_eq!(
        read.s("status"),
        "VALID",
        "a filter whose columns the asset now declares is valid: {:?}",
        read.body
    );
    assert_eq!(
        strings(&read.body, "effectiveColumnNames"),
        Some(vec!["region".to_string(), "settled_at".to_string()]),
        "every included column is effective once the asset declares it: {:?}",
        read.body
    );
    assert!(
        read.body.get("errorMessage").is_none(),
        "a valid filter carries no errorMessage, got {:?}",
        read.body.get("errorMessage")
    );
    assert_eq!(
        read.s("id"),
        filter,
        "the filter was re-evaluated, not replaced: {:?}",
        read.body
    );
}

#[tokio::test]
async fn a_repeated_client_token_returns_the_first_filter() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-idempotency-domain").await;
    let body = json!({
        "name": "token view",
        "clientToken": "a-caller-chosen-token",
        "configuration": { "columnConfiguration": { "includedColumnNames": ["amount"] } },
    });

    let first = dz
        .call("POST", &fx.filters_uri(&fx.with_schema), Some(body.clone()))
        .await;
    assert_eq!(
        first.status, 201,
        "the first create: expected 201, got {} {:?}",
        first.status, first.body
    );
    let repeat = dz
        .call("POST", &fx.filters_uri(&fx.with_schema), Some(body))
        .await;
    assert_eq!(
        repeat.body, first.body,
        "a repeated clientToken must answer with the filter the first call created"
    );

    // The same token on ANOTHER asset is another filter: the token is scoped to the
    // asset the filter hangs off.
    let elsewhere = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.without_schema),
            Some(json!({
                "name": "token view",
                "clientToken": "a-caller-chosen-token",
                "configuration": { "columnConfiguration": { "includedColumnNames": ["amount"] } },
            })),
        )
        .await;
    assert_eq!(
        elsewhere.status, 201,
        "the same token on another asset: expected 201, got {} {:?}",
        elsewhere.status, elsewhere.body
    );
    assert_ne!(
        elsewhere.s("id"),
        first.s("id"),
        "the same token on another asset must create that asset's own filter"
    );
}

/// The `ResourceNotFoundException` message the service answers for an asset filter it
/// cannot find: a fixed sentence naming no identifier at all
/// (`crate::state::ASSET_FILTER_NOT_FOUND_MESSAGE`).
const FILTER_NOT_FOUND: &str = "filter entity not found";

/// The `ConflictException` message a filter write that would give one asset two filters of
/// the same name is refused with, as the service words it: fixed text with the requested
/// NAME interpolated (`crate::state::filter_name_conflict_message`).
fn name_conflict_message(name: &str) -> String {
    format!("Filter: {name} already exists for this asset, please use another name.")
}

/// The stand-in a case's PATCH carries where it means "the name this filter already
/// holds": each case creates its own filter under a name carrying the case's index, so the
/// loop substitutes that name before the request goes out.
const STORED_NAME: &str = "<the name the filter already holds>";

/// One `UpdateAssetFilter` request over a filter created as a column filter over
/// [`SCHEMA_COLUMNS`]`[0..2]` named `"the original view"` and described as `"the original
/// description"`.
struct UpdateCase {
    label: &'static str,
    /// The PATCH body, which carries only the members the case is about.
    patch: Value,
    /// The name the filter must carry afterwards, or `None` when the case expects the
    /// name the create gave it (each case creates its own filter, so that name carries
    /// the case's index).
    expect_name: Option<&'static str>,
    /// What its `description` must be afterwards, or `None` for a member that must stay
    /// absent (no case here clears one: the operation models no way to).
    expect_description: Option<&'static str>,
    /// The `effectiveColumnNames` the updated filter must report, or `None` for the
    /// member staying absent (a row filter names no columns).
    expect_columns: Option<Vec<&'static str>>,
    /// The `effectiveRowFilter` it must report, or `None` for a column filter.
    expect_row_filter: Option<&'static str>,
    /// The `FilterStatus` the updated configuration earns against the asset's schema.
    expect_status: &'static str,
}

/// The rows differ along what the rule generalises over: WHICH members the PATCH carries
/// (one, two, all three, none at all), whether the configuration narrows or widens the
/// column list, whether it switches the `AssetFilterConfiguration` arm the filter uses,
/// and whether what it now names is available in the asset's schema.
fn update_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            label: "a description alone",
            patch: json!({ "description": "re-documented" }),
            expect_name: None,
            expect_description: Some("re-documented"),
            expect_columns: Some(vec!["order_id", "region"]),
            expect_row_filter: None,
            expect_status: "VALID",
        },
        UpdateCase {
            label: "the name the filter already carries, alone",
            // A name the update may carry is the one the filter holds: it asks for no
            // change to the name, so it is applied rather than refused.
            patch: json!({ "name": STORED_NAME }),
            expect_name: None,
            expect_description: Some("the original description"),
            expect_columns: Some(vec!["order_id", "region"]),
            expect_row_filter: None,
            expect_status: "VALID",
        },
        UpdateCase {
            label: "a narrower column list alone",
            patch: json!({
                "configuration": { "columnConfiguration": { "includedColumnNames": ["order_id"] } },
            }),
            expect_name: None,
            expect_description: Some("the original description"),
            expect_columns: Some(vec!["order_id"]),
            expect_row_filter: None,
            expect_status: "VALID",
        },
        UpdateCase {
            label: "a wider column list and a new description",
            patch: json!({
                "description": "every column",
                "configuration": {
                    "columnConfiguration": { "includedColumnNames": SCHEMA_COLUMNS },
                },
            }),
            expect_name: None,
            expect_description: Some("every column"),
            expect_columns: Some(SCHEMA_COLUMNS.to_vec()),
            expect_row_filter: None,
            expect_status: "VALID",
        },
        UpdateCase {
            label: "an empty column list",
            patch: json!({
                "configuration": { "columnConfiguration": { "includedColumnNames": [] } },
            }),
            expect_name: None,
            expect_description: Some("the original description"),
            expect_columns: Some(vec![]),
            expect_row_filter: None,
            expect_status: "VALID",
        },
        UpdateCase {
            label: "a column list naming every column of the schema, out of order",
            patch: json!({
                "configuration": {
                    "columnConfiguration": {
                        "includedColumnNames": ["status_code", "order_id", "customer_email"],
                    },
                },
            }),
            expect_name: None,
            expect_description: Some("the original description"),
            // Reported in the order the request named them.
            expect_columns: Some(vec!["status_code", "order_id", "customer_email"]),
            expect_row_filter: None,
            expect_status: "VALID",
        },
        UpdateCase {
            label: "the other arm of the configuration union, with the stored name and a \
                    description",
            patch: json!({
                "name": STORED_NAME,
                "description": "a row view",
                "configuration": {
                    "rowConfiguration": {
                        "rowFilter": {
                            "expression": { "greaterThan": { "columnName": "amount", "value": "100" } },
                        },
                    },
                },
            }),
            expect_name: None,
            expect_description: Some("a row view"),
            expect_columns: None,
            expect_row_filter: Some("amount > '100'"),
            expect_status: "VALID",
        },
        UpdateCase {
            label: "a request carrying no member at all",
            patch: json!({}),
            expect_name: None,
            expect_description: Some("the original description"),
            expect_columns: Some(vec!["order_id", "region"]),
            expect_row_filter: None,
            expect_status: "VALID",
        },
    ]
}

#[tokio::test]
async fn an_update_is_what_a_later_read_of_the_filter_reports() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-update-domain").await;

    for (index, case) in update_cases().into_iter().enumerate() {
        // A filter of its own per case, so one case's write cannot stand in for another's
        // — and a name of its own, since a name is unique among an asset's filters.
        let name = format!("the original view {index}");
        let created = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({
                    "name": name,
                    "description": "the original description",
                    "configuration": {
                        "columnConfiguration": { "includedColumnNames": ["order_id", "region"] },
                    },
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the filter: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let id = created.s("id");
        let uri = fx.filter_uri(&fx.with_schema, &id);

        let mut patch = case.patch.clone();
        if patch.get("name").and_then(Value::as_str) == Some(STORED_NAME) {
            patch["name"] = json!(name);
        }
        let updated = dz.call("PATCH", &uri, Some(patch.clone())).await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200, got {} {:?}",
            case.label, updated.status, updated.body
        );
        // The update addresses the filter the create made: its identity and the asset,
        // domain and creation instant it belongs to are not what a PATCH changes.
        assert_eq!(
            (
                updated.s("id"),
                updated.s("assetId"),
                updated.s("domainId"),
                updated.body.get("createdAt").cloned()
            ),
            (
                id.clone(),
                fx.with_schema.clone(),
                fx.domain.clone(),
                created.body.get("createdAt").cloned()
            ),
            "case {:?}: a PATCH must keep the filter's identity, got {:?}",
            case.label,
            updated.body
        );
        // A member the request carried replaces the stored value; one it omitted leaves
        // the stored value alone.
        assert_eq!(
            updated.s("name"),
            case.expect_name.unwrap_or(name.as_str()),
            "case {:?}: unexpected name in {:?}",
            case.label,
            updated.body
        );
        assert_eq!(
            updated.body.get("description").and_then(Value::as_str),
            case.expect_description,
            "case {:?}: unexpected description in {:?}",
            case.label,
            updated.body
        );
        // The derived members follow the configuration this call left behind, so a
        // client that narrowed the filter is told what the narrowed filter exposes.
        assert_eq!(
            strings(&updated.body, "effectiveColumnNames"),
            case.expect_columns
                .as_ref()
                .map(|names| names.iter().map(|name| (*name).to_string()).collect()),
            "case {:?}: unexpected effectiveColumnNames in {:?}",
            case.label,
            updated.body
        );
        assert_eq!(
            updated.body.get("effectiveRowFilter").and_then(Value::as_str),
            case.expect_row_filter,
            "case {:?}: unexpected effectiveRowFilter in {:?}",
            case.label,
            updated.body
        );
        assert_eq!(
            updated.s("status"),
            case.expect_status,
            "case {:?}: unexpected status in {:?}",
            case.label,
            updated.body
        );

        // READ AFTER WRITE: the reader answers from what the update persisted, member
        // for member — including the `configuration` as the request set it.
        let read = dz.call("GET", &uri, None).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: reading the updated filter: expected 200, got {} {:?}",
            case.label, read.status, read.body
        );
        assert_eq!(
            read.body, updated.body,
            "case {:?}: the read must report what the update stored",
            case.label
        );
        if let Some(configuration) = case.patch.get("configuration") {
            // The arm the PATCH set, as stored: the members it carried come back
            // verbatim, beside any the model defaults (`RowFilterConfiguration.sensitive`
            // defaults to true, smithy_query shape="RowFilterConfiguration").
            let stored = read.body.get("configuration").unwrap_or(&Value::Null);
            for (arm, member) in [
                ("columnConfiguration", "includedColumnNames"),
                ("rowConfiguration", "rowFilter"),
            ] {
                if let Some(asked) = configuration.get(arm).and_then(|arm| arm.get(member)) {
                    assert_eq!(
                        stored.get(arm).and_then(|arm| arm.get(member)),
                        Some(asked),
                        "case {:?}: the stored {arm}.{member} must be the one the PATCH \
                         carried, got {stored:?}",
                        case.label
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn an_update_needs_a_live_domain_an_asset_and_its_own_filter() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-update-refusal-domain").await;
    let patch = json!({ "description": "would be applied" });

    let created = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({
                "name": "untouched view",
                "description": "as created",
                "configuration": { "columnConfiguration": { "includedColumnNames": ["region"] } },
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the filter: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");

    // (label, URI, status, wire code)
    let cases: Vec<(&str, String, u16, &str)> = vec![
        (
            // A permission is held ON a domain, so a caller holds none where the store
            // serves no domain: the denial comes before any lookup.
            "a domain nothing created",
            format!(
                "/v2/domains/dzd_00000000000000000000/assets/{}/filters/{id}",
                fx.with_schema
            ),
            403,
            "AccessDeniedException",
        ),
        (
            "an asset nothing created",
            format!("/v2/domains/{}/assets/deadbeef/filters/{id}", fx.domain),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a filter id nothing created",
            fx.filter_uri(&fx.with_schema, "deadbeef"),
            404,
            "ResourceNotFoundException",
        ),
        (
            // The filter belongs to one asset, so it is not addressable through another.
            "the filter of another asset",
            fx.filter_uri(&fx.without_schema, &id),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a filter id outside the modelled pattern",
            fx.filter_uri(&fx.with_schema, "not.a.filter"),
            400,
            "ValidationException",
        ),
    ];

    for (label, uri, status, code) in cases {
        let answer = dz.call("PATCH", &uri, Some(patch.clone())).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, code),
            "case {label:?}: expected {status} {code}, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // A configuration bigger than this emulator evaluates is refused by the same rule a
    // create is, and stores nothing: the bound is the service's own constant, so the case
    // cannot drift from the handler's rule.
    let too_many: Vec<String> = (0
        ..=service_com_amazonaws_datazone_datazone::state::MAX_INCLUDED_COLUMN_NAMES)
        .map(|index| format!("c{index}"))
        .collect();
    let refused = dz
        .call(
            "PATCH",
            &fx.filter_uri(&fx.with_schema, &id),
            Some(json!({
                "configuration": { "columnConfiguration": { "includedColumnNames": too_many } },
            })),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (400, "ValidationException"),
        "a column list past the bound: got {} {:?}",
        refused.status,
        refused.body
    );

    // "The asset must contain the columns being referenced in the update. If applying a
    // row filter, ensure the column referenced in the expression exists in the asset
    // schema" (smithy_query query="doc" shape="UpdateAssetFilter"): each row names a
    // column the fixture asset's schema does not declare, through either arm of the
    // configuration union.
    let unavailable: Vec<(&str, Value)> = vec![
        (
            "a column list naming one column the schema does not have",
            json!({ "columnConfiguration": { "includedColumnNames": ["order_id", "ssn"] } }),
        ),
        (
            "a column list naming only columns the schema does not have",
            json!({ "columnConfiguration": { "includedColumnNames": ["ssn"] } }),
        ),
        (
            "a row filter over a column the schema does not have",
            json!({
                "rowConfiguration": {
                    "rowFilter": {
                        "expression": { "isNull": { "columnName": "ssn" } },
                    },
                },
            }),
        ),
    ];
    for (index, (label, configuration)) in unavailable.into_iter().enumerate() {
        let answer = dz
            .call(
                "PATCH",
                &fx.filter_uri(&fx.with_schema, &id),
                Some(json!({ "configuration": configuration.clone() })),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected the modelled refusal, got {} {:?}",
            answer.status,
            answer.body
        );
        assert!(
            answer.s("message").contains("ssn"),
            "case {label:?}: the refusal must name the column the asset does not have, \
             got {:?}",
            answer.s("message")
        );
        for present in SCHEMA_COLUMNS {
            assert!(
                !answer.s("message").contains(present),
                "case {label:?}: the refusal names the available column {present:?}: {:?}",
                answer.s("message")
            );
        }

        // An asset whose stored forms declare no schema at all says nothing about its
        // columns, so the SAME configuration is accepted there: the refusal is the
        // asset's schema contradicting the update, not a list of allowed names.
        let unconstrained = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.without_schema),
                Some(json!({
                    "name": format!("unconstrained {index}"),
                    "configuration": { "columnConfiguration": { "includedColumnNames": ["ssn"] } },
                })),
            )
            .await;
        assert_eq!(
            unconstrained.status, 201,
            "case {label:?}: creating the filter on the schemaless asset: expected 201, \
             got {} {:?}",
            unconstrained.status, unconstrained.body
        );
        let accepted = dz
            .call(
                "PATCH",
                &fx.filter_uri(&fx.without_schema, &unconstrained.s("id")),
                Some(json!({ "configuration": configuration })),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {label:?}: an asset declaring no schema constrains nothing: expected \
             200, got {} {:?}",
            accepted.status, accepted.body
        );
    }

    // Every refusal above wrote nothing: the filter still reads back as it was created.
    let survivor = dz
        .call("GET", &fx.filter_uri(&fx.with_schema, &id), None)
        .await;
    assert_eq!(
        survivor.body, created.body,
        "a refused update must store nothing, got {:?}",
        survivor.body
    );
}

#[tokio::test]
async fn a_deleted_filter_is_as_absent_as_one_nothing_created() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-delete-domain").await;

    // The rows differ along the configuration the deleted filter carried: the rule is
    // about the filter being REMOVED, not about what it selected.
    let configurations: Vec<(&str, Value)> = vec![
        (
            "a column filter over the schema",
            json!({ "columnConfiguration": { "includedColumnNames": ["order_id", "region"] } }),
        ),
        (
            "a column filter naming no column",
            json!({ "columnConfiguration": { "includedColumnNames": [] } }),
        ),
        (
            "a row filter over a group of expressions",
            json!({
                "rowConfiguration": {
                    "rowFilter": { "or": [
                        { "expression": { "isNull": { "columnName": "ship_date" } } },
                        { "expression": { "in": { "columnName": "region", "values": ["us-west-2"] } } },
                    ] },
                },
            }),
        ),
    ];

    for (index, (label, configuration)) in configurations.into_iter().enumerate() {
        // A second filter on the same asset, which every delete below must leave alone.
        let bystander = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({
                    "name": format!("bystander {index}"),
                    "configuration": { "columnConfiguration": { "includedColumnNames": ["amount"] } },
                })),
            )
            .await;
        assert_eq!(
            bystander.status, 201,
            "case {label:?}: creating the bystander filter: expected 201, got {} {:?}",
            bystander.status, bystander.body
        );
        let created = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({
                    "name": format!("doomed {index}"),
                    "configuration": configuration,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {label:?}: creating the filter: expected 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");
        let uri = fx.filter_uri(&fx.with_schema, &id);

        // It is readable before the delete, so the miss afterwards is the delete's doing.
        let before = dz.call("GET", &uri, None).await;
        assert_eq!(
            before.status, 200,
            "case {label:?}: the filter must read before the delete, got {} {:?}",
            before.status, before.body
        );

        let deleted = dz.call("DELETE", &uri, None).await;
        assert_eq!(
            deleted.status, 204,
            "case {label:?}: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );
        // `DeleteAssetFilter` has no output members (smithy_query
        // operation="DeleteAssetFilter"), so a 204 carries nothing.
        assert!(
            deleted.body == Value::Null || deleted.body == json!({}),
            "case {label:?}: a 204 must carry no members, got {:?}",
            deleted.body
        );

        // The read, the update and a second delete all answer the modelled miss, with the
        // service's own fixed sentence and never the identifier the caller sent.
        let gone = dz.call("GET", &uri, None).await;
        assert_eq!(
            (gone.status, gone.error_code.as_str(), gone.s("message")),
            (
                404,
                "ResourceNotFoundException",
                FILTER_NOT_FOUND.to_string()
            ),
            "case {label:?}: reading a deleted filter, got {} {:?}",
            gone.status,
            gone.body
        );
        assert!(
            !gone.s("message").contains(&id),
            "case {label:?}: a not-found message must not echo the identifier, got {:?}",
            gone.s("message")
        );
        let updated = dz
            .call("PATCH", &uri, Some(json!({ "description": "too late" })))
            .await;
        assert_eq!(
            (updated.status, updated.error_code.as_str(), updated.s("message")),
            (
                404,
                "ResourceNotFoundException",
                FILTER_NOT_FOUND.to_string()
            ),
            "case {label:?}: updating a deleted filter, got {} {:?}",
            updated.status,
            updated.body
        );
        let again = dz.call("DELETE", &uri, None).await;
        assert_eq!(
            (again.status, again.error_code.as_str(), again.s("message")),
            (
                404,
                "ResourceNotFoundException",
                FILTER_NOT_FOUND.to_string()
            ),
            "case {label:?}: a repeated delete, got {} {:?}",
            again.status,
            again.body
        );

        // The filter beside it is untouched, so the delete took one entry and not the map.
        let survivor = dz
            .call("GET", &fx.filter_uri(&fx.with_schema, &bystander.s("id")), None)
            .await;
        assert_eq!(
            survivor.body, bystander.body,
            "case {label:?}: the filter beside the deleted one must survive, got {:?}",
            survivor.body
        );
    }
}

#[tokio::test]
async fn a_filters_name_is_unique_among_the_filters_of_its_asset() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-name-conflict-domain").await;
    let configuration = json!({
        "columnConfiguration": { "includedColumnNames": ["order_id"] },
    });

    // One row per form `FilterName`'s modelled pattern `^[\w -]+$` and length 1..64
    // admit (smithy_query shape="FilterName"): a word, a name with spaces, hyphens and
    // underscores, digits, a single character, and the longest name the model allows.
    let names: Vec<(&str, String)> = vec![
        ("one word", "orders".to_string()),
        ("spaces", "orders with amounts".to_string()),
        ("hyphens and underscores", "orders-with_amounts".to_string()),
        ("digits", "view 2024".to_string()),
        ("the shortest name the model admits", "v".to_string()),
        ("the longest name the model admits", "n".repeat(64)),
    ];

    for (label, name) in names {
        let first = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({ "name": name, "configuration": configuration })),
            )
            .await;
        assert_eq!(
            first.status, 201,
            "case {label:?}: the first filter of that name: expected 201, got {} {:?}",
            first.status, first.body
        );

        // A second filter asking for the same name on the SAME asset collides, whatever
        // its configuration is.
        let clash = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({
                    "name": name,
                    "configuration": {
                        "rowConfiguration": {
                            "rowFilter": {
                                "expression": { "isNotNull": { "columnName": "region" } },
                            },
                        },
                    },
                })),
            )
            .await;
        assert_eq!(
            (clash.status, clash.error_code.as_str(), clash.s("message")),
            (409, "ConflictException", name_conflict_message(&name)),
            "case {label:?}: a duplicate name must be refused, got {} {:?}",
            clash.status,
            clash.body
        );

        // The SAME name on another asset is another namespace: a filter's name
        // identifies it among the filters of the one asset it is a view of.
        let elsewhere = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.without_schema),
                Some(json!({ "name": name, "configuration": configuration })),
            )
            .await;
        assert_eq!(
            elsewhere.status, 201,
            "case {label:?}: the same name on another asset: expected 201, got {} {:?}",
            elsewhere.status, elsewhere.body
        );

        // And the name is free again once the filter holding it is deleted.
        let deleted = dz
            .call(
                "DELETE",
                &fx.filter_uri(&fx.with_schema, &first.s("id")),
                None,
            )
            .await;
        assert_eq!(
            deleted.status, 204,
            "case {label:?}: deleting the filter: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );
        let reused = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({ "name": name, "configuration": configuration })),
            )
            .await;
        assert_eq!(
            reused.status, 201,
            "case {label:?}: the name must be free after the delete, got {} {:?}",
            reused.status, reused.body
        );
    }

    // An UPDATE cannot reach that rule at all: the filter's name is settled by the create,
    // so a name differing from the one the filter already holds — a name another filter of
    // the asset holds among them — is refused as a bad request and nothing is written. The
    // table of that rule is `an_asset_filters_name_cannot_be_changed_by_an_update`.
}

/// The `ValidationException` message an update that would change a filter's name is refused
/// with, as the service words it: fixed text with no variable part
/// (`crate::state::ASSET_FILTER_NAME_IMMUTABLE_MESSAGE`).
fn name_immutable_message() -> String {
    service_com_amazonaws_datazone_datazone::state::ASSET_FILTER_NAME_IMMUTABLE_MESSAGE.to_string()
}

#[tokio::test]
async fn an_asset_filters_name_cannot_be_changed_by_an_update() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "filter-name-immutable-domain").await;
    let configuration = json!({
        "columnConfiguration": { "includedColumnNames": ["order_id"] },
    });
    // The name the filter under test holds, and a name ANOTHER filter of the same asset
    // holds, so a case can ask for both a free name and a taken one.
    let held = "the kept name";
    let taken = "a name next door";
    let neighbour = dz
        .call(
            "POST",
            &fx.filters_uri(&fx.with_schema),
            Some(json!({ "name": taken, "configuration": configuration })),
        )
        .await;
    assert_eq!(
        neighbour.status, 201,
        "creating the neighbouring filter: expected 201, got {} {:?}",
        neighbour.status, neighbour.body
    );

    // The rows differ along what the rule generalises over: whether the request carries a
    // name at all, and HOW the name it carries differs from the stored one — not at all,
    // only in case, only in trailing space, wholly, or by being the name another filter of
    // the asset already holds. Every name here satisfies `FilterName`'s modelled pattern
    // `^[\w -]+$` and length 1..64 (smithy_query shape="FilterName"), so what is asserted
    // is this rule and not a boundary refusal.
    let rows: Vec<(&str, Value, u16)> = vec![
        ("no name member at all", json!({}), 200),
        ("the name the filter already holds", json!({ "name": held }), 200),
        (
            "the same name in another case",
            json!({ "name": "The Kept Name" }),
            400,
        ),
        (
            "the same name with a trailing space",
            json!({ "name": "the kept name " }),
            400,
        ),
        ("a wholly different name", json!({ "name": "renamed" }), 400),
        (
            "the name another filter of the asset holds",
            json!({ "name": taken }),
            400,
        ),
        (
            "a different name beside a configuration the update would otherwise apply",
            json!({
                "name": "renamed with a new view",
                "configuration": {
                    "columnConfiguration": { "includedColumnNames": ["region"] },
                },
            }),
            400,
        ),
    ];

    for (label, patch, expected) in rows {
        // A filter of its own per case, so one case's write cannot stand in for another's.
        let created = dz
            .call(
                "POST",
                &fx.filters_uri(&fx.with_schema),
                Some(json!({
                    "name": held,
                    "description": "as created",
                    "configuration": configuration,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {label:?}: creating the filter: expected 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");
        let uri = fx.filter_uri(&fx.with_schema, &id);

        let patched = dz.call("PATCH", &uri, Some(patch.clone())).await;
        assert_eq!(
            patched.status, expected,
            "case {label:?}: patching {patch:?}: expected {expected}, got {} {:?}",
            patched.status, patched.body
        );
        if expected == 400 {
            assert_eq!(
                (patched.error_code.as_str(), patched.s("message")),
                ("ValidationException", name_immutable_message()),
                "case {label:?}: expected the immutable-name refusal, got {} {:?}",
                patched.status,
                patched.body
            );
        }
        // Whatever the answer, the stored filter still carries the name the create gave it,
        // and a refused update wrote no part of the request at all — not even the
        // configuration it carried beside the name.
        let read = dz.call("GET", &uri, None).await;
        let expected_columns = if expected == 200 {
            patch
                .get("configuration")
                .and_then(|c| c.get("columnConfiguration"))
                .and_then(|c| c.get("includedColumnNames"))
                .cloned()
                .unwrap_or(json!(["order_id"]))
        } else {
            json!(["order_id"])
        };
        assert_eq!(
            (
                read.status,
                read.s("name"),
                read.body.get("effectiveColumnNames").cloned()
            ),
            (200, held.to_string(), Some(expected_columns.clone())),
            "case {label:?}: expected the filter to read back as {held:?} over \
             {expected_columns:?}, got {} {:?}",
            read.status,
            read.body
        );
        let deleted = dz.call("DELETE", &uri, None).await;
        assert_eq!(
            deleted.status, 204,
            "case {label:?}: clearing the filter: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );
    }

    // And the neighbour never lost its own name to any of those refusals.
    let neighbour_read = dz
        .call("GET", &fx.filter_uri(&fx.with_schema, &neighbour.s("id")), None)
        .await;
    assert_eq!(
        (neighbour_read.status, neighbour_read.s("name").as_str()),
        (200, taken),
        "the neighbouring filter must keep its name, got {} {:?}",
        neighbour_read.status,
        neighbour_read.body
    );
}
