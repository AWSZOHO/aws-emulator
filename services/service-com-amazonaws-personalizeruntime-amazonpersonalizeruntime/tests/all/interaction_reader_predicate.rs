// SPDX-License-Identifier: CC0-1.0

//! WHOSE recorded interactions an inference call reads, asked of the registry by every
//! operation that reads them.
//!
//! The user an inference call personalizes FOR is a fact about the personalization input
//! the resolved resource's recipe type needs, stated once in the registry
//! (`crate::state::RequiredInput::personalizing_user`) beside the sibling question each
//! handler already asks of the same required input ("was that input supplied?",
//! `missing_input`). So the rows a filter clause over an interaction dataset reads are
//! the rows of the user that ONE predicate answers with — no handler re-derives which
//! personalization input the resource it resolved uses, which is what keeps the three
//! inference operations from drifting apart when a recipe type's required input changes.
//!
//! This suite drives that shared path end to end through every operation that reads an
//! interaction stream — `GetRecommendations`, which already asked the predicate, and
//! `GetPersonalizedRanking` and `GetActionRecommendations`, which used to hand the raw
//! member to the reader — and over both interaction streams. The EXPECTATION side is
//! computed through the predicate itself rather than from the request's member, so a
//! handler that read the raw member instead would stop matching the registry the moment
//! [`RecipeType::required_input`] stopped mapping its recipe type to the user input.
//!
//! The rows span what the rule generalises over: which operation serves the request,
//! which stream its clause reads, and the form the member takes (a user with several
//! recorded rows, a user with one, a user differing from another only in case — which
//! names a different user — and a user that recorded nothing).

use std::time::SystemTime;

use serde_json::{json, Value};

use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;
use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType,
};

use crate::support::{
    actions, ids, items, Emulator, ACTION_RECOMMENDATIONS, PERSONALIZE_RANKING, RECOMMENDATIONS,
};

/// The dataset group every campaign of this suite is fitted to, and whose ingested
/// interactions its clauses read.
const GROUP: &str =
    "arn:aws:personalize:us-east-1:000000000000:dataset-group/interaction-reader";
/// The tracking id the group's event tracker is addressed by.
const TRACKING_ID: &str = "tracker-interaction-reader";
/// The group's Action interactions dataset (a dataset ARN's resource is
/// `dataset/<dataset group name>/<DATASET_TYPE>`): the action-interaction stream belongs
/// to it, so the tracking id ingests one only while the control plane reports it.
const ACTION_INTERACTIONS_DATASET: &str =
    "arn:aws:personalize:us-east-1:000000000000:dataset/interaction-reader/ACTION_INTERACTIONS";

/// `PutEvents`: `POST /events` on the Amazon Personalize Events data plane.
const EVENTS: &str = "/events";
/// `PutActionInteractions`: `POST /action-interactions` on the same data plane.
const ACTION_INTERACTIONS: &str = "/action-interactions";

/// `Event$sentAt` / `ActionInteraction$timestamp`: the client-side instant of a recorded
/// interaction, in the Unix time those members carry. Fixed, so nothing here reads the
/// wall clock.
const SENT_AT: i64 = 1_764_000_000;

/// The `USER_PERSONALIZATION` campaign `GetRecommendations` reads.
const CAMPAIGN_USER: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/interaction-reader-user";
/// The `PERSONALIZED_RANKING` campaign `GetPersonalizedRanking` re-ranks over.
const CAMPAIGN_RANKING: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/interaction-reader-ranking";
/// The `PERSONALIZED_ACTIONS` campaign `GetActionRecommendations` reads.
const CAMPAIGN_ACTIONS: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/interaction-reader-actions";

/// `INCLUDE ItemID WHERE Interactions.EVENT_TYPE IN ("purchase")`: a clause whose subject
/// is the interaction stream, so what it selects is decided by whose rows were read.
const FILTER_ITEMS: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/interaction-reader-items";
/// The same clause over the Action interactions dataset.
const FILTER_ACTIONS: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/interaction-reader-actions";

/// How many entries the seeded Items catalog holds. Small on purpose: the subject is
/// whose rows a handler reads, not catalog size.
const CATALOG_SIZE: usize = 8;
/// How many entries the seeded Actions catalog holds.
const ACTION_CATALOG_SIZE: usize = 6;

/// The event type the Items clause selects on, carried by every recorded item
/// interaction of this suite.
const EVENT_TYPE_PURCHASE: &str = "purchase";
/// The event type the Actions clause selects on, carried by every recorded action
/// interaction.
const EVENT_TYPE_TAKEN: &str = "Taken";

/// The item interactions this suite records, as `(userId, itemId)`: a user with two rows
/// and a second user with one.
const ITEM_ROWS: [(&str, &str); 3] = [
    ("user-1", "item-1"),
    ("user-1", "item-3"),
    ("user-2", "item-2"),
];

