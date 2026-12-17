// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `SearchTypes`: the DataZone search over a domain's TYPES.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — and reuses the `Emulator` harness
//! from [`crate::harness`], so a handler answering from a hardcoded value instead of from
//! the store would fail here.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one request: a types
//! search answers the domain's types of the requested `searchScope` whose PROVENANCE is the
//! one `managed` asks for — the ones the service defines when it is true, the ones a caller
//! created when it is false — keeping those that satisfy `filters` and carry every term of
//! `searchText` in some attribute the search looks at, ordered by the attribute `sort` names
//! (ascending unless `DESCENDING`, with the type's name as the tiebreak) and by that name
//! when the request sorts on nothing, cut to `maxResults` with a `nextToken` that resumes
//! after the entry the page ended on, and reporting every match in `totalMatchCount`. A
//! token the service never issued is refused as bad input.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Map, Value};

/// Where `SearchTypes` is bound: `POST /v2/domains/{domainIdentifier}/types-search`
/// (smithy_query operation="SearchTypes").
fn types_search_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/types-search")
}

/// Three of the metadata form types the SERVICE defines, which every domain is born
/// holding (`crate::state::MANAGED_FORM_TYPES`) — including one the issue did not cite.
const SERVICE_FORM_TYPES: [&str; 3] = [
    "amazon.datazone.AssetCommonDetailsFormType",
    "amazon.datazone.GlueTableFormType",
    "amazon.datazone.RelationalTableFormType",
];

/// The asset types the SERVICE defines, which every domain is born holding
/// (`crate::state::MANAGED_ASSET_TYPES`), in the name order a search answers in.
const SERVICE_ASSET_TYPES: [&str; 2] = [
    "amazon.datazone.GlueTableAssetType",
    "amazon.datazone.S3ObjectCollectionAssetType",
];

/// The lineage node types the service defines, which are the `typeName` every node of its
/// lineage graph carries (`crate::state::LINEAGE_NODE_TYPE_DATASET` and its siblings).
const SERVICE_LINEAGE_NODE_TYPES: [&str; 3] = [
    "amazon.datazone.DatasetLineageNodeType",
    "amazon.datazone.JobLineageNodeType",
    "amazon.datazone.JobRunLineageNodeType",
];

/// The items a types search answered, each as the union member it is tagged with and the
/// body under it.
fn items(answer: &Answer) -> Vec<(String, Value)> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            let object = item
                .as_object()
                .expect("every search result item is a tagged union member")
                .clone();
            object
                .into_iter()
                .next()
                .expect("a union member carries exactly one tag")
        })
        .collect()
}

