// SPDX-License-Identifier: CC0-1.0

//! The organization's Certificate inventory configuration, end to end over the wire
//! (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! The rules under test:
//!
//! * a scope mode decides which of its members are required — `INCLUDE` and `EXCLUDE` need
//!   the list they apply to and an empty list counts as absent — and such a refusal about
//!   the request's own members is answered before any refusal about what is stored;
//! * `GetInventoryConfiguration` reports exactly what `PutInventoryConfiguration` saved,
//!   with the members a call omits kept or defaulted as each one documents, and
//!   `ResourceNotFoundException` until the organization has a configuration at all;
//! * setup continues after the call returns, so every status settles from the transient
//!   one the save left;
//! * an expiry notification's topic is judged on where it is, and whether it EXISTS is
//!   read from Amazon SNS's own store.
//!
//! The inventory is the ORGANIZATION's, so every router here serves an account that
//! MANAGES one ([`inventory_router`]): that is the standing the inventory's surfaces are
//! served to, and the refusals owed to the other standings are the subject of
//! [`crate::inventory_management_scope`].
//!
//! Every call goes through [`MultiServiceRouter::dispatch`] — the path the emulator serves
//! real traffic on — and every expected value is written by one operation and read back by
//! the other, so a response that is not computed from the persisted store cannot pass. The
//! tables span the classes the rules generalise over: every scope mode, both id lists, the
//! published `LeadTimeDays` set, each place a topic can be wrong, and both plans.
//!
//! Nothing here waits on the wall clock: a transition the emulator owes is settled by
//! moving the due instant it STORES into the past, exactly as the certificate suites do.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_acm_certificatemanager::state;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{
    call, call_in_region, error_code, error_message, router_with_engine, ACCOUNT, REGION,
};

/// The ACM plans the model declares
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#InventoryTier")`), lower first.
const INVENTORY_TIERS: &[&str] = &["ESSENTIALS", "PRO"];

/// A router serving this service to an account that MANAGES an organization.
///
/// The Certificate inventory is organization-scoped: "The caller must be the
/// organization's management account or its delegated administrator"
/// (`GetInventoryConfiguration` doc), so a read of it is served only to an account AWS
/// Organizations records in one of those standings. The standing is established through
/// that service's own store ([`manage_an_organization`]), never by writing this service's.
fn inventory_router() -> MultiServiceRouter {
    inventory_router_with_engine().0
}

/// [`inventory_router`] beside the engine it serves from, for a test that has to settle a
/// transition the emulator owes instead of waiting for it.
fn inventory_router_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = router_with_engine();
    manage_an_organization(&engine);
    (router, engine)
}

/// Record the account this emulator presents as the management account of an organization,
/// in AWS Organizations' OWN store and through that service's own writer — the one
/// `CreateOrganization` uses, which is how an account comes to manage an organization at
/// all ("The account whose user is calling the CreateOrganization operation automatically
/// becomes the management account of the new organization").
fn manage_an_organization(engine: &Arc<engine::InMemoryEngine>) {
    let roster = engine.state::<organizations::ComAmazonawsOrganizationsAwsorganizationsv20161128State>();
    roster
        .lock()
        .create_organization(organizations::DEFAULT_FEATURE_SET);
}

/// The `LeadTimeDays` ACM accepts: "Days before NotAfter that notifications start: 7, 30,
/// 60, or 90" (`smithy_query(query="doc", shape="com.amazonaws.acm#InventoryExpiryNotification", member="LeadTimeDays")`).
const ACCEPTED_LEAD_TIME_DAYS: &[i64] = &[7, 30, 60, 90];

/// `LeadTimeDays` inside the modelled range of 7..=90 that are not one of the accepted
/// values, so only the documented SET can refuse them.
const REJECTED_LEAD_TIME_DAYS: &[i64] = &[8, 29, 45, 89];

/// A topic in the management account and the home Region, named so it is standard.
fn home_topic() -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:acm-inventory-expiry")
}

/// The clause a refusal states for an `INCLUDE` or `EXCLUDE` account scope that lists no
/// id at all.
const NO_IDS_CLAUSE: &str =
    "/AccountScope: OrganizationalUnitIds or AccountIds is required when Mode is INCLUDE or \
     EXCLUDE";

/// The clause a refusal states for Certificate actions turned on by a call that turns
/// collection off.
const LIFECYCLE_CLAUSE: &str =
    "/LifecycleManagement/Status: Lifecycle management can be ENABLED only while Status is ENABLED";

/// The clause a refusal states for an `ALL_ACCOUNTS` scope that names an id:
/// "Collect from every account in the organization. AccountIds and OrganizationalUnitIds
/// must be absent or empty"
/// (`smithy_query(query="doc", shape="com.amazonaws.acm#AccountScopeMode", member="ALL_ACCOUNTS")`).
const NO_IDS_ALLOWED_CLAUSE: &str = "/AccountScope: OrganizationalUnitIds and AccountIds are not \
                                     allowed when Mode is ALL_ACCOUNTS";

/// `scope` as it is SAVED: an empty list counts as absent, so a member holding one is not
/// reported back at all.
fn without_empty_lists(scope: &Value) -> Value {
    let mut saved = scope.clone();
    if let Some(members) = saved.as_object_mut() {
        members.retain(|_, value| value.as_array().is_none_or(|list| !list.is_empty()));
    }
    saved
}

