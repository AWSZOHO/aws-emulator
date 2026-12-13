// SPDX-License-Identifier: CC0-1.0

//! `ListEntities` takes the attribute an absent `SortBy` asks for from ONE decision,
//! whichever of its two sort members carried the absent `SortBy`.
//!
//! THE RULE: `Sort$SortBy` names an attribute the list being called orders its page by and
//! publishes the attributes each list supports, marking one of them the default ("For
//! `ListEntities`, supported attributes include `LastModifiedDate` (default) and
//! `EntityId`. In addition to `LastModifiedDate` and `EntityId`, each `EntityType` might
//! support additional fields" — `smithy_query(query="shape", shape="Sort")`), so a request
//! naming no attribute is ordered on the first attribute that list publishes. `ListEntities`
//! asks for a sort attribute through two members — the generic `Sort` and the per-type
//! `EntityTypeSort`, whose per-type `*SortBy` enum the model declares — and both ask the
//! same question about the same page, so both answer it the same way.
//!
//! The rows below differ along what the rule generalises over: the entity type listed, the
//! `EntityTypeSort` member the model names for it, and that type's own sort attribute. Each
//! row drives several spellings of a request that names no attribute — no sort member at
//! all, each member present carrying no `SortBy`, each member carrying `SortOrder` alone —
//! beside the spellings that name the default attribute and the type's own attribute
//! explicitly, through BOTH members.
//!
//! THE FIXTURE tells three orders apart, so no case can be satisfied by the wrong one:
//! every entity of a row is restamped through the tagging surface in an order of its own,
//! one per second of the SERVICE's clock, so the page the default attribute serves is
//! neither the page the type's own attribute serves nor the page the entity id — the
//! tie-break behind every ordering — would serve on its own.
//!
//! Nothing here waits a fixed span: every wait polls the SERVICE until the condition it
//! waits for holds, under a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The attribute `Sort$SortBy` publishes as the `ListEntities` default, from the member's
/// own doc ("`LastModifiedDate` (default) and `EntityId`").
const DEFAULT_ATTRIBUTE: &str = "LastModifiedDate";

/// How long a poll may keep looking before the test gives up. Generous on purpose: it
/// bounds a broken emulator, never the host's speed.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks. Only ever slept INSIDE a poll loop, so no
/// case's outcome depends on this span.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string at `pointer`, or the empty string when the member is absent.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The entity ids `/EntitySummaryList` reports, in the order served.
    fn listed_ids(&self) -> Vec<String> {
        self.body
            .pointer("/EntitySummaryList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| item["EntityId"].as_str().unwrap_or_default().to_string())
            .collect()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn describe_change_set(router: &MultiServiceRouter, change_set_id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
        None,
    )
    .await
}

async fn describe_entity(router: &MultiServiceRouter, entity_id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/DescribeEntity?catalog={CATALOG}&entityId={entity_id}"),
        None,
    )
    .await
}

/// The second the SERVICE's clock is in, as the `DateTimeISO8601` it stamps on a change set
/// handed to it now. The change set's `Intent` is `VALIDATE`, which applies nothing, so
/// reading the clock leaves no entity behind.
async fn service_now(router: &MultiServiceRouter) -> String {
    let started = call(
        router,
        "POST",
        "/StartChangeSet",
        Some(json!({
            "Catalog": CATALOG,
            "Intent": "VALIDATE",
            "ChangeSet": [{
                "ChangeType": "CreateProduct",
                "Entity": {"Type": "AmiProduct@1.0"},
                "DetailsDocument": {"ProductTitle": "clock probe"},
            }],
        })),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "the clock probe must be accepted, got {} with {:?}",
        started.status, started.body
    );
    let described = describe_change_set(router, &started.text("/ChangeSetId")).await;
    let stamp = described.text("/StartTime");
    assert_eq!(
        stamp.len(),
        20,
        "the clock probe must report a DateTimeISO8601 StartTime, got {stamp:?} in {:?}",
        described.body
    );
    stamp
}

