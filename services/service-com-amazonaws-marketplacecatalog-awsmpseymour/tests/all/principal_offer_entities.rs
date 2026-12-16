// SPDX-License-Identifier: CC0-1.0

//! The `PrincipalOffer` entity type, end to end over HTTP.
//!
//! Every assertion here goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization. Nothing seeds the
//! store: the entities read back are the ones the change sets started below created.
//!
//! The rule under test: an entity type the model declares per-type shapes for is served
//! through all of them — its own `EntitySummary` member reports the details members that
//! summary names, its own `*Filters` member selects on each of those attributes, and its
//! own `*SortBy` enum is the set of attributes a list of that type orders by — and a
//! details value a summary member cannot hold fails its change set rather than being
//! reported.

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

/// The attributes a list of `PrincipalOffer` orders by: the values of
/// `PrincipalOfferSortBy`, written out here from the model rather than read from the crate
/// (`smithy_query(query="shape", shape="PrincipalOfferSortBy")`).
const SORT_ATTRIBUTES: &[&str] = &[
    "EntityId",
    "Name",
    "ReleaseDate",
    "AvailabilityEndDate",
    "BuyerAccounts",
    "State",
    "LastModifiedDate",
    "TargetAgreementId",
    "TargetAgreementIntent",
    "AcceptanceStrategy",
];

/// The attributes above the two fixtures below carry the SAME value at, so the order a
/// page of them is served in says nothing about those attributes: the two enums publish one
/// value each (`PrincipalOfferTargetAgreementIntentString` is `Amend`,
/// `PrincipalOfferAcceptanceStrategyString` is `AutoAcceptance`), and both entities were
/// applied by the clock at about the same instant.
const SHARED_ATTRIBUTES: &[&str] = &[
    "LastModifiedDate",
    "TargetAgreementIntent",
    "AcceptanceStrategy",
];

/// The states a principal offer publishes: the values of `PrincipalOfferStateString`
/// (`smithy_query(query="shape", shape="PrincipalOfferStateString")`).
const PUBLISHED_STATES: &[&str] = &["Draft", "Released"];

/// The `@length(max)` of `PrincipalOfferNameString`, the shape
/// `PrincipalOfferSummary$Name` targets — tighter than `EntityNameString`'s own 255, which
/// is what bounds the name of a type whose summary names it through no shape of its own.
const PRINCIPAL_OFFER_NAME_MAX: usize = 150;

/// The `ErrorDetail$ErrorCode` the catalog reports for a details value it cannot read.
const INVALID_VALUE: &str = "INVALID_VALUE";

/// How long a poll waits for a condition the clock owes before giving up: far longer than
/// any span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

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
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one when the member is absent.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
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

/// Start one change set per row, each creating a new entity of `entity_type` from the
/// row's details, and answer the change set ids in order.
async fn started_change_sets(
    router: &MultiServiceRouter,
    entity_type: &str,
    rows: &[Value],
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::with_capacity(rows.len());
    for details in rows {
        let started = call(
            router,
            "POST",
            "/StartChangeSet",
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [{
                    "ChangeType": "CreateOffer",
                    "Entity": {"Type": format!("{entity_type}@1.0")},
                    "DetailsDocument": details,
                }],
            })),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "a change set creating a {entity_type} must be accepted, got {} with {:?}",
            started.status, started.body
        );
        ids.push(started.text("/ChangeSetId"));
    }
    ids
}

/// `DescribeChangeSet` of `change_set_id` once its run has ended. The wait is for the
/// CONDITION, so a loaded host waits rather than failing.
async fn ended_change_set(router: &MultiServiceRouter, change_set_id: &str) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let described = call(
            router,
            "GET",
            &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
            None,
        )
        .await;
        let status = described.text("/Status");
        if status == "SUCCEEDED" || status == "FAILED" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "the change set {change_set_id} must end its run, got {status:?} with {:?}",
            described.body
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The same, asserting the change set succeeded, and answer the entity it created.
async fn created_entity(router: &MultiServiceRouter, change_set_id: &str) -> String {
    let described = ended_change_set(router, change_set_id).await;
    assert_eq!(
        described.text("/Status"),
        "SUCCEEDED",
        "the fixture's change set {change_set_id} must succeed, got {:?}",
        described.body
    );
    let listed = call(
        router,
        "POST",
        "/ListChangeSets",
        Some(json!({"Catalog": CATALOG, "MaxResults": 20})),
    )
    .await;
    let summary = listed
        .list("/ChangeSetSummaryList")
        .into_iter()
        .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id))
        .unwrap_or_else(|| {
            panic!(
                "the fixture's change set {change_set_id} must be listed, got {:?}",
                listed.body
            )
        });
    summary["EntityIdList"][0]
        .as_str()
        .unwrap_or_else(|| panic!("the change set must name its entity, got {summary:?}"))
        .to_string()
}