/// A `PutInventoryConfiguration` body that turns collection on over every account and
/// Region, naming the lower plan: the shortest request this operation accepts.
fn enable_everything() -> Value {
    json!({
        "RegionalScope": { "Mode": "ALL_REGIONS" },
        "AccountScope": { "Mode": "ALL_ACCOUNTS" },
        "Status": "ENABLED",
        "InventoryTier": "ESSENTIALS",
    })
}

/// Save `body`, returning `(status, response)`.
async fn put(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "PutInventoryConfiguration", body).await
}

/// Save `body`, failing the test unless it was accepted, and return the `Configuration`
/// it answered with.
async fn put_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, response) = put(router, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutInventoryConfiguration must succeed, got {status} {response:?}"
    );
    response["Configuration"].clone()
}

/// `GetInventoryConfiguration`'s `Configuration`, failing the test unless the read was
/// answered.
async fn get_ok(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, response) = call(router, "GetInventoryConfiguration", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetInventoryConfiguration must answer 200, got {status} {response:?}"
    );
    response["Configuration"].clone()
}

/// Do what the CLOCK would have done: move every instant the stored configuration holds a
/// transition at into the past, so the next request materialises it. This writes only due
/// instants the emulator itself stores — the transitions are still applied by
/// `materialize_due` on the next request, exactly as in production.
fn settle_owed_transitions(engine: &Arc<engine::InMemoryEngine>) {
    let store = engine.state::<state::ComAmazonawsAcmCertificatemanagerState>();
    let mut store = store.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    let Some(record) = store.inventory_configuration.as_mut() else {
        return;
    };
    if let Some(owed) = record.pending_provisioning.as_mut() {
        owed.due_at = past;
    }
    if let Some(owed) = record.pending_lifecycle_provisioning.as_mut() {
        owed.due_at = past;
    }
    if let Some(owed) = record.pending_topic_verification.as_mut() {
        owed.due_at = past;
    }
    if let Some(plan) = record.tier.as_mut() {
        if plan.pending_active.is_some() {
            plan.pending_active = Some(past);
        }
    }
}

/// Move the scheduled plan change the stored configuration carries into the past, so the
/// next request applies it. Fails the test when nothing is scheduled.
fn make_scheduled_plan_change_due(engine: &Arc<engine::InMemoryEngine>, case: &str) {
    let store = engine.state::<state::ComAmazonawsAcmCertificatemanagerState>();
    let mut store = store.lock();
    let change = store
        .inventory_configuration
        .as_mut()
        .and_then(|record| record.tier.as_mut())
        .and_then(|plan| plan.scheduled_change.as_mut());
    let Some(change) = change else {
        panic!("case {case:?}: the stored configuration must carry a scheduled plan change");
    };
    change.effective_at = SystemTime::now() - Duration::from_secs(1);
}

/// One scope row: what it is, the `RegionalScope` and `AccountScope` it sends, and the
/// clause the refusal must carry — `None` when the scope is accepted.
type ScopeCase<'a> = (&'a str, Value, Value, Option<&'a str>);