/// The action interactions this suite records, as `(userId, actionId)`.
const ACTION_ROWS: [(&str, &str); 3] = [
    ("user-1", "action-1"),
    ("user-1", "action-4"),
    ("user-2", "action-2"),
];

/// The `userId`s every row below is driven for: a user with several recorded rows, a user
/// with one, a user differing from the first only in case (which identifies ANOTHER user,
/// so it recorded nothing) and a user that recorded nothing at all.
const USERS: [&str; 4] = ["user-1", "user-2", "USER-1", "user-interaction-reader-absent"];

/// One inference operation under test: its route, the campaign it serves, the recipe type
/// that campaign deploys (the registry's subject when it answers whose interactions the
/// call reads), the response members carrying its entries, the filter whose clause reads
/// its interaction stream, and which stream that is.
struct Operation {
    case: &'static str,
    route: &'static str,
    campaign: &'static str,
    recipe_type: RecipeType,
    list_member: &'static str,
    id_member: &'static str,
    filter: &'static str,
    /// Whether the operation reads the ACTION interaction stream rather than the item one.
    action_stream: bool,
}

/// Every operation whose response a clause over an interaction dataset can move.
fn operations() -> [Operation; 3] {
    [
        Operation {
            case: "GetRecommendations",
            route: RECOMMENDATIONS,
            campaign: CAMPAIGN_USER,
            recipe_type: RecipeType::UserPersonalization,
            list_member: "itemList",
            id_member: "itemId",
            filter: FILTER_ITEMS,
            action_stream: false,
        },
        Operation {
            case: "GetPersonalizedRanking",
            route: PERSONALIZE_RANKING,
            campaign: CAMPAIGN_RANKING,
            recipe_type: RecipeType::PersonalizedRanking,
            list_member: "personalizedRanking",
            id_member: "itemId",
            filter: FILTER_ITEMS,
            action_stream: false,
        },
        Operation {
            case: "GetActionRecommendations",
            route: ACTION_RECOMMENDATIONS,
            campaign: CAMPAIGN_ACTIONS,
            recipe_type: RecipeType::PersonalizedActions,
            list_member: "actionList",
            id_member: "actionId",
            filter: FILTER_ACTIONS,
            action_stream: true,
        },
    ]
}

/// A request body for `operation`: the campaign, the row's `userId`, every candidate of
/// the catalog it ranks or recommends from, and its interaction filter.
fn request(operation: &Operation, user_id: &str) -> Value {
    let mut body = json!({
        "campaignArn": operation.campaign,
        "userId": user_id,
        "filterArn": operation.filter,
    });
    if operation.route == PERSONALIZE_RANKING {
        // This operation answers with the request's OWN list re-ordered, so the candidate
        // set is named here: the whole stored catalog. It models no `numResults`.
        body["inputList"] = json!(catalog_ids());
    } else {
        // Every candidate the catalog holds, so nothing is left out by a result count.
        body["numResults"] = json!(CATALOG_SIZE.max(ACTION_CATALOG_SIZE));
    }
    body
}

/// The ids of the seeded Items catalog, sorted.
fn catalog_ids() -> Vec<String> {
    sorted(
        items(CATALOG_SIZE)
            .into_iter()
            .map(|item| item.item_id)
            .collect(),
    )
}

/// The ids of the seeded Actions catalog, sorted.
fn action_catalog_ids() -> Vec<String> {
    sorted(
        actions(ACTION_CATALOG_SIZE)
            .into_iter()
            .map(|action| action.action_id)
            .collect(),
    )
}

/// `ids` sorted, for a comparison against a SET of entries whose order the score decides.
fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids
}

/// The candidates `operation` scores at all, sorted.
fn candidates(operation: &Operation) -> Vec<String> {
    if operation.action_stream {
        action_catalog_ids()
    } else {
        catalog_ids()
    }
}

/// What the clause selects for `user`, derived through the SHARED predicate: the registry
/// answers whose interactions a call against this recipe type reads
/// (`RequiredInput::personalizing_user`), that user's rows are read out of the same live
/// view a handler reads, and every row this suite records matches the clause — so the
/// selected entries are exactly the ones that user recorded a row for.
fn selected_through_the_predicate(
    emulator: &Emulator,
    operation: &Operation,
    user: &str,
) -> Vec<String> {
    let reader = operation
        .recipe_type
        .required_input()
        .personalizing_user(user);
    let view = registry::ingested::live_view(&*emulator.engine, Some(GROUP), None);
    let recorded = if operation.action_stream {
        view.action_interactions_of(reader)
    } else {
        view.interactions_of(reader)
    };
    candidates(operation)
        .into_iter()
        .filter(|id| !recorded.of(id).is_empty())
        .collect()
}