/// `ListEntities` of `entity_type` with `extra` members beside the catalog.
async fn list_entities(router: &MultiServiceRouter, entity_type: &str, extra: Value) -> Answer {
    let mut request = json!({
        "Catalog": CATALOG,
        "EntityType": entity_type,
        "MaxResults": 50,
    });
    if let (Value::Object(into), Value::Object(members)) = (&mut request, extra) {
        for (key, value) in members {
            into.insert(key, value);
        }
    }
    call(router, "POST", "/ListEntities", Some(request)).await
}

/// The `EntityId`s a `ListEntities` answer reported, in the order it reported them.
fn listed_ids(answer: &Answer) -> Vec<String> {
    answer
        .list("/EntitySummaryList")
        .iter()
        .map(|summary| {
            summary["EntityId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The details of a principal offer: every member its own summary reports.
fn principal_offer(
    name: &str,
    release_date: &str,
    availability_end_date: &str,
    buyer_accounts: Value,
    state: &str,
    target_agreement_id: &str,
) -> Value {
    json!({
        "Name": name,
        "ReleaseDate": release_date,
        "AvailabilityEndDate": availability_end_date,
        "BuyerAccounts": buyer_accounts,
        "State": state,
        "TargetAgreementId": target_agreement_id,
        "TargetAgreementIntent": "Amend",
        "AcceptanceStrategy": "AutoAcceptance",
    })
}

/// The two fixtures every filter and sort case below reads over, in creation order.
///
/// Their values RISE together — the name, both instants, the least buyer account, the
/// state (`Draft` before `Released` alphabetically) and the target agreement — so each
/// attribute the type's own sort enum names orders them the same way, and the order a page
/// is served in is what the attribute asked for says.
fn fixtures() -> Vec<Value> {
    vec![
        principal_offer(
            "first principal offer",
            "2026-01-01T00:00:00Z",
            "2026-07-01T00:00:00Z",
            json!(["111122223333"]),
            "Draft",
            "agreement-aaa111",
        ),
        principal_offer(
            "second principal offer",
            "2026-02-01T00:00:00Z",
            "2026-08-01T00:00:00Z",
            json!(["222233334444", "333344445555"]),
            "Released",
            "agreement-bbb222",
        ),
    ]
}

/// `details` with `member` carrying `value` instead of what it held.
fn with(details: &Value, member: &str, value: Value) -> Value {
    let mut members = details.as_object().cloned().unwrap_or_default();
    members.insert(member.to_string(), value);
    Value::Object(members)
}

/// A principal offer is reported through its own summary member, selected through each
/// field its own filters name, and ordered by each attribute its own sort enum names.
#[tokio::test]
async fn a_principal_offer_is_served_through_its_own_shapes() {
    let router = emulator();
    let rows = fixtures();
    let change_sets = started_change_sets(&router, "PrincipalOffer", &rows).await;
    let mut entities: Vec<String> = Vec::with_capacity(rows.len());
    for change_set_id in &change_sets {
        entities.push(created_entity(&router, change_set_id).await);
    }

    // Every member the per-type summary names is reported from the details the change
    // submitted, and no other type's summary is reported beside it.
    let served = list_entities(&router, "PrincipalOffer", json!({})).await;
    assert_eq!(
        served.status, 200,
        "listing the type must answer a page, got {} with {:?}",
        served.status, served.body
    );
    for (details, entity_id) in rows.iter().zip(entities.iter()) {
        let summary = served
            .list("/EntitySummaryList")
            .into_iter()
            .find(|item| item["EntityId"].as_str() == Some(entity_id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "the created principal offer {entity_id} must be listed, got {:?}",
                    served.body
                )
            });
        assert_eq!(
            (
                summary["EntityType"].as_str().unwrap_or_default(),
                summary["Name"].as_str().unwrap_or_default(),
            ),
            ("PrincipalOffer", details["Name"].as_str().unwrap_or_default()),
            "case {entity_id:?}: the common members must report the persisted entity, got \
             {summary:?}"
        );
        assert!(
            summary["EntityArn"]
                .as_str()
                .is_some_and(|arn| arn.ends_with(&format!("/PrincipalOffer/{entity_id}"))),
            "case {entity_id:?}: the summary must carry the entity's own ARN, got {summary:?}"
        );
        for member in [
            "Name",
            "ReleaseDate",
            "AvailabilityEndDate",
            "BuyerAccounts",
            "State",
            "TargetAgreementId",
            "TargetAgreementIntent",
            "AcceptanceStrategy",
        ] {
            assert_eq!(
                summary["PrincipalOfferSummary"][member],
                details[member],
                "case {entity_id:?}: the per-type summary must report {member} from the \
                 details the change submitted, got {summary:?}"
            );
        }
        for other in ["OfferSummary", "OfferSetSummary", "AmiProductSummary"] {
            assert!(
                summary.get(other).is_none_or(Value::is_null),
                "case {entity_id:?}: {other} belongs to another type, got {summary:?}"
            );
        }

        let described = call(
            &router,
            "GET",
            &format!("/DescribeEntity?catalog={CATALOG}&entityId={entity_id}"),
            None,
        )
        .await;
        assert_eq!(
            (described.status, described.text("/EntityType")),
            (200, "PrincipalOffer@1.0".to_string()),
            "case {entity_id:?}: the entity must be described under its own type, got {} \
             with {:?}",
            described.status,
            described.body
        );
    }

    // (case, the filters asked for, the entities they select) — one row per field
    // `PrincipalOfferFilters` names, plus two conjunctions.
    let filters: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "an entity id",
            json!({"EntityId": {"ValueList": [entities[0].clone()]}}),
            vec![entities[0].clone()],
        ),
        (
            "a name list",
            json!({"Name": {"ValueList": ["first principal offer"]}}),
            vec![entities[0].clone()],
        ),
        (
            "a partial name",
            json!({"Name": {"WildCardValue": "second"}}),
            vec![entities[1].clone()],
        ),
        (
            "a release window",
            json!({"ReleaseDate": {"DateRange": {
                "AfterValue": "2026-01-15T00:00:00Z",
                "BeforeValue": "2026-02-15T00:00:00Z",
            }}}),
            vec![entities[1].clone()],
        ),
        (
            "an availability window",
            json!({"AvailabilityEndDate": {"DateRange": {
                "BeforeValue": "2026-07-15T00:00:00Z",
            }}}),
            vec![entities[0].clone()],
        ),
        (
            "a partial buyer account",
            json!({"BuyerAccounts": {"WildCardValue": "1111"}}),
            vec![entities[0].clone()],
        ),
        (
            "one published state",
            json!({"State": {"ValueList": ["Released"]}}),
            vec![entities[1].clone()],
        ),
        (
            "both published states",
            json!({"State": {"ValueList": ["Draft", "Released"]}}),
            vec![entities[0].clone(), entities[1].clone()],
        ),
        (
            "a modification window open at both ends",
            json!({"LastModifiedDate": {"DateRange": {
                "AfterValue": "2000-01-01T00:00:00Z",
            }}}),
            vec![entities[0].clone(), entities[1].clone()],
        ),
        (
            "the target agreement",
            json!({"TargetAgreementId": {"ValueList": ["agreement-bbb222"]}}),
            vec![entities[1].clone()],
        ),
        (
            "the published target agreement intent",
            json!({"TargetAgreementIntent": {"ValueList": ["Amend"]}}),
            vec![entities[0].clone(), entities[1].clone()],
        ),
        (
            "the published acceptance strategy",
            json!({"AcceptanceStrategy": {"ValueList": ["AutoAcceptance"]}}),
            vec![entities[0].clone(), entities[1].clone()],
        ),
        (
            "two conditions one offer satisfies",
            json!({
                "State": {"ValueList": ["Draft"]},
                "Name": {"WildCardValue": "principal"},
            }),
            vec![entities[0].clone()],
        ),
        (
            "two conditions no offer satisfies",
            json!({
                "State": {"ValueList": ["Released"]},
                "TargetAgreementId": {"ValueList": ["agreement-aaa111"]},
            }),
            Vec::new(),
        ),
    ];
    for (case, filter, expected) in filters {
        let answer = list_entities(
            &router,
            "PrincipalOffer",
            json!({"EntityTypeFilters": {"PrincipalOfferFilters": filter}}),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a filter of the type being listed must be served, got {} with {:?}",
            answer.status, answer.body
        );
        let mut served = listed_ids(&answer);
        served.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(
            served, expected,
            "case {case:?}: the filter must select on what the entities hold, got {:?}",
            answer.body
        );
    }

    // Every attribute the type's own sort enum names orders the page, in both directions.
    for sort_by in SORT_ATTRIBUTES {
        for order in ["ASCENDING", "DESCENDING"] {
            let answer = list_entities(
                &router,
                "PrincipalOffer",
                json!({"EntityTypeSort": {"PrincipalOfferSort": {
                    "SortBy": sort_by,
                    "SortOrder": order,
                }}}),
            )
            .await;
            let served = listed_ids(&answer);
            assert_eq!(
                (answer.status, served.len()),
                (200, entities.len()),
                "case {sort_by:?}/{order:?}: the whole page must be served, got {} with {:?}",
                answer.status,
                answer.body
            );
            if SHARED_ATTRIBUTES.contains(sort_by) {
                continue;
            }
            let mut expected = entities.clone();
            if order == "DESCENDING" {
                expected.reverse();
            }
            assert_eq!(
                served, expected,
                "case {sort_by:?}/{order:?}: the page must be ordered by the attribute \
                 asked for, got {:?}",
                answer.body
            );
        }
    }

    // An attribute belonging to another type orders nothing on this one, and a per-type
    // member naming another type selects and orders nothing on it either.
    for sort_by in ["ProductTitle", "CreatedBySource", "SolutionId"] {
        let refused = list_entities(
            &router,
            "PrincipalOffer",
            json!({"Sort": {"SortBy": sort_by}}),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (422, "ValidationException"),
            "case {sort_by:?}: an attribute this type publishes no sort for must be \
             refused, got {} with {:?}",
            refused.status,
            refused.body
        );
    }
    // (case, the type being listed, the member, the value naming another type)
    let mismatched: Vec<(&str, &str, &str, Value)> = vec![
        (
            "a principal offer's filters against an offer",
            "Offer",
            "EntityTypeFilters",
            json!({"PrincipalOfferFilters": {"State": {"ValueList": ["Draft"]}}}),
        ),
        (
            "an offer's filters against a principal offer",
            "PrincipalOffer",
            "EntityTypeFilters",
            json!({"OfferFilters": {"State": {"ValueList": ["Draft"]}}}),
        ),
        (
            "a principal offer's sort against an offer set",
            "OfferSet",
            "EntityTypeSort",
            json!({"PrincipalOfferSort": {"SortBy": "AcceptanceStrategy"}}),
        ),
        (
            "an offer's sort against a principal offer",
            "PrincipalOffer",
            "EntityTypeSort",
            json!({"OfferSort": {"SortBy": "Name"}}),
        ),
    ];
    for (case, entity_type, member, value) in mismatched {
        let refused = list_entities(&router, entity_type, json!({ member: value })).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (422, "ValidationException"),
            "case {case:?}: must be refused, got {} with {:?}",
            refused.status,
            refused.body
        );
        let message = refused.text("/Message");
        assert!(
            message.contains(member) && message.contains(entity_type),
            "case {case:?}: the refusal must name the member and the type being listed, \
             got {message:?}"
        );
    }
}