/// A scope mode decides which of its members are required: `INCLUDE` and `EXCLUDE` need the
/// list they apply to, with an empty list counting as absent, `ALL_REGIONS` admits no
/// `Regions` at all, and `ALL_ACCOUNTS` needs none. The rows differ along the mode, which
/// list is named, and whether a named list is empty.
///
/// `RegionList` declares `@length(min: 1)`, so an EMPTY `Regions` list never reaches the
/// handler — the boundary validator refuses it first — and the empty-list row is therefore
/// the account scope's, whose id lists are bounded only from above.
#[tokio::test]
async fn a_scope_mode_decides_which_of_its_members_are_required() {
    let all_accounts = json!({ "Mode": "ALL_ACCOUNTS" });
    let all_regions = json!({ "Mode": "ALL_REGIONS" });
    let one_ou = json!(["ou-abcd-1234abcd"]);
    let one_account = json!([ACCOUNT]);

    let cases: &[ScopeCase<'_>] = &[
        (
            "an INCLUDE account scope naming no ids",
            all_regions.clone(),
            json!({ "Mode": "INCLUDE" }),
            Some(NO_IDS_CLAUSE),
        ),
        (
            "an EXCLUDE account scope naming no ids",
            all_regions.clone(),
            json!({ "Mode": "EXCLUDE" }),
            Some(NO_IDS_CLAUSE),
        ),
        (
            "an INCLUDE account scope naming empty id lists",
            all_regions.clone(),
            json!({ "Mode": "INCLUDE", "OrganizationalUnitIds": [], "AccountIds": [] }),
            Some(NO_IDS_CLAUSE),
        ),
        (
            "an INCLUDE account scope naming one organizational unit",
            all_regions.clone(),
            json!({ "Mode": "INCLUDE", "OrganizationalUnitIds": one_ou.clone() }),
            None,
        ),
        (
            "an INCLUDE account scope naming one account",
            all_regions.clone(),
            json!({ "Mode": "INCLUDE", "AccountIds": one_account.clone() }),
            None,
        ),
        (
            "an EXCLUDE account scope naming both lists",
            all_regions.clone(),
            json!({
                "Mode": "EXCLUDE",
                "OrganizationalUnitIds": one_ou.clone(),
                "AccountIds": one_account.clone(),
            }),
            None,
        ),
        (
            "an ALL_ACCOUNTS scope naming no ids",
            all_regions.clone(),
            all_accounts.clone(),
            None,
        ),
        (
            "an ALL_ACCOUNTS scope naming empty id lists",
            all_regions.clone(),
            json!({ "Mode": "ALL_ACCOUNTS", "OrganizationalUnitIds": [], "AccountIds": [] }),
            None,
        ),
        (
            "an ALL_ACCOUNTS scope naming accounts",
            all_regions.clone(),
            json!({ "Mode": "ALL_ACCOUNTS", "AccountIds": one_account.clone() }),
            Some(NO_IDS_ALLOWED_CLAUSE),
        ),
        (
            "an ALL_ACCOUNTS scope naming organizational units",
            all_regions.clone(),
            json!({ "Mode": "ALL_ACCOUNTS", "OrganizationalUnitIds": one_ou.clone() }),
            Some(NO_IDS_ALLOWED_CLAUSE),
        ),
        (
            "an INCLUDE regional scope naming no Regions",
            json!({ "Mode": "INCLUDE" }),
            all_accounts.clone(),
            Some("/RegionalScope/Regions: Regions is required when Mode is INCLUDE or EXCLUDE"),
        ),
        (
            "an EXCLUDE regional scope naming no Regions",
            json!({ "Mode": "EXCLUDE" }),
            all_accounts.clone(),
            Some("/RegionalScope/Regions: Regions is required when Mode is INCLUDE or EXCLUDE"),
        ),
        (
            "an ALL_REGIONS scope naming Regions",
            json!({ "Mode": "ALL_REGIONS", "Regions": [REGION] }),
            all_accounts.clone(),
            Some("/RegionalScope/Regions: Regions is not allowed when Mode is ALL_REGIONS"),
        ),
        (
            "an INCLUDE regional scope naming one Region",
            json!({ "Mode": "INCLUDE", "Regions": [REGION] }),
            all_accounts.clone(),
            None,
        ),
    ];

    for (case, regional_scope, account_scope, refusal) in cases {
        let router = inventory_router();
        let mut body = enable_everything();
        body["RegionalScope"] = regional_scope.clone();
        body["AccountScope"] = account_scope.clone();
        let (status, response) = put(&router, &body).await;

        match refusal {
            Some(clause) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: the scope must be refused with 400, got {status} {response:?}"
                );
                assert_eq!(
                    error_code(&response),
                    "ValidationException",
                    "case {case:?}: the refusal must be a ValidationException, got {response:?}"
                );
                assert_eq!(
                    error_message(&response),
                    *clause,
                    "case {case:?}: expected the refusal to state {clause:?}, got {:?}",
                    error_message(&response)
                );
                let (read_status, read) =
                    call(&router, "GetInventoryConfiguration", &json!({})).await;
                assert_eq!(
                    read_status, 400,
                    "case {case:?}: a refused save must persist nothing, got {read_status} {read:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the scope must be accepted, got {status} {response:?}"
                );
                let stored = get_ok(&router, case).await;
                assert_eq!(
                    stored["RegionalScope"],
                    without_empty_lists(&body["RegionalScope"]),
                    "case {case:?}: the saved RegionalScope must be the one named, got {stored:?}"
                );
                assert_eq!(
                    stored["AccountScope"],
                    without_empty_lists(&body["AccountScope"]),
                    "case {case:?}: the saved AccountScope must be the one named, got {stored:?}"
                );
            }
        }
    }
}

/// A fault in the request's own members is answered BEFORE any judgement about what the
/// organization has stored: the recorded case — collection turned off, Certificate actions
/// off with it, and an `INCLUDE` scope naming no ids — is refused for the scope, not for
/// being a first call that cannot turn collection off. A request wrong in two ways is
/// refused for both, in the order the input shape declares its members. With the scope
/// repaired, the same call is refused for what IS stored.
#[tokio::test]
async fn a_refusal_about_the_request_precedes_one_about_the_stored_configuration() {
    let router = inventory_router();
    let mut body = enable_everything();
    body["Status"] = json!("DISABLED");
    body["LifecycleManagement"] = json!({ "Status": "DISABLED" });
    body["AccountScope"] = json!({ "Mode": "INCLUDE", "AccountIds": [] });
    body["RegionalScope"] = json!({ "Mode": "ALL_REGIONS" });

    let (status, response) = put(&router, &body).await;
    assert_eq!(
        status, 400,
        "case \"the recorded request\": expected the scope refusal with 400, got {status} \
         {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case \"the recorded request\": expected a ValidationException, got {response:?}"
    );
    assert_eq!(
        error_message(&response),
        NO_IDS_CLAUSE,
        "case \"the recorded request\": expected the scope clause alone, got {:?}",
        error_message(&response)
    );

    // The same request, now also turning Certificate actions on: both faults are stated.
    body["LifecycleManagement"] = json!({ "Status": "ENABLED" });
    let (status, response) = put(&router, &body).await;
    assert_eq!(
        status, 400,
        "case \"a request wrong in two ways\": expected 400, got {status} {response:?}"
    );
    assert_eq!(
        error_message(&response),
        format!("{NO_IDS_CLAUSE}; {LIFECYCLE_CLAUSE}"),
        "case \"a request wrong in two ways\": expected both clauses, got {:?}",
        error_message(&response)
    );

    body["AccountScope"] = json!({ "Mode": "ALL_ACCOUNTS" });
    body["LifecycleManagement"] = json!({ "Status": "DISABLED" });
    let (status, response) = put(&router, &body).await;
    assert_eq!(
        status, 400,
        "case \"a first call that turns collection off\": expected 400, got {status} {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "ConflictException",
        "case \"a first call that turns collection off\": DISABLED cannot create the first \
         configuration, got {response:?}"
    );
}