/// An emulator with the ingestion data plane mounted beside this service, the group's
/// event tracker registered, one campaign per operation FITTED to the group, and the two
/// interaction filters.
///
/// The tracker is minted by the Amazon Personalize control plane and the campaigns and
/// filters by its `CreateCampaign` / `CreateFilter`, so the fixture seeds them through the
/// seams those operations use.
fn seeded() -> Emulator {
    let emulator = Emulator::with_ingestion();
    let engine = &*emulator.engine;

    {
        let store =
            engine.state::<ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>();
        let mut store = store.lock();
        store
            .register_event_tracker(TRACKING_ID, Some(GROUP.to_string()))
            .expect("the ingestion store accepts the event tracker");
        store
            .register_dataset(ACTION_INTERACTIONS_DATASET)
            .expect("the ingestion store accepts the dataset");
    }

    // Fitted BEFORE anything is recorded, so every interaction below is live data the
    // fitted catalogs do not already count.
    let fitted_at = SystemTime::now();
    for (arn, recipe_type) in [
        (CAMPAIGN_USER, RecipeType::UserPersonalization),
        (CAMPAIGN_RANKING, RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                engine,
                Campaign::new(arn, "interaction-reader", recipe_type, items(CATALOG_SIZE))
                    .fitted_to(GROUP, fitted_at),
            ),
            "case {arn}: the campaign seam must register the campaign"
        );
    }
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new_actions(
                CAMPAIGN_ACTIONS,
                "interaction-reader-actions",
                actions(ACTION_CATALOG_SIZE)
            )
            .fitted_to(GROUP, fitted_at),
        ),
        "the campaign seam must register the Actions campaign"
    );

    for (arn, expression) in [
        (
            FILTER_ITEMS,
            format!("INCLUDE ItemID WHERE Interactions.EVENT_TYPE IN (\"{EVENT_TYPE_PURCHASE}\")"),
        ),
        (
            FILTER_ACTIONS,
            format!(
                "INCLUDE ActionID WHERE Action_Interactions.EVENT_TYPE IN (\"{EVENT_TYPE_TAKEN}\")"
            ),
        ),
    ] {
        assert_eq!(
            registry::register_filter(engine, arn, expression.clone()),
            Ok(true),
            "case {arn}: the filter seam must accept {expression:?}"
        );
    }

    emulator
}

/// Record [`ITEM_ROWS`] and [`ACTION_ROWS`] through the ingestion data plane: the user is
/// a member of the call, so a row of another user is another call.
async fn record_interactions(emulator: &Emulator) {
    for (index, (user, item)) in ITEM_ROWS.iter().enumerate() {
        emulator
            .ingest(
                EVENTS,
                json!({
                    "trackingId": TRACKING_ID,
                    "sessionId": format!("session-{user}"),
                    "userId": user,
                    "eventList": [{
                        "eventId": format!("interaction-reader-event-{index}"),
                        "eventType": EVENT_TYPE_PURCHASE,
                        "sentAt": SENT_AT,
                        "itemId": item,
                    }],
                }),
            )
            .await;
    }
    for (index, (user, action)) in ACTION_ROWS.iter().enumerate() {
        emulator
            .ingest(
                ACTION_INTERACTIONS,
                json!({
                    "trackingId": TRACKING_ID,
                    "actionInteractions": [{
                        "eventId": format!("interaction-reader-action-{index}"),
                        "actionId": action,
                        "sessionId": format!("session-{user}"),
                        "userId": user,
                        "eventType": EVENT_TYPE_TAKEN,
                        "timestamp": SENT_AT,
                    }],
                }),
            )
            .await;
    }
}

#[tokio::test]
async fn every_inference_operation_reads_the_interactions_of_the_user_the_registry_names() {
    let emulator = seeded();
    record_interactions(&emulator).await;

    for operation in operations() {
        // The rule would hold vacuously if no row ever reached a response, so each
        // operation is first shown to select something at all for a user that recorded
        // rows.
        let seeded_user = USERS[0];
        let seeded_selection = selected_through_the_predicate(&emulator, &operation, seeded_user);
        assert!(
            !seeded_selection.is_empty(),
            "case {} for {seeded_user:?}: the suite must record rows the clause selects, \
             got {seeded_selection:?}",
            operation.case
        );

        for user in USERS {
            let case = format!("{} for {user:?}", operation.case);
            let expected = selected_through_the_predicate(&emulator, &operation, user);
            let response = emulator.ok(operation.route, request(&operation, user)).await;
            let reported = sorted(ids(&response, operation.list_member, operation.id_member));
            assert_eq!(
                reported, expected,
                "case {case}: the clause reads the rows of the user the registry predicate \
                 names for this recipe type, so expected {expected:?}, got {reported:?} in \
                 {response}"
            );
        }
    }
}