/// The names of the types a search answered, in the order answered.
fn item_names(answer: &Answer) -> Vec<String> {
    items(answer)
        .into_iter()
        .map(|(_, body)| {
            body.get("name")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

/// The names a search answered, sorted, so a case asserting WHICH types matched does not
/// also assert their order.
fn matched_names(answer: &Answer) -> Vec<String> {
    let mut names = item_names(answer);
    names.sort();
    names
}

/// The union member tags a search answered, de-duplicated and sorted.
fn item_tags(answer: &Answer) -> Vec<String> {
    let mut tags: Vec<String> = items(answer).into_iter().map(|(tag, _)| tag).collect();
    tags.sort();
    tags.dedup();
    tags
}

/// `totalMatchCount` as answered, or `None` when the answer carried none.
fn total(answer: &Answer) -> Option<i64> {
    answer.body.get("totalMatchCount").and_then(Value::as_i64)
}

/// Send one types search.
async fn search_types(dz: &Emulator, domain: &str, body: Value) -> Answer {
    dz.call("POST", &types_search_uri(domain), Some(body)).await
}

/// Send one types search and require it to succeed.
async fn served(dz: &Emulator, domain: &str, case: &str, body: Value) -> Answer {
    let answer = search_types(dz, domain, body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {} {:?}",
        answer.status, answer.body
    );
    answer
}

/// An available domain with one project in it: what every case needs before it can store a
/// type of its own.
async fn domain_with_project(dz: &Emulator, name: &str) -> (String, String) {
    let domain = dz.available_domain(name).await;
    let project = dz.project(&domain, &format!("{name} owner")).await;
    (domain, project)
}

/// Create one asset type carrying the metadata forms given, with the description given.
async fn asset_type_with_forms(
    dz: &Emulator,
    domain: &str,
    project: &str,
    name: &str,
    description: Option<&str>,
    forms: Map<String, Value>,
) {
    let mut body = json!({
        "name": name,
        "owningProjectIdentifier": project,
        "formsInput": Value::Object(forms),
    });
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    let created = dz
        .call("POST", &format!("/v2/domains/{domain}/asset-types"), Some(body))
        .await;
    assert_eq!(
        created.status, 201,
        "creating asset type {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
}

/// Create one asset type carrying one metadata form of a form type the service defines,
/// with the description given.
async fn asset_type(
    dz: &Emulator,
    domain: &str,
    project: &str,
    name: &str,
    description: Option<&str>,
) {
    let mut forms = Map::new();
    forms.insert(
        "TableForm".to_string(),
        json!({ "typeIdentifier": "amazon.datazone.RelationalTableFormType", "typeRevision": "1" }),
    );
    asset_type_with_forms(dz, domain, project, name, description, forms).await;
}

/// Create one metadata form type, with the description and status given.
async fn form_type_with_status(
    dz: &Emulator,
    domain: &str,
    project: &str,
    name: &str,
    description: Option<&str>,
    status: Option<&str>,
) {
    let mut body = json!({
        "name": name,
        "owningProjectIdentifier": project,
        "model": { "smithy": format!("structure {} {{\n  sku: String\n}}", name.replace('.', "_")) },
    });
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    if let Some(status) = status {
        body["status"] = json!(status);
    }
    let created = dz
        .call("POST", &format!("/v2/domains/{domain}/form-types"), Some(body))
        .await;
    assert_eq!(
        created.status, 201,
        "creating form type {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
}

/// Create one metadata form type, with the description given.
async fn form_type(
    dz: &Emulator,
    domain: &str,
    project: &str,
    name: &str,
    description: Option<&str>,
) {
    form_type_with_status(dz, domain, project, name, description, None).await;
}

/// The `formsOutput` names a type item or a type read carries, sorted.
fn form_names(body: &Value) -> Vec<String> {
    let mut names: Vec<String> = body
        .get("formsOutput")
        .and_then(Value::as_object)
        .map(|forms| forms.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// The `createdAt` instants the items of an answer carry, in the order answered.
fn created_instants(answer: &Answer) -> Vec<f64> {
    items(answer)
        .into_iter()
        .map(|(_, body)| {
            body.get("createdAt")
                .and_then(Value::as_f64)
                .unwrap_or(f64::NAN)
        })
        .collect()
}

/// One row of the scope × provenance table: which types a request asks for, and the names
/// and union member tags the answer must carry.
struct ScopeCase {
    case: &'static str,
    scope: &'static str,
    managed: bool,
    expected: Vec<&'static str>,
    tags: Vec<&'static str>,
}

#[tokio::test]
async fn a_types_search_answers_the_scope_and_provenance_the_request_asks_for() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-scopes").await;
    for name in ["OrderType", "CustomerType"] {
        asset_type(&dz, &domain, &project, name, None).await;
    }
    form_type(&dz, &domain, &project, "OrderForm", None).await;

    // The rows differ along the two members that pick WHICH types are searched: the scope,
    // and the provenance `managed` asks for.
    let cases = vec![
        ScopeCase {
            case: "the asset types a caller created",
            scope: "ASSET_TYPE",
            managed: false,
            expected: vec!["CustomerType", "OrderType"],
            tags: vec!["assetTypeItem"],
        },
        ScopeCase {
            // Every domain is created holding Amazon DataZone's own catalog of asset types,
            // so a managed search answers them with no create having named one.
            case: "the asset types the service defines",
            scope: "ASSET_TYPE",
            managed: true,
            expected: SERVICE_ASSET_TYPES.to_vec(),
            tags: vec!["assetTypeItem"],
        },
        ScopeCase {
            case: "the form types a caller created",
            scope: "FORM_TYPE",
            managed: false,
            expected: vec!["OrderForm"],
            tags: vec!["formTypeItem"],
        },
        ScopeCase {
            case: "the lineage node types the service defines",
            scope: "LINEAGE_NODE_TYPE",
            managed: true,
            expected: SERVICE_LINEAGE_NODE_TYPES.to_vec(),
            tags: vec!["lineageNodeTypeItem"],
        },
        ScopeCase {
            // Nothing creates a lineage node type, so no caller owns one.
            case: "the lineage node types a caller created",
            scope: "LINEAGE_NODE_TYPE",
            managed: false,
            expected: Vec::new(),
            tags: Vec::new(),
        },
    ];
    for ScopeCase {
        case,
        scope,
        managed,
        expected,
        tags,
    } in cases
    {
        let answer = served(
            &dz,
            &domain,
            case,
            json!({ "searchScope": scope, "managed": managed }),
        )
        .await;
        assert_eq!(
            matched_names(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            matched_names(&answer)
        );
        assert_eq!(
            total(&answer),
            Some(expected.len() as i64),
            "case {case:?}: totalMatchCount must count every match, got {:?}",
            total(&answer)
        );
        assert_eq!(
            item_tags(&answer),
            tags,
            "case {case:?}: expected the items tagged {tags:?}, got {:?}",
            item_tags(&answer)
        );
    }

    // The form types the SERVICE defines are the ones the domain was born holding, and the
    // caller's own form type is not among them.
    let managed_forms = served(
        &dz,
        &domain,
        "the form types the service defines",
        json!({ "searchScope": "FORM_TYPE", "managed": true }),
    )
    .await;
    let served_names = matched_names(&managed_forms);
    for name in SERVICE_FORM_TYPES {
        assert!(
            served_names.iter().any(|served| served == name),
            "a managed form type search must report {name:?}, got {served_names:?}"
        );
    }
    assert!(
        !served_names.iter().any(|served| served == "OrderForm"),
        "a managed form type search must not report a caller's own type, got {served_names:?}"
    );
}

#[tokio::test]
async fn the_types_a_search_reports_are_the_ones_their_own_readers_report() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-roundtrip").await;
    asset_type(&dz, &domain, &project, "OrderType", Some("orders, by line")).await;
    form_type(&dz, &domain, &project, "OrderForm", Some("one order line")).await;

    // Each row: the scope, the type's name, the reader's path, and the members a search
    // item and that read must agree on.
    let cases: Vec<(&str, &str, String, Vec<&str>)> = vec![
        (
            "ASSET_TYPE",
            "OrderType",
            format!("/v2/domains/{domain}/asset-types/OrderType"),
            vec![
                "domainId",
                "name",
                "revision",
                "description",
                "owningProjectId",
                "createdBy",
                "updatedBy",
                "createdAt",
                "updatedAt",
                "formsOutput",
            ],
        ),
        (
            "FORM_TYPE",
            "OrderForm",
            format!("/v2/domains/{domain}/form-types/OrderForm"),
            vec![
                "domainId",
                "name",
                "revision",
                "description",
                "owningProjectId",
                "originDomainId",
                "originProjectId",
                "status",
                "createdBy",
                "createdAt",
                "model",
                "imports",
            ],
        ),
    ];
    for (scope, name, reader, members) in cases {
        let answer = served(
            &dz,
            &domain,
            scope,
            json!({ "searchScope": scope, "managed": false, "searchText": name }),
        )
        .await;
        let found = items(&answer);
        assert_eq!(
            found.len(),
            1,
            "case {scope:?}: expected exactly {name:?}, got {:?}",
            item_names(&answer)
        );
        let (_, item) = &found[0];
        let read = dz.call("GET", &reader, None).await;
        assert_eq!(
            read.status, 200,
            "case {scope:?}: expected 200 reading {reader:?}, got {} {:?}",
            read.status, read.body
        );
        for member in members {
            assert_eq!(
                item.get(member),
                read.body.get(member),
                "case {scope:?}: a search item must report {member} as its reader does, got {:?} and {:?}",
                item.get(member),
                read.body.get(member)
            );
        }
    }
}

/// One row of the forms table: the forms a create names for an asset type, and the form
/// names every reader of that type must then report.
struct FormsCase {
    case: &'static str,
    name: &'static str,
    forms: Map<String, Value>,
    expected: Vec<String>,
}

#[tokio::test]
async fn an_asset_type_is_reported_with_the_form_the_service_attaches_to_every_type() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-forms").await;

    /// The form type whose form every asset type carries, and the name it is reported
    /// under: one of the form types the service defines, which every domain holds.
    const COMMON_TYPE: &str = "amazon.datazone.AssetCommonDetailsFormType";
    const COMMON_FORM: &str = "AssetCommonDetailsForm";
    /// `FormsOutputMap` is len 0..10 (smithy_query shape="FormsOutputMap").
    const FORMS_MAX: usize = 10;

    /// One form entry of a create, naming the form type `type_identifier`.
    fn form(type_identifier: &str) -> Value {
        json!({ "typeIdentifier": type_identifier, "typeRevision": "1" })
    }

    // The rows differ along the forms the create names: none at all, one of its own, one of
    // the common details type under a name of the caller's choosing, and the modelled
    // maximum of ten — which leaves the output map no entry for the service's own form.
    let mut own_ten = Map::new();
    for index in 0..FORMS_MAX {
        own_ten.insert(format!("Form{index}"), form("amazon.datazone.GlueTableFormType"));
    }
    let cases = vec![
        FormsCase {
            case: "no forms of its own",
            name: "BareType",
            forms: Map::new(),
            expected: vec![COMMON_FORM.to_string()],
        },
        FormsCase {
            case: "one form of its own",
            name: "TableType",
            forms: Map::from_iter([(
                "TableForm".to_string(),
                form("amazon.datazone.RelationalTableFormType"),
            )]),
            expected: vec![COMMON_FORM.to_string(), "TableForm".to_string()],
        },
        FormsCase {
            case: "a form of the common details type, under its own name",
            name: "DetailedType",
            forms: Map::from_iter([("Details".to_string(), form(COMMON_TYPE))]),
            expected: vec!["Details".to_string()],
        },
        FormsCase {
            case: "the modelled maximum of ten forms of its own",
            name: "TenFormType",
            forms: own_ten,
            expected: (0..FORMS_MAX).map(|index| format!("Form{index}")).collect(),
        },
    ];
    for FormsCase {
        case,
        name,
        forms,
        expected,
    } in cases
    {
        asset_type_with_forms(&dz, &domain, &project, name, None, forms).await;
        let answer = served(
            &dz,
            &domain,
            case,
            json!({
                "searchScope": "ASSET_TYPE",
                "managed": false,
                "filters": { "filter": { "attribute": "name", "value": name } },
            }),
        )
        .await;
        let found = items(&answer);
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly {name:?}, got {:?}",
            item_names(&answer)
        );
        let reported = form_names(&found[0].1);
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the forms {wanted:?}, got {reported:?}"
        );
        // And the type's own reader reports exactly the same forms.
        let read = dz
            .call("GET", &format!("/v2/domains/{domain}/asset-types/{name}"), None)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from GetAssetType, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            form_names(&read.body),
            reported,
            "case {case:?}: the reader must report the forms a search does, got {:?}",
            form_names(&read.body)
        );
    }
}

/// One row of the deletion table: the type a delete removes, and the types each scope's
/// search must then report.
struct DeletionCase {
    case: &'static str,
    uri: String,
    asset_types_left: Vec<&'static str>,
    form_types_left: Vec<&'static str>,
}

#[tokio::test]
async fn a_deleted_type_stops_being_reported() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-deletion").await;
    for name in ["OrderType", "CustomerType", "ShipmentType"] {
        asset_type(&dz, &domain, &project, name, None).await;
    }
    // A form type has to be DISABLED before it can be deleted ("FormType … should be
    // disabled to Delete"), so the one this case deletes is created that way.
    form_type_with_status(&dz, &domain, &project, "OrderForm", None, Some("DISABLED")).await;
    form_type(&dz, &domain, &project, "CustomerForm", None).await;

    // Each row deletes one type and states what the two searches must then report.
    let cases = vec![
        DeletionCase {
            case: "the asset type OrderType",
            uri: format!("/v2/domains/{domain}/asset-types/OrderType"),
            asset_types_left: vec!["CustomerType", "ShipmentType"],
            form_types_left: vec!["CustomerForm", "OrderForm"],
        },
        DeletionCase {
            case: "the form type OrderForm",
            uri: format!("/v2/domains/{domain}/form-types/OrderForm"),
            asset_types_left: vec!["CustomerType", "ShipmentType"],
            form_types_left: vec!["CustomerForm"],
        },
        DeletionCase {
            case: "the asset type CustomerType",
            uri: format!("/v2/domains/{domain}/asset-types/CustomerType"),
            asset_types_left: vec!["ShipmentType"],
            form_types_left: vec!["CustomerForm"],
        },
    ];
    for DeletionCase {
        case,
        uri,
        asset_types_left,
        form_types_left,
    } in cases
    {
        let deleted = dz.call("DELETE", &uri, None).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: expected 204 deleting {uri:?}, got {} {:?}",
            deleted.status, deleted.body
        );
        for (scope, left) in [
            ("ASSET_TYPE", &asset_types_left),
            ("FORM_TYPE", &form_types_left),
        ] {
            let answer = served(
                &dz,
                &domain,
                case,
                json!({ "searchScope": scope, "managed": false }),
            )
            .await;
            assert_eq!(
                &matched_names(&answer),
                &left.iter().map(|name| name.to_string()).collect::<Vec<_>>(),
                "case {case:?}: after the delete a {scope} search must report {left:?}, got {:?}",
                matched_names(&answer)
            );
            assert_eq!(
                total(&answer),
                Some(left.len() as i64),
                "case {case:?}: totalMatchCount must count every {scope} match, got {:?}",
                total(&answer)
            );
        }
    }
}