/// Certificate actions cannot be turned on by a call that turns collection off, and the
/// same call that turns collection on accepts them.
#[tokio::test]
async fn certificate_actions_cannot_be_turned_on_while_collection_is_turned_off() {
    // (case, the Status the call names, the LifecycleManagement it names, refused)
    let cases: &[(&str, &str, &str, bool)] = &[
        ("collection off, actions on", "DISABLED", "ENABLED", true),
        ("collection off, actions off", "DISABLED", "DISABLED", false),
        ("collection on, actions on", "ENABLED", "ENABLED", false),
        ("collection on, actions off", "ENABLED", "DISABLED", false),
    ];

    for (case, status_named, lifecycle, refused) in cases {
        let (router, engine) = inventory_router_with_engine();
        // A call that turns collection off is only a change once there is something to
        // turn off, so every row saves an enabling call first — and lets the setup that
        // save owes settle, since a change made while the previous one is still being set
        // up is a conflict.
        put_ok(&router, case, &enable_everything()).await;
        settle_owed_transitions(&engine);

        let mut body = enable_everything();
        body["Status"] = json!(status_named);
        body["LifecycleManagement"] = json!({ "Status": lifecycle });
        let (status, response) = put(&router, &body).await;

        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: turning Certificate actions on with collection off must be \
                 refused, got {status} {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: the refusal must be a ValidationException, got {response:?}"
            );
            assert_eq!(
                error_message(&response),
                LIFECYCLE_CLAUSE,
                "case {case:?}: expected the LifecycleManagement clause, got {:?}",
                error_message(&response)
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the call must be accepted, got {status} {response:?}"
            );
            let stored = get_ok(&router, case).await;
            assert_eq!(
                stored["LifecycleManagement"]["Status"],
                json!(lifecycle),
                "case {case:?}: the saved LifecycleManagement must be the one named, got \
                 {stored:?}"
            );
        }
    }
}

/// A read before the organization has a configuration is answered
/// `ResourceNotFoundException`, and the same read after a save reports the configuration.
#[tokio::test]
async fn a_read_before_the_first_save_reports_no_configuration() {
    let router = inventory_router();

    for read in ["first read", "second read"] {
        let (status, response) = call(&router, "GetInventoryConfiguration", &json!({})).await;
        assert_eq!(
            status, 400,
            "case {read:?}: a read before the first save must be refused with 400, got {status} \
             {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ResourceNotFoundException",
            "case {read:?}: the refusal must be a ResourceNotFoundException, got {response:?}"
        );
    }

    put_ok(&router, "after the first save", &enable_everything()).await;
    let stored = get_ok(&router, "after the first save").await;
    assert_eq!(
        stored["Status"],
        json!("ENABLED"),
        "case \"after the first save\": the saved Status must be reported, got {stored:?}"
    );
}

/// What a read reports is what the save persisted, member by member, and the answer the
/// save itself returned is the same configuration. The rows differ along the scope, the
/// retention, the plan and the notification setting.
#[tokio::test]
async fn a_read_reports_every_member_the_save_persisted() {
    // (case, the body to save)
    let cases: &[(&str, Value)] = &[
        ("the shortest accepted request", enable_everything()),
        (
            "an included account scope with a retention and a plan",
            json!({
                "RegionalScope": { "Mode": "INCLUDE", "Regions": [REGION, "eu-west-1"] },
                "AccountScope": { "Mode": "INCLUDE", "AccountIds": [ACCOUNT] },
                "DataRetentionDays": 365,
                "Status": "ENABLED",
                "InventoryTier": "PRO",
                "LifecycleManagement": { "Status": "ENABLED" },
            }),
        ),
        (
            "an excluded scope with notifications on",
            json!({
                "RegionalScope": { "Mode": "EXCLUDE", "Regions": ["eu-west-1"] },
                "AccountScope": { "Mode": "EXCLUDE", "OrganizationalUnitIds": ["ou-abcd-1234abcd"] },
                "DataRetentionDays": 180,
                "Status": "ENABLED",
                "InventoryTier": "ESSENTIALS",
                "ExpiryNotification": {
                    "Enabled": true,
                    "Channel": "SNS",
                    "TopicArn": home_topic(),
                    "LeadTimeDays": 30,
                    "Frequency": "WEEKLY",
                },
            }),
        ),
    ];

    for (case, body) in cases {
        let router = inventory_router();
        let answered = put_ok(&router, case, body).await;
        let stored = get_ok(&router, case).await;

        assert_eq!(
            answered["RegionalScope"], body["RegionalScope"],
            "case {case:?}: the answer must carry the RegionalScope saved, got {answered:?}"
        );
        assert_eq!(
            answered["AccountScope"], body["AccountScope"],
            "case {case:?}: the answer must carry the AccountScope saved, got {answered:?}"
        );
        assert_eq!(
            stored["RegionalScope"], body["RegionalScope"],
            "case {case:?}: the read must report the RegionalScope saved, got {stored:?}"
        );
        assert_eq!(
            stored["AccountScope"], body["AccountScope"],
            "case {case:?}: the read must report the AccountScope saved, got {stored:?}"
        );
        let expected_retention = body
            .get("DataRetentionDays")
            .cloned()
            .unwrap_or_else(|| json!(90));
        assert_eq!(
            stored["DataRetentionDays"], expected_retention,
            "case {case:?}: the read must report the retention saved, got {stored:?}"
        );
        assert_eq!(
            stored["HomeRegion"],
            json!(REGION),
            "case {case:?}: the home Region must be the Region of the first call, got {stored:?}"
        );
        assert_eq!(
            stored["InventoryTierConfiguration"]["Tier"], body["InventoryTier"],
            "case {case:?}: the read must report the plan subscribed to, got {stored:?}"
        );
        let expected_notification = body
            .get("ExpiryNotification")
            .and_then(|notification| notification.get("Enabled").cloned())
            .unwrap_or_else(|| json!(false));
        assert_eq!(
            stored["ExpiryNotification"]["Enabled"], expected_notification,
            "case {case:?}: the read must report whether notifications are on, got {stored:?}"
        );
        if let Some(requested) = body.get("ExpiryNotification") {
            for member in ["Channel", "TopicArn", "LeadTimeDays", "Frequency"] {
                if let Some(value) = requested.get(member) {
                    assert_eq!(
                        stored["ExpiryNotification"][member], *value,
                        "case {case:?}: the read must report the {member} saved, got {stored:?}"
                    );
                }
            }
        }
    }
}