/// Wait until the service's own clock has LEFT the second `stamp` names, so a write made
/// afterwards carries a strictly later stamp. `DateTimeISO8601` is fixed-width and UTC, so
/// byte order is chronological order.
async fn wait_past(router: &MultiServiceRouter, stamp: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let reading = service_now(router).await;
        if reading.as_str() > stamp {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the service clock must leave {stamp:?} behind, still reading {reading:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Wait until change set `change_set_id` has reached `SUCCEEDED`, polling the service for
/// the status rather than sleeping out the spans it publishes.
async fn wait_for_success(router: &MultiServiceRouter, change_set_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let described = describe_change_set(router, change_set_id).await;
        let status = described.text("/Status");
        if status == "SUCCEEDED" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "change set {change_set_id} must reach SUCCEEDED, still {status:?} with {:?}",
            described.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One entity of `entity_type` carrying `details`, created through an applied change set
/// named `change_set_name`: the entity's id and its own ARN.
async fn created_entity(
    router: &MultiServiceRouter,
    entity_type: &str,
    details: &Value,
    change_set_name: &str,
    case: &str,
) -> (String, String) {
    let started = call(
        router,
        "POST",
        "/StartChangeSet",
        Some(json!({
            "Catalog": CATALOG,
            "ChangeSetName": change_set_name,
            "ChangeSet": [{
                "ChangeType": "CreateProduct",
                "Entity": {"Type": format!("{entity_type}@1.0")},
                "DetailsDocument": details,
            }],
        })),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: StartChangeSet must answer 200, got {} with {:?}",
        started.status, started.body
    );
    let change_set_id = started.text("/ChangeSetId");
    wait_for_success(router, &change_set_id).await;

    // The change set is found by the name this call gave it — `Filter$ValueList` publishes
    // `ChangeSetName` among the names `ListChangeSets` filters on — so the entity is read
    // from the run that created it however many runs the fixture has made.
    let listed = call(
        router,
        "POST",
        "/ListChangeSets",
        Some(json!({
            "Catalog": CATALOG,
            "FilterList": [{"Name": "ChangeSetName", "ValueList": [change_set_name]}],
        })),
    )
    .await;
    let entity_id = listed
        .body
        .pointer("/ChangeSetSummaryList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item["ChangeSetName"] == json!(change_set_name))
        .and_then(|item| item["EntityIdList"][0].as_str().map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the change set {change_set_name} must report the entity it \
                 created, got {:?}",
                listed.body
            )
        });

    let described = describe_entity(router, &entity_id).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeEntity must serve the created entity, got {} with {:?}",
        described.status, described.body
    );
    (entity_id, described.text("/EntityArn"))
}

/// Restamp the entity `entity_arn` names: a tag write that leaves a different tag set
/// modifies the record, so the catalog restamps its `LastModifiedDate` to the instant of
/// the write. Answers the instant the entity then reports, asserted to be strictly later
/// than `after`.
async fn restamped(
    router: &MultiServiceRouter,
    entity_id: &str,
    entity_arn: &str,
    after: &str,
    case: &str,
) -> String {
    if !after.is_empty() {
        wait_past(router, after).await;
    }
    let tagged = call(
        router,
        "POST",
        "/TagResource",
        Some(json!({
            "ResourceArn": entity_arn,
            "Tags": [{"Key": "restamped-by", "Value": "the sort default fixture"}],
        })),
    )
    .await;
    assert_eq!(
        tagged.status, 200,
        "case {case:?}: TagResource must answer 200, got {} with {:?}",
        tagged.status, tagged.body
    );

    let described = describe_entity(router, entity_id).await;
    let stamp = described.text("/LastModifiedDate");
    assert!(
        stamp.as_str() > after,
        "case {case:?}: the tag write must restamp {entity_id} past {after:?}, got {stamp:?}"
    );
    stamp
}

/// One entity type under test.
struct Row {
    entity_type: &'static str,
    /// The union member of `EntityTypeSort` carrying that type's sort, as the model names
    /// it (`EntityTypeSort$AmiProductSort`, `$OfferSort`, …).
    sort_member: &'static str,
    /// An attribute of that type's own `*SortBy` enum (from
    /// `smithy_query(query="shape", shape="<Type>SortBy")`): `AmiProductSortBy` and
    /// `SaaSProductSortBy` publish `ProductTitle`, `OfferSortBy` publishes `Name`.
    own_attribute: &'static str,
    /// The entities created of this type, in creation order — so in the order their ids
    /// are minted in. Each carries its own value of `own_attribute` and its own place in
    /// the restamping order (`0` restamped first, so stamped earliest), chosen so the
    /// attribute's order, the stamp's order and the id's order are three different orders.
    entities: &'static [(&'static str, usize)],
}