#[tokio::test]
async fn a_types_search_narrows_by_text_and_filters() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-narrowing").await;
    let other = dz.project(&domain, "another owner").await;
    asset_type(&dz, &domain, &project, "OrderType", Some("the orders fact table")).await;
    asset_type(&dz, &domain, &project, "OrderLineType", Some("one line of an order")).await;
    asset_type(&dz, &domain, &other, "CustomerType", Some("the customers dimension")).await;

    // The rows differ along what the rule generalises over: a term found in the name or in
    // the description, several terms, a term nothing carries, a LEXICAL text (each keyword
    // has to stand as a word), a text restricted by `searchIn`, an equality filter, an
    // ordering filter on the special creation-time attribute, and an `or` of two filters.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "one term, found in a name",
            json!({ "searchText": "orderline" }),
            vec!["OrderLineType"],
        ),
        (
            "one term, found in a name and a description",
            json!({ "searchText": "order" }),
            vec!["OrderLineType", "OrderType"],
        ),
        (
            "two terms, both found in one description",
            json!({ "searchText": "fact table" }),
            vec!["OrderType"],
        ),
        (
            "a term nothing carries",
            json!({ "searchText": "shipment" }),
            Vec::new(),
        ),
        (
            "a LEXICAL text, so the term must stand as a whole word",
            json!({ "searchText": "\"order\"" }),
            vec!["OrderLineType"],
        ),
        (
            "a text looked for in the description only",
            json!({ "searchText": "order", "searchIn": [{ "attribute": "description" }] }),
            vec!["OrderLineType", "OrderType"],
        ),
        (
            "a text looked for in the name only",
            json!({ "searchText": "customers", "searchIn": [{ "attribute": "name" }] }),
            Vec::new(),
        ),
        (
            "an equality filter on the owning project",
            json!({ "filters": { "filter": { "attribute": "owningProjectId", "value": other } } }),
            vec!["CustomerType"],
        ),
        (
            "an equality filter on the revision every created type carries",
            json!({ "filters": { "filter": { "attribute": "revision", "value": "1" } } }),
            vec!["CustomerType", "OrderLineType", "OrderType"],
        ),
        (
            "an ordering filter on the special creation-time attribute",
            json!({
                "filters": {
                    "filter": { "attribute": "creationTime", "intValue": 0, "operator": "GT" },
                },
            }),
            vec!["CustomerType", "OrderLineType", "OrderType"],
        ),
        (
            "an or of two name filters",
            json!({
                "filters": {
                    "or": [
                        { "filter": { "attribute": "name", "value": "OrderType" } },
                        { "filter": { "attribute": "name", "value": "CustomerType" } },
                    ],
                },
            }),
            vec!["CustomerType", "OrderType"],
        ),
        (
            "a text and a filter together",
            json!({
                "searchText": "order",
                "filters": { "filter": { "attribute": "name", "value": "OrderType" } },
            }),
            vec!["OrderType"],
        ),
    ];
    for (case, narrowing, expected) in cases {
        let mut body = json!({ "searchScope": "ASSET_TYPE", "managed": false });
        for (member, value) in narrowing.as_object().expect("a narrowing is an object") {
            body[member] = value.clone();
        }
        let answer = served(&dz, &domain, case, body).await;
        assert_eq!(
            matched_names(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            matched_names(&answer)
        );
        assert_eq!(
            total(&answer),
            Some(expected.len() as i64),
            "case {case:?}: totalMatchCount must count every match, got {:?}",
            total(&answer)
        );
    }
}