/// `DataRetentionDays` is NOT kept when a later call omits it: "A call without it sets
/// retention to 90 days, even if a different value is stored". `LifecycleManagement` and
/// `ExpiryNotification` ARE kept.
#[tokio::test]
async fn an_omitted_member_is_kept_or_defaulted_as_its_own_rule_says() {
    let (router, engine) = inventory_router_with_engine();
    let mut first = enable_everything();
    first["DataRetentionDays"] = json!(365);
    first["LifecycleManagement"] = json!({ "Status": "ENABLED" });
    first["ExpiryNotification"] = json!({
        "Enabled": true,
        "Channel": "SNS",
        "TopicArn": home_topic(),
        "LeadTimeDays": 60,
        "Frequency": "DAILY",
    });
    put_ok(&router, "the first save", &first).await;
    settle_owed_transitions(&engine);

    // A second save naming none of the three, differing only in the scope so it is not a
    // repeat of the first.
    let mut second = enable_everything();
    second["AccountScope"] = json!({ "Mode": "INCLUDE", "AccountIds": [ACCOUNT] });
    let answered = put_ok(&router, "a save that omits them", &second).await;
    settle_owed_transitions(&engine);

    assert_eq!(
        answered["DataRetentionDays"],
        json!(90),
        "case \"a save that omits them\": an omitted DataRetentionDays must reset retention to \
         90, got {answered:?}"
    );
    assert_eq!(
        answered["LifecycleManagement"]["Status"],
        json!("ENABLED"),
        "case \"a save that omits them\": an omitted LifecycleManagement must keep the stored \
         value, got {answered:?}"
    );
    assert_eq!(
        answered["ExpiryNotification"]["LeadTimeDays"],
        json!(60),
        "case \"a save that omits them\": an omitted ExpiryNotification must keep the stored \
         setting, got {answered:?}"
    );
    assert_eq!(
        answered["ExpiryNotification"]["Frequency"],
        json!("DAILY"),
        "case \"a save that omits them\": an omitted ExpiryNotification must keep the stored \
         setting, got {answered:?}"
    );

    // An ExpiryNotification that IS named takes its own defaults for the members it leaves
    // out, rather than the stored ones.
    let mut third = enable_everything();
    third["ExpiryNotification"] = json!({ "Enabled": false });
    let answered = put_ok(&router, "a notification naming only Enabled", &third).await;
    assert_eq!(
        answered["ExpiryNotification"]["LeadTimeDays"],
        json!(7),
        "case \"a notification naming only Enabled\": the members left out must take their \
         defaults, got {answered:?}"
    );
    assert_eq!(
        answered["ExpiryNotification"]["Frequency"],
        json!("ONCE"),
        "case \"a notification naming only Enabled\": the members left out must take their \
         defaults, got {answered:?}"
    );
}

/// Setup continues after the call returns: the save leaves the transient status, and the
/// settled one is what a read reports once the transition the clock owes falls due. A plan
/// the organization subscribes to is `PENDING` over the same span.
#[tokio::test]
async fn setup_settles_from_the_transient_status_the_save_left() {
    let (router, engine) = inventory_router_with_engine();
    let mut body = enable_everything();
    body["LifecycleManagement"] = json!({ "Status": "ENABLED" });

    let answered = put_ok(&router, "the save", &body).await;
    assert_eq!(
        answered["ProvisioningStatus"],
        json!("ENABLING"),
        "case \"the save\": setup must still be running when the call returns, got {answered:?}"
    );
    assert_eq!(
        answered["LifecycleManagement"]["ProvisioningStatus"],
        json!("ENABLING"),
        "case \"the save\": Certificate actions must still be setting up, got {answered:?}"
    );
    assert_eq!(
        answered["InventoryTierConfiguration"]["Status"],
        json!("PENDING"),
        "case \"the save\": the plan must not be in effect yet, got {answered:?}"
    );

    // Reading again changes nothing while the transitions are still owed.
    let read = get_ok(&router, "before the transitions fall due").await;
    assert_eq!(
        read["ProvisioningStatus"],
        json!("ENABLING"),
        "case \"before the transitions fall due\": a read must not settle setup early, got \
         {read:?}"
    );

    settle_owed_transitions(&engine);
    let settled = get_ok(&router, "after the transitions fall due").await;
    assert_eq!(
        settled["ProvisioningStatus"],
        json!("ENABLED"),
        "case \"after the transitions fall due\": setup must have settled, got {settled:?}"
    );
    assert_eq!(
        settled["LifecycleManagement"]["ProvisioningStatus"],
        json!("ENABLED"),
        "case \"after the transitions fall due\": Certificate actions must have settled, got \
         {settled:?}"
    );
    assert_eq!(
        settled["InventoryTierConfiguration"]["Status"],
        json!("ACTIVE"),
        "case \"after the transitions fall due\": the plan must be in effect, got {settled:?}"
    );
}