/// The types driven: two product types ordering on a title and one ordering on a name.
fn rows() -> Vec<Row> {
    vec![
        Row {
            entity_type: "AmiProduct",
            sort_member: "AmiProductSort",
            own_attribute: "ProductTitle",
            entities: &[("bravo ami", 2), ("charlie ami", 0), ("alpha ami", 1)],
        },
        Row {
            entity_type: "Offer",
            sort_member: "OfferSort",
            own_attribute: "Name",
            entities: &[("bravo offer", 2), ("charlie offer", 0), ("alpha offer", 1)],
        },
        Row {
            entity_type: "SaaSProduct",
            sort_member: "SaaSProductSort",
            own_attribute: "ProductTitle",
            entities: &[("bravo saas", 2), ("charlie saas", 0), ("alpha saas", 1)],
        },
    ]
}

/// The entity ids `created` holds, greatest `key` first — the order a page descending on
/// the attribute `key` reads.
fn descending_by<K: Ord>(created: &[String], key: impl Fn(usize) -> K) -> Vec<String> {
    let mut places: Vec<usize> = (0..created.len()).collect();
    places.sort_by_key(|place| std::cmp::Reverse(key(*place)));
    places.into_iter().map(|place| created[place].clone()).collect()
}

/// RULE: a request naming no `SortBy` is ordered on the first attribute the list
/// publishes, and `ListEntities` makes that one decision for its generic `Sort` and for
/// its per-type `EntityTypeSort` alike — so either member, absent or carrying no `SortBy`,
/// serves the page the default attribute serves, and either member naming the listed
/// type's own attribute serves that attribute's page.
#[tokio::test]
async fn an_absent_sort_by_takes_one_decision_in_both_sort_members() {
    let router = emulator();

    for row in rows() {
        let mut created: Vec<String> = Vec::new();
        let mut arns: Vec<String> = Vec::new();
        for (index, (value, _)) in row.entities.iter().enumerate() {
            let details = json!({row.own_attribute: value});
            let case = format!("{} {value}", row.entity_type);
            let (entity_id, entity_arn) = created_entity(
                &router,
                row.entity_type,
                &details,
                &format!("fixture-{}-{index}", row.entity_type),
                &case,
            )
            .await;
            created.push(entity_id);
            arns.push(entity_arn);
        }

        // Restamp each entity in the order the row asked for, each in a later second of the
        // service's clock than the one before, so the entities' last-modified instants are
        // strictly ordered and that order is the row's, not the creation order.
        let mut restamping: Vec<usize> = (0..row.entities.len()).collect();
        restamping.sort_by_key(|place| row.entities[*place].1);
        let mut latest = String::new();
        for place in restamping {
            let case = format!("{} {}", row.entity_type, row.entities[place].0);
            latest = restamped(&router, &created[place], &arns[place], &latest, &case).await;
        }

        // The three orders the page could read in, each computed from the fixture: the
        // stamps (which the default attribute orders by, newest first), the type's own
        // attribute, and the entity id alone, which is the tie-break behind every
        // ordering. They must be three DIFFERENT orders, or a case could pass on the wrong
        // attribute.
        let by_default = descending_by(&created, |place| row.entities[place].1);
        let by_own_attribute = descending_by(&created, |place| row.entities[place].0);
        let by_id_alone = descending_by(&created, |place| created[place].clone());
        for (left_name, left, right_name, right) in [
            (
                DEFAULT_ATTRIBUTE,
                &by_default,
                row.own_attribute,
                &by_own_attribute,
            ),
            (DEFAULT_ATTRIBUTE, &by_default, "EntityId", &by_id_alone),
            (
                row.own_attribute,
                &by_own_attribute,
                "EntityId",
                &by_id_alone,
            ),
        ] {
            assert_ne!(
                left, right,
                "case {:?}: the fixture must order the page differently on {left_name} and \
                 on {right_name}, got {left:?} for both",
                row.entity_type
            );
        }

        let cases: Vec<(String, Value, Vec<String>)> = vec![
            (
                "no sort member at all".to_string(),
                json!({}),
                by_default.clone(),
            ),
            (
                "the generic Sort carrying no SortBy".to_string(),
                json!({"Sort": {}}),
                by_default.clone(),
            ),
            (
                "the generic Sort carrying SortOrder alone".to_string(),
                json!({"Sort": {"SortOrder": "DESCENDING"}}),
                by_default.clone(),
            ),
            (
                format!("the generic Sort naming {DEFAULT_ATTRIBUTE}"),
                json!({"Sort": {"SortBy": DEFAULT_ATTRIBUTE}}),
                by_default.clone(),
            ),
            (
                format!("{} carrying no SortBy", row.sort_member),
                json!({"EntityTypeSort": {row.sort_member: {}}}),
                by_default.clone(),
            ),
            (
                format!("{} carrying SortOrder alone", row.sort_member),
                json!({"EntityTypeSort": {row.sort_member: {"SortOrder": "DESCENDING"}}}),
                by_default.clone(),
            ),
            (
                format!("{} naming {DEFAULT_ATTRIBUTE}", row.sort_member),
                json!({"EntityTypeSort": {row.sort_member: {"SortBy": DEFAULT_ATTRIBUTE}}}),
                by_default.clone(),
            ),
            (
                format!("{} naming {}", row.sort_member, row.own_attribute),
                json!({"EntityTypeSort": {row.sort_member: {"SortBy": row.own_attribute}}}),
                by_own_attribute.clone(),
            ),
            (
                format!("the generic Sort naming {}", row.own_attribute),
                json!({"Sort": {"SortBy": row.own_attribute}}),
                by_own_attribute.clone(),
            ),
        ];

        // (the case, the page served, the page the rule asks for)
        let mut pages: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
        for (spelling, members, expected) in cases {
            let case = format!("{} / {spelling}", row.entity_type);
            let mut request = json!({"Catalog": CATALOG, "EntityType": row.entity_type});
            for (member, value) in members.as_object().expect("the case names members") {
                request[member] = value.clone();
            }
            let answer = call(&router, "POST", "/ListEntities", Some(request)).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: ListEntities must answer a page, got {} with {:?}",
                answer.status, answer.body
            );
            pages.push((case, answer.listed_ids(), expected));
        }

        // ONE DECISION: every spelling that leaves the attribute to the service — the
        // member absent, either member present without a `SortBy` — serves the one page
        // the attribute that decision names serves, whichever attribute that is.
        let defaulted: Vec<&(String, Vec<String>, Vec<String>)> = pages
            .iter()
            .filter(|(_, _, expected)| *expected == by_default)
            .collect();
        let (first_case, first_page, _) = defaulted
            .first()
            .expect("the table drives at least one request that names no sort attribute");
        for (case, served, _) in &defaulted {
            assert_eq!(
                served, first_page,
                "case {case:?}: a request naming no sort attribute must serve the page \
                 {first_case:?} serves, {first_page:?}, got {served:?}"
            );
        }

        // And the attribute that one decision names is the first the list publishes, which
        // is a different page from the one the type's own attribute serves.
        for (case, served, expected) in &pages {
            assert_eq!(
                served, expected,
                "case {case:?}: the page must be ordered as {expected:?}, got {served:?}"
            );
        }
    }
}