#[tokio::test]
async fn a_types_search_sorts_and_pages_every_match_exactly_once() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-paging").await;
    // Created OUT of name order, so an answer in name order cannot be the store's own.
    let created = ["delta", "alpha", "echo", "charlie", "bravo"];
    for name in created {
        asset_type(&dz, &domain, &project, name, None).await;
    }
    let mut ascending: Vec<String> = created.iter().map(|name| name.to_string()).collect();
    ascending.sort();
    let descending: Vec<String> = ascending.iter().rev().cloned().collect();

    // The rows differ along the sort asked for: none, the name by default and explicitly,
    // the name descending, and the special creation-time attribute (the order they were
    // created in).
    let cases: Vec<(&str, Value, Option<Vec<String>>)> = vec![
        ("no sort at all", json!(null), None),
        (
            "sorted by name, no order named",
            json!({ "attribute": "name" }),
            Some(ascending.clone()),
        ),
        (
            "sorted by name ASCENDING",
            json!({ "attribute": "name", "order": "ASCENDING" }),
            Some(ascending.clone()),
        ),
        (
            "sorted by name DESCENDING",
            json!({ "attribute": "name", "order": "DESCENDING" }),
            Some(descending.clone()),
        ),
        (
            // Two types created in the same millisecond share this attribute and fall back
            // to the name, so this row asserts the SET; the instants themselves are
            // asserted to be ordered below.
            "sorted by creationTime",
            json!({ "attribute": "creationTime" }),
            None,
        ),
    ];
    for (case, sort, order) in cases {
        let mut body = json!({ "searchScope": "ASSET_TYPE", "managed": false });
        if !sort.is_null() {
            body["sort"] = sort.clone();
        }
        let answer = served(&dz, &domain, case, body.clone()).await;
        match &order {
            Some(order) => assert_eq!(
                &item_names(&answer),
                order,
                "case {case:?}: expected {order:?}, got {:?}",
                item_names(&answer)
            ),
            None => assert_eq!(
                matched_names(&answer),
                ascending,
                "case {case:?}: expected every type, got {:?}",
                matched_names(&answer)
            ),
        }

        // And paging the same search hands that sequence out page by page, each page at
        // most `maxResults` long, every match reported once.
        for page_size in [1usize, 2, 5, 50] {
            let mut paged: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let mut page_body = body.clone();
                page_body["maxResults"] = json!(page_size);
                if let Some(token) = &token {
                    page_body["nextToken"] = json!(token);
                }
                let answer = served(&dz, &domain, case, page_body).await;
                assert_eq!(
                    total(&answer),
                    Some(created.len() as i64),
                    "case {case:?} at page size {page_size}: totalMatchCount must count every match, got {:?}",
                    total(&answer)
                );
                let page = item_names(&answer);
                assert!(
                    page.len() <= page_size,
                    "case {case:?} at page size {page_size}: a page must not exceed maxResults, got {page:?}"
                );
                paged.extend(page.clone());
                pages += 1;
                assert!(
                    pages <= created.len() + 1,
                    "case {case:?} at page size {page_size}: paging never finished, seen {paged:?}"
                );
                match answer.body.get("nextToken").and_then(Value::as_str) {
                    Some(next) => {
                        assert_eq!(
                            page.len(),
                            page_size,
                            "case {case:?} at page size {page_size}: a page handing out a token must be full, got {page:?}"
                        );
                        token = Some(next.to_string());
                    }
                    None => break,
                }
            }
            match &order {
                Some(order) => assert_eq!(
                    &paged,
                    order,
                    "case {case:?} at page size {page_size}: the pages must concatenate into the order, got {paged:?}"
                ),
                None => {
                    let mut seen = paged.clone();
                    seen.sort();
                    assert_eq!(
                        seen, ascending,
                        "case {case:?} at page size {page_size}: every type must be paged exactly once, got {paged:?}"
                    );
                }
            }
        }
    }

    // Sorting on the special creation-time attribute orders the matches by the instant each
    // type was created at: non-decreasing ascending, non-increasing descending, whatever
    // instants the clock gave them.
    for (case, order, ordered) in [
        ("creationTime ASCENDING", "ASCENDING", true),
        ("creationTime DESCENDING", "DESCENDING", false),
    ] {
        let answer = served(
            &dz,
            &domain,
            case,
            json!({
                "searchScope": "ASSET_TYPE",
                "managed": false,
                "sort": { "attribute": "creationTime", "order": order },
            }),
        )
        .await;
        let instants = created_instants(&answer);
        assert_eq!(
            instants.len(),
            created.len(),
            "case {case:?}: expected every type's instant, got {instants:?}"
        );
        assert!(
            instants.windows(2).all(|pair| if ordered {
                pair[0] <= pair[1]
            } else {
                pair[0] >= pair[1]
            }),
            "case {case:?}: the instants must run {order}, got {instants:?}"
        );
    }
}