/// A call repeating the stored configuration returns it even while the previous change is
/// still being set up; any other change in that window is a conflict, and once setup has
/// settled the change is accepted.
#[tokio::test]
async fn a_repeat_is_served_while_a_change_is_settling_and_anything_else_conflicts() {
    let (router, engine) = inventory_router_with_engine();
    put_ok(&router, "the first save", &enable_everything()).await;

    let repeated = put_ok(&router, "a repeat while settling", &enable_everything()).await;
    assert_eq!(
        repeated["ProvisioningStatus"],
        json!("ENABLING"),
        "case \"a repeat while settling\": a repeat must return the stored configuration, got \
         {repeated:?}"
    );

    let mut changed = enable_everything();
    changed["DataRetentionDays"] = json!(120);
    let (status, response) = put(&router, &changed).await;
    assert_eq!(
        status, 400,
        "case \"a change while settling\": expected a conflict with 400, got {status} {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "ConflictException",
        "case \"a change while settling\": the refusal must be a ConflictException, got \
         {response:?}"
    );
    let stored = get_ok(&router, "a change while settling").await;
    assert_eq!(
        stored["DataRetentionDays"],
        json!(90),
        "case \"a change while settling\": a refused change must persist nothing, got {stored:?}"
    );

    settle_owed_transitions(&engine);
    let answered = put_ok(&router, "the change once setup settled", &changed).await;
    assert_eq!(
        answered["DataRetentionDays"],
        json!(120),
        "case \"the change once setup settled\": the change must be applied, got {answered:?}"
    );
}

/// The home Region is the Region of the first call, and a later call made anywhere else is
/// refused without changing anything.
#[tokio::test]
async fn later_calls_must_be_made_in_the_home_region() {
    let router = inventory_router();
    let stored = put_ok(&router, "the first call", &enable_everything()).await;
    assert_eq!(
        stored["HomeRegion"],
        json!(REGION),
        "case \"the first call\": the home Region must be the Region it was made in, got \
         {stored:?}"
    );

    for region in ["eu-west-1", "us-east-1", "ap-southeast-2"] {
        let mut body = enable_everything();
        body["DataRetentionDays"] = json!(200);
        let (status, response) =
            call_in_region(&router, region, "PutInventoryConfiguration", &body).await;
        assert_eq!(
            status, 400,
            "case {region:?}: a call outside the home Region must be refused with 400, got \
             {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ConflictException",
            "case {region:?}: the refusal must be a ConflictException, got {response:?}"
        );
        assert!(
            error_message(&response).contains(REGION),
            "case {region:?}: the refusal must name the home Region, got {:?}",
            error_message(&response)
        );
    }

    let stored = get_ok(&router, "after the refused calls").await;
    assert_eq!(
        stored["DataRetentionDays"],
        json!(90),
        "case \"after the refused calls\": a refused call must persist nothing, got {stored:?}"
    );
}

/// One notification row: what it is, the `ExpiryNotification` it sends, and the clause the
/// refusal must carry — `None` when it is accepted.
type NotificationCase<'a> = (&'a str, Value, Option<String>);

/// An expiry notification being turned on must name its channel and its topic, and that
/// topic must be a standard topic in the management account, the home Region and the
/// partition the caller reached. `LeadTimeDays` must be one of the published values
/// whatever the modelled range admits. The rows walk each place a topic can be wrong and
/// both sides of the lead-time set.
#[tokio::test]
async fn an_expiry_notification_is_judged_on_its_channel_topic_and_lead_time() {
    let mut cases: Vec<NotificationCase<'_>> = vec![
        (
            "Enabled true naming no Channel",
            json!({ "Enabled": true, "TopicArn": home_topic() }),
            Some("/ExpiryNotification/Channel: Channel is required when Enabled is true".to_string()),
        ),
        (
            "Enabled true naming no TopicArn",
            json!({ "Enabled": true, "Channel": "SNS" }),
            Some(
                "/ExpiryNotification/TopicArn: TopicArn is required when Enabled is true"
                    .to_string(),
            ),
        ),
        (
            "a FIFO topic",
            json!({
                "Enabled": true,
                "Channel": "SNS",
                "TopicArn": format!("arn:aws:sns:{REGION}:{ACCOUNT}:acm-inventory.fifo"),
            }),
            Some(
                "/ExpiryNotification/TopicArn: TopicArn must name a standard (non-FIFO) Amazon \
                 SNS topic"
                    .to_string(),
            ),
        ),
        (
            "a topic outside the home Region",
            json!({
                "Enabled": true,
                "Channel": "SNS",
                "TopicArn": format!("arn:aws:sns:eu-west-1:{ACCOUNT}:acm-inventory"),
            }),
            Some(format!(
                "/ExpiryNotification/TopicArn: TopicArn must name a topic in the home Region \
                 {REGION}"
            )),
        ),
        (
            "a topic in another account",
            json!({
                "Enabled": true,
                "Channel": "SNS",
                "TopicArn": format!("arn:aws:sns:{REGION}:123456789012:acm-inventory"),
            }),
            Some(format!(
                "/ExpiryNotification/TopicArn: TopicArn must name a topic in the management \
                 account {ACCOUNT}"
            )),
        ),
        (
            "a topic in another partition",
            json!({
                "Enabled": true,
                "Channel": "SNS",
                "TopicArn": format!("arn:aws-us-gov:sns:{REGION}:{ACCOUNT}:acm-inventory"),
            }),
            Some(
                "/ExpiryNotification/TopicArn: TopicArn must name a topic in the partition of \
                 the endpoint you call"
                    .to_string(),
            ),
        ),
        (
            "notifications turned off",
            json!({ "Enabled": false }),
            None,
        ),
    ];
    for days in ACCEPTED_LEAD_TIME_DAYS {
        cases.push((
            "an accepted LeadTimeDays",
            json!({
                "Enabled": true,
                "Channel": "SNS",
                "TopicArn": home_topic(),
                "LeadTimeDays": days,
            }),
            None,
        ));
    }
    for days in REJECTED_LEAD_TIME_DAYS {
        cases.push((
            "a LeadTimeDays inside the modelled range but outside the published set",
            json!({
                "Enabled": true,
                "Channel": "SNS",
                "TopicArn": home_topic(),
                "LeadTimeDays": days,
            }),
            Some("/ExpiryNotification/LeadTimeDays: LeadTimeDays must be 7, 30, 60, or 90".to_string()),
        ));
    }

    for (case, notification, refusal) in &cases {
        let router = inventory_router();
        let mut body = enable_everything();
        body["ExpiryNotification"] = notification.clone();
        let (status, response) = put(&router, &body).await;

        match refusal {
            Some(clause) => {
                assert_eq!(
                    status, 400,
                    "case {case:?} ({notification}): must be refused with 400, got {status} \
                     {response:?}"
                );
                assert_eq!(
                    error_code(&response),
                    "ValidationException",
                    "case {case:?} ({notification}): the refusal must be a ValidationException, \
                     got {response:?}"
                );
                assert_eq!(
                    error_message(&response),
                    *clause,
                    "case {case:?} ({notification}): expected {clause:?}, got {:?}",
                    error_message(&response)
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?} ({notification}): must be accepted, got {status} {response:?}"
                );
                let stored = get_ok(&router, case).await;
                assert_eq!(
                    stored["ExpiryNotification"]["Enabled"], notification["Enabled"],
                    "case {case:?} ({notification}): the setting must be reported as saved, got \
                     {stored:?}"
                );
            }
        }
    }
}