/// A details value the per-type summary member cannot hold fails its change set, so no
/// `ListEntities` answer reports it.
///
/// The rows span the forms the model declares for those members: a value outside each
/// published set — including one another offer type's enum publishes and this one's does
/// not — an account id outside its fixed length, an instant outside the published format,
/// and a name one character past the length this type's own name member declares.
#[tokio::test]
async fn a_value_a_principal_offer_summary_cannot_hold_fails_its_change_set() {
    let router = emulator();
    let sound = fixtures()[0].clone();
    // (case, the details one change carries, the member the reported defect names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a state outside the published set",
            with(&sound, "State", json!("Accepted")),
            "State",
        ),
        (
            "a target agreement intent only OfferTargetAgreementIntentString publishes",
            with(&sound, "TargetAgreementIntent", json!("Renew")),
            "TargetAgreementIntent",
        ),
        (
            "an acceptance strategy outside the published set",
            with(&sound, "AcceptanceStrategy", json!("ManualAcceptance")),
            "AcceptanceStrategy",
        ),
        (
            "a buyer account of eleven digits",
            with(&sound, "BuyerAccounts", json!(["11112222333"])),
            "BuyerAccounts",
        ),
        (
            "a release date that is not an instant",
            with(&sound, "ReleaseDate", json!("2026-01-01")),
            "ReleaseDate",
        ),
        (
            "a target agreement id one character past @length(max: 64)",
            with(&sound, "TargetAgreementId", json!("a".repeat(65))),
            "TargetAgreementId",
        ),
        (
            "a name one character past this type's own @length(max: 150)",
            with(
                &sound,
                "Name",
                json!("n".repeat(PRINCIPAL_OFFER_NAME_MAX + 1)),
            ),
            "Name",
        ),
    ];

    let details: Vec<Value> = rows.iter().map(|(_, details, _)| details.clone()).collect();
    let change_sets = started_change_sets(&router, "PrincipalOffer", &details).await;

    for ((case, _, member), change_set_id) in rows.iter().zip(change_sets.iter()) {
        let described = ended_change_set(&router, change_set_id).await;
        assert_eq!(
            (described.text("/Status"), described.text("/FailureCode")),
            ("FAILED".to_string(), "CLIENT_ERROR".to_string()),
            "case {case:?}: a value the summary member cannot hold must fail the change \
             set, got {:?}",
            described.body
        );
        let errors = described
            .list("/ChangeSet")
            .first()
            .map(|change| {
                change["ErrorDetailList"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: the change must report the one defect it carries, got {:?}",
            described.body
        );
        assert_eq!(
            errors[0]["ErrorCode"].as_str().unwrap_or_default(),
            INVALID_VALUE,
            "case {case:?}: a value outside a member's contract is an {INVALID_VALUE}, got {:?}",
            errors[0]
        );
        assert!(
            errors[0]["ErrorMessage"]
                .as_str()
                .unwrap_or_default()
                .starts_with(&format!("Details.{member} accepts ")),
            "case {case:?}: the error must name the member it is about and what that \
             member accepts, got {:?}",
            errors[0]
        );
    }

    // Nothing was created: a failed change set applies nothing.
    let served = list_entities(&router, "PrincipalOffer", json!({})).await;
    assert!(
        listed_ids(&served).is_empty(),
        "a failed change set must leave no entity behind, got {:?}",
        served.body
    );

    // Each published state is accepted and reported as submitted, and so is a name of
    // exactly the length this type's own name member publishes — so the refusals above are
    // about the value and not about the member.
    let accepted: Vec<Value> = PUBLISHED_STATES
        .iter()
        .map(|state| {
            with(
                &with(
                    &sound,
                    "Name",
                    json!("n".repeat(PRINCIPAL_OFFER_NAME_MAX)),
                ),
                "State",
                json!(state),
            )
        })
        .collect();
    let change_sets = started_change_sets(&router, "PrincipalOffer", &accepted).await;
    for (state, change_set_id) in PUBLISHED_STATES.iter().zip(change_sets.iter()) {
        let entity_id = created_entity(&router, change_set_id).await;
        let served = list_entities(
            &router,
            "PrincipalOffer",
            json!({"EntityTypeFilters": {"PrincipalOfferFilters": {
                "EntityId": {"ValueList": [entity_id.clone()]},
            }}}),
        )
        .await;
        let summary = served
            .list("/EntitySummaryList")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                panic!(
                    "case {state:?}: the principal offer must be listed, got {:?}",
                    served.body
                )
            });
        assert_eq!(
            (
                summary["PrincipalOfferSummary"]["State"].clone(),
                summary["PrincipalOfferSummary"]["Name"].clone(),
            ),
            (
                json!(state),
                json!("n".repeat(PRINCIPAL_OFFER_NAME_MAX))
            ),
            "case {state:?}: a published state and a name at the published bound must be \
             reported as submitted, got {summary:?}"
        );
    }
}

/// A name past this type's own bound is still inside `EntityNameString`'s, so a type whose
/// summary names it through no tighter shape of its own accepts it: the bound is per type.
#[tokio::test]
async fn the_name_bound_is_the_one_the_listed_types_own_member_declares() {
    let router = emulator();
    let name = "n".repeat(PRINCIPAL_OFFER_NAME_MAX + 1);
    let change_sets =
        started_change_sets(&router, "Seller", &[json!({"Name": name.clone()})]).await;
    let entity_id = created_entity(&router, &change_sets[0]).await;

    let served = list_entities(&router, "Seller", json!({})).await;
    let summary = served
        .list("/EntitySummaryList")
        .into_iter()
        .find(|item| item["EntityId"].as_str() == Some(entity_id.as_str()))
        .unwrap_or_else(|| panic!("the created seller must be listed, got {:?}", served.body));
    assert_eq!(
        summary["Name"],
        json!(name),
        "a name inside EntityNameString's bound must be reported for a type whose summary \
         declares no tighter one, got {summary:?}"
    );
}