#[tokio::test]
async fn a_types_search_refuses_what_it_cannot_answer() {
    let dz = Emulator::new();
    let (domain, project) = domain_with_project(&dz, "types-search-refusals").await;
    asset_type(&dz, &domain, &project, "OrderType", None).await;

    // The rows differ along which member is unanswerable: a scope outside the modelled
    // enum, a sort order outside it, a sort attribute no type of the scope carries, a
    // filter operator outside the modelled enum, and a pagination token this service never
    // issued. Each is a 400 `ValidationException`, never a 501 and never an empty page.
    let cases: Vec<(&str, Value)> = vec![
        (
            "a search scope outside the modelled enum",
            json!({ "searchScope": "GLOSSARY_TERM_TYPE", "managed": false }),
        ),
        (
            "a sort order outside the modelled enum",
            json!({
                "searchScope": "ASSET_TYPE",
                "managed": false,
                "sort": { "attribute": "name", "order": "SIDEWAYS" },
            }),
        ),
        (
            "a sort attribute no asset type carries",
            json!({
                "searchScope": "ASSET_TYPE",
                "managed": false,
                "sort": { "attribute": "glossaryId" },
            }),
        ),
        (
            // `status` is a form type's attribute, not an asset type's.
            "a sort attribute of another scope",
            json!({
                "searchScope": "ASSET_TYPE",
                "managed": false,
                "sort": { "attribute": "status" },
            }),
        ),
        (
            "a filter operator outside the modelled enum",
            json!({
                "searchScope": "ASSET_TYPE",
                "managed": false,
                "filters": { "filter": { "attribute": "name", "value": "OrderType", "operator": "LIKE" } },
            }),
        ),
        (
            "a pagination token this service never issued",
            json!({ "searchScope": "ASSET_TYPE", "managed": false, "nextToken": "not-a-token" }),
        ),
    ];
    for (case, body) in cases {
        let answer = search_types(&dz, &domain, body).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {case:?}: expected ValidationException, got {:?} {:?}",
            answer.error_code, answer.body
        );
    }

    // A sort attribute of the scope that DOES carry it is answered, so the refusals above
    // are about the attribute and not about sorting at all.
    let sorted = served(
        &dz,
        &domain,
        "a form type sorted on its status",
        json!({
            "searchScope": "FORM_TYPE",
            "managed": true,
            "sort": { "attribute": "status" },
        }),
    )
    .await;
    assert!(
        !item_names(&sorted).is_empty(),
        "a managed form type search sorted on status must report the service's types, got {:?}",
        item_names(&sorted)
    );
}