/// The verification outcome a save reports is a reading of Amazon SNS's own store: a topic
/// that service holds verifies, and one it does not holds fails — and until the outcome
/// falls due the configuration reports `PENDING_VERIFICATION`.
///
/// The topic is created through Amazon SNS's OWN API, so what this asserts against is a
/// topic that service returns, not a record this test wrote.
#[tokio::test]
async fn the_topic_verification_outcome_is_read_from_amazon_sns() {
    // (case, whether Amazon SNS is asked to create the topic, the outcome it settles at)
    let cases: &[(&str, bool, &str)] = &[
        ("a topic Amazon SNS holds", true, "VERIFIED"),
        ("a topic nothing created", false, "VERIFICATION_FAILED"),
    ];

    for (case, create, outcome) in cases {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        manage_an_organization(&engine);

        let topic = home_topic();
        if *create {
            let name = topic.rsplit(':').next().unwrap_or_default().to_string();
            let (status, body) = create_sns_topic(&router, &name).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateTopic must succeed, got {status} {body}"
            );
            assert!(
                body.contains(&topic),
                "case {case:?}: CreateTopic must answer with {topic}, got {body}"
            );
        }

        let mut request = enable_everything();
        request["ExpiryNotification"] = json!({
            "Enabled": true,
            "Channel": "SNS",
            "TopicArn": topic,
        });
        let answered = put_ok(&router, case, &request).await;
        assert_eq!(
            answered["LastDeliveryStatus"]["Status"],
            json!("PENDING_VERIFICATION"),
            "case {case:?}: the topic must still be being verified when the call returns, got \
             {answered:?}"
        );

        settle_owed_transitions(&engine);
        let settled = get_ok(&router, case).await;
        assert_eq!(
            settled["LastDeliveryStatus"]["Status"],
            json!(outcome),
            "case {case:?}: expected the verification to settle at {outcome}, got {settled:?}"
        );
    }
}

/// Turning collection off while the organization has a plan ends the PLAN at the end of
/// the billing period instead: collection stays on, the configuration's `Status` stays
/// `ENABLED`, Certificate actions go off at once, and the end is reported as a scheduled
/// change. Once that change falls due the plan is gone and collection is off with it.
///
/// The rows differ along what the stored configuration already held, because that is what
/// decides whether the `DISABLED` call changes any SAVED member at all: the row that
/// stores the shortest enabling request leaves every saved member equal to the stored one —
/// Certificate actions are already off and the reported `Status` stays `ENABLED` — so the
/// only thing the call changes is the plan, and it must still be applied rather than served
/// as a repeat. Repeating that call once the end IS scheduled changes the plan no further.
#[tokio::test]
async fn turning_collection_off_with_a_plan_ends_the_plan_at_the_end_of_the_period() {
    // (case, the LifecycleManagement the first save names)
    let rows: &[(&str, Option<&str>)] = &[
        ("Certificate actions turned on first", Some("ENABLED")),
        ("the shortest enabling request", None),
    ];

    for (case, lifecycle) in rows {
        let (router, engine) = inventory_router_with_engine();
        let mut first = enable_everything();
        if let Some(status) = lifecycle {
            first["LifecycleManagement"] = json!({ "Status": status });
        }
        put_ok(&router, case, &first).await;
        settle_owed_transitions(&engine);

        let mut off = enable_everything();
        off["Status"] = json!("DISABLED");
        // "With Status DISABLED, InventoryTier is ignored", so the call names none — which
        // is also what leaves every SAVED member of this row equal to the stored one.
        off.as_object_mut()
            .expect("an object")
            .remove("InventoryTier");
        let answered = put_ok(&router, case, &off).await;

        assert_eq!(
            answered["Status"],
            json!("ENABLED"),
            "case {case:?}: collection must stay on until the plan ends, got {answered:?}"
        );
        assert_eq!(
            answered["LifecycleManagement"]["Status"],
            json!("DISABLED"),
            "case {case:?}: Certificate actions must go off at once, got {answered:?}"
        );
        assert_eq!(
            answered["InventoryTierConfiguration"]["Status"],
            json!("ACTIVE"),
            "case {case:?}: the plan must still be in effect, got {answered:?}"
        );
        let effective_at =
            answered["InventoryTierConfiguration"]["ScheduledChange"]["EffectiveAt"].clone();
        assert!(
            effective_at.is_number(),
            "case {case:?}: the end of the plan must be reported as a scheduled change, got \
             {answered:?}"
        );
        assert_eq!(
            answered["InventoryTierConfiguration"]["ScheduledChange"]["Tier"],
            Value::Null,
            "case {case:?}: the plan ends with no plan to follow, got {answered:?}"
        );

        // "Repeating the DISABLED call before then does not change the plan again": the
        // same call once the end is scheduled reports the same end.
        settle_owed_transitions(&engine);
        let again = put_ok(&router, case, &off).await;
        assert_eq!(
            again["InventoryTierConfiguration"]["ScheduledChange"]["EffectiveAt"], effective_at,
            "case {case:?}: repeating the call must not move the plan's end, got {again:?}"
        );

        make_scheduled_plan_change_due(&engine, case);
        let ended = get_ok(&router, case).await;
        assert_eq!(
            ended["Status"],
            json!("DISABLED"),
            "case {case:?}: collection must stop when the plan ends, got {ended:?}"
        );
        assert_eq!(
            ended["InventoryTierConfiguration"],
            Value::Null,
            "case {case:?}: the organization must hold no plan, got {ended:?}"
        );
    }
}

/// A move between the two plans goes one way at once and the other at the end of the
/// billing period: "The first plan and a higher plan take effect immediately. A lower plan
/// takes effect at the end of the billing period." A first call with collection on must
/// name a plan at all.
#[tokio::test]
async fn a_higher_plan_takes_effect_at_once_and_a_lower_one_is_scheduled() {
    let first_call = inventory_router();
    let mut without_plan = enable_everything();
    without_plan
        .as_object_mut()
        .expect("an object")
        .remove("InventoryTier");
    let (status, response) = put(&first_call, &without_plan).await;
    assert_eq!(
        status, 400,
        "case \"a first call naming no plan\": expected 400, got {status} {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case \"a first call naming no plan\": the refusal must be a ValidationException, got \
         {response:?}"
    );

    // (case, the plan subscribed to first, the plan named next, whether it is scheduled)
    let cases: &[(&str, &str, &str, bool)] = &[
        ("Essentials then Pro", "ESSENTIALS", "PRO", false),
        ("Pro then Essentials", "PRO", "ESSENTIALS", true),
    ];

    for (case, first, next, scheduled) in cases {
        let (router, engine) = inventory_router_with_engine();
        let mut body = enable_everything();
        body["InventoryTier"] = json!(first);
        put_ok(&router, case, &body).await;
        settle_owed_transitions(&engine);

        body["InventoryTier"] = json!(next);
        let answered = put_ok(&router, case, &body).await;
        let plan = &answered["InventoryTierConfiguration"];

        if *scheduled {
            assert_eq!(
                plan["Tier"],
                json!(first),
                "case {case:?}: a lower plan must leave the plan in effect, got {answered:?}"
            );
            assert_eq!(
                plan["ScheduledChange"]["Tier"],
                json!(next),
                "case {case:?}: a lower plan must be scheduled, got {answered:?}"
            );
        } else {
            assert_eq!(
                plan["Tier"],
                json!(next),
                "case {case:?}: a higher plan must take effect at once, got {answered:?}"
            );
            assert_eq!(
                plan["ScheduledChange"],
                Value::Null,
                "case {case:?}: a higher plan is never scheduled, got {answered:?}"
            );
        }

        // While a change is scheduled, naming the plan in effect again is refused: the
        // scheduled change cannot be taken back.
        if *scheduled {
            settle_owed_transitions(&engine);
            body["InventoryTier"] = json!(first);
            let (status, response) = put(&router, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: naming the plan in effect while a change is scheduled must be \
                 refused, got {status} {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ConflictException",
                "case {case:?}: the refusal must be a ConflictException, got {response:?}"
            );
        }
    }

    // Both plans are reachable as a first subscription.
    for tier in INVENTORY_TIERS {
        let fresh = inventory_router();
        let mut body = enable_everything();
        body["InventoryTier"] = json!(tier);
        let answered = put_ok(&fresh, tier, &body).await;
        assert_eq!(
            answered["InventoryTierConfiguration"]["Tier"],
            json!(tier),
            "case {tier:?}: the plan subscribed to must be the one named, got {answered:?}"
        );
    }
}

/// Call Amazon SNS's `CreateTopic` over the wire, as a client of that service does, and
/// return `(status, body)`.
///
/// Amazon SNS speaks awsQuery, so the request is the form-encoded one its own clients
/// send: this test writes no state of that service's by hand.
async fn create_sns_topic(router: &MultiServiceRouter, name: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/sns/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(format!(
            "Action=CreateTopic&Version=2010-03-31&Name={name}"
        )))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(&response.into_body()).to_string(),
    )
}
