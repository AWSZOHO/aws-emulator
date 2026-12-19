// SPDX-License-Identifier: CC0-1.0

//! The recommendation surface a `RecommendationId` addresses — `GetRecommendation`,
//! `UpdateRecommendation`, `ListRecommendationEvents` — and the account health the whole
//! set of findings adds up to, `GetHealth`, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and what a finding reports is read back against the identity record it was
//! derived from.
//!
//! The rule these cases pin: no request creates a recommendation, so each one is identified
//! by the resource it is about and the mechanism it reports, and the `RecommendationId` the
//! listing hands out is the only name those operations take: the id resolves to the SAME
//! finding on every read, an id of no finding of the account is `NotFoundException`, a
//! decision is recorded only where Amazon SES proposed a change and only where it does not
//! conflict with where the finding stands, an accepted change is APPLIED to the resource's
//! own record, the history of a finding is the events its record carries and nothing else,
//! and the account's health is computed from exactly those findings.
//!
//! The tables below span what the rule generalises over: both mechanisms a finding is
//! derived for (the one Amazon SES proposes a change for and the one it does not), every
//! `RecommendationDecision`, a decision repeated and a decision changed, every
//! `RecommendationEventType`, both `SortOrder` values, a page of every size the history can
//! be walked in, both documented page-size bounds and one past each, and an account with no
//! finding, with open findings and with every finding fixed.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, DKIM_RECOMMENDATION_TITLE, HEALTH_REASON_NOT_APPLICABLE, HEALTH_STATUS_HEALTHY,
    HEALTH_STATUS_INSUFFICIENT_DATA, HEALTH_STATUS_WARNING, HEALTH_VITAL_DELIVERY,
    HEALTH_VITAL_ENGAGEMENT, HEALTH_VITAL_READINESS, MAX_HEALTH_SCORE,
    RECOMMENDATION_ACTION_STATUS_PENDING, RECOMMENDATION_ACTION_STATUS_SUCCESS,
    RECOMMENDATION_ACTION_TYPE_SES_MANAGED, RECOMMENDATION_EVENT_ACTION,
    RECOMMENDATION_EVENT_EVIDENCE, RECOMMENDATION_EVENT_OUTCOME, RECOMMENDATION_IMPACT_HIGH,
    RECOMMENDATION_STATUS_FIXED, RECOMMENDATION_STATUS_MONITORING, RECOMMENDATION_STATUS_OPEN,
    RECOMMENDATION_STATUS_REJECTED, RECOMMENDATION_TYPE_DKIM, RECOMMENDATION_TYPE_SPF,
    SPF_RECOMMENDATION_TITLE,
};

use crate::configuration_sets::{Reply, Ses};

/// The domain identity every case derives its findings from.
const DOMAIN: &str = "alpha.example.com";

/// The custom MAIL FROM domain Amazon SES configures when the account accepts the change it
/// proposed for the SPF finding: `MANAGED_MAIL_FROM_LABEL` under the identity's own domain.
const MANAGED_MAIL_FROM: &str = "mail.alpha.example.com";

/// How many points one open problem deducts from its vital, which is the deduction for the
/// impact every finding this service derives carries.
const POINTS_PER_PROBLEM: i64 = 25;

/// The emulator with one domain identity whose findings are both outstanding, and every
/// transition the clock owes it held out of reach so a case reading the state a mechanism
/// starts in cannot race the span it falls due in.
async fn one_identity() -> Ses {
    let ses = Ses::new();
    let created = ses
        .call(
            "POST",
            "/v2/email/identities",
            Some(json!({"EmailIdentity": DOMAIN})),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "expected the identity to be created, got {} {:?}",
        created.status,
        created.message()
    );
    hold_transitions_pending(&ses);
    ses
}

/// Move every transition the clock owes the identity out of reach.
fn hold_transitions_pending(ses: &Ses) {
    ses.with_store(|store| {
        let held = SystemTime::now() + Duration::from_secs(3600);
        if let Some(record) = store.identities.get_mut(&identity_key(DOMAIN)) {
            record.verification_due_at = held;
            if let Some(mail_from) = record.mail_from.as_mut() {
                mail_from.mx_lookup_due_at = held;
            }
        }
    });
}

/// Make the search for the custom MAIL FROM domain's MX record due, as the clock does once
/// the span has passed, without sleeping for it.
///
/// The instant the search settled is THIS one, so it is an instant after everything the case
/// has already done to the finding — a decision it recorded is part of the finding's history
/// and cannot be followed by an outcome that happened before it.
fn make_mx_lookup_due(ses: &Ses) {
    ses.with_store(|store| {
        let due = SystemTime::now();
        if let Some(record) = store.identities.get_mut(&identity_key(DOMAIN)) {
            if let Some(mail_from) = record.mail_from.as_mut() {
                mail_from.mx_lookup_due_at = due;
            }
        }
    });
}

/// Make the search for the identity's own DNS records due, which is what settles its DKIM
/// finding.
fn make_verification_due(ses: &Ses) {
    ses.with_store(|store| {
        let due = SystemTime::now() - Duration::from_secs(1);
        if let Some(record) = store.identities.get_mut(&identity_key(DOMAIN)) {
            record.verification_due_at = due;
        }
    });
}

/// `ListRecommendations` with no filter at all.
async fn list(ses: &Ses) -> Reply {
    ses.call("POST", "/v2/email/vdm/recommendations", Some(json!({})))
        .await
}

/// The id of the finding of `recommendation_type`, as the listing reports it.
async fn finding_id(ses: &Ses, recommendation_type: &str) -> String {
    let listed = list(ses).await;
    let recommendations = listed
        .member("Recommendations")
        .as_array()
        .cloned()
        .unwrap_or_default();
    recommendations
        .iter()
        .find(|finding| member(finding, "Type") == recommendation_type)
        .map(|finding| member(finding, "RecommendationId"))
        .unwrap_or_else(|| {
            panic!("the listing must report a {recommendation_type} finding, got {recommendations:?}")
        })
}

/// A string member of one reported object, or `""` when absent.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

async fn get_recommendation(ses: &Ses, id: &str) -> Reply {
    ses.call("GET", &format!("/v2/email/vdm/recommendations/{id}"), None)
        .await
}

async fn update_recommendation(ses: &Ses, id: &str, body: Value) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/vdm/recommendations/{id}"),
        Some(body),
    )
    .await
}

async fn list_events(ses: &Ses, id: &str, body: Value) -> Reply {
    ses.call(
        "POST",
        &format!("/v2/email/vdm/recommendations/{id}/events/list"),
        Some(body),
    )
    .await
}

async fn get_health(ses: &Ses) -> Reply {
    ses.call("GET", "/v2/email/vdm/health", None).await
}

/// The events one reply reported, as `(EventId, Type)` pairs in the order reported.
fn events(reply: &Reply) -> Vec<(String, String)> {
    reply
        .member("Events")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| (member(event, "EventId"), member(event, "Type")))
        .collect()
}

#[tokio::test]
async fn a_finding_is_read_back_whole_by_the_id_its_listing_reports() {
    // Both mechanisms a finding is derived for, with the title and the aspect of
    // deliverability each concerns. Every finding this service derives is of the sending
    // SETUP, which is the aspect `READINESS` covers.
    let cases: [(&str, &str, &str); 2] = [
        (RECOMMENDATION_TYPE_DKIM, DKIM_RECOMMENDATION_TITLE, HEALTH_VITAL_READINESS),
        (RECOMMENDATION_TYPE_SPF, SPF_RECOMMENDATION_TITLE, HEALTH_VITAL_READINESS),
    ];
    let ses = one_identity().await;
    let listed = list(&ses).await;
    let reported = listed
        .member("Recommendations")
        .as_array()
        .cloned()
        .unwrap_or_default();

    for (case, title, vital) in cases {
        let listed_finding = reported
            .iter()
            .find(|finding| member(finding, "Type") == case)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the finding"));
        let id = member(listed_finding, "RecommendationId");
        assert!(
            !id.is_empty() && id.len() <= 64,
            "case {case:?}: expected an id within the modelled bound, got {id:?}"
        );

        let read = get_recommendation(&ses, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {:?}",
            read.status,
            read.message()
        );
        let details = read.member("Recommendation");
        for (name, expected) in [
            ("RecommendationId", id.clone()),
            ("Type", case.to_string()),
            ("Title", title.to_string()),
            ("Vital", vital.to_string()),
            ("Impact", RECOMMENDATION_IMPACT_HIGH.to_string()),
            ("Status", RECOMMENDATION_STATUS_OPEN.to_string()),
            ("ResourceArn", member(listed_finding, "ResourceArn")),
            ("Description", member(listed_finding, "Description")),
            (
                "CreatedTimestamp",
                member(listed_finding, "CreatedTimestamp"),
            ),
        ] {
            assert_eq!(
                member(&details, name),
                expected,
                "case {case:?}: expected {name} {expected:?}, got {:?}",
                member(&details, name)
            );
        }
        assert!(
            !member(&details, "SuccessCondition").is_empty(),
            "case {case:?}: expected the condition that settles the finding, got {details:?}"
        );
        // Reading a finding reports it and changes nothing, so the same id reads the same
        // way again.
        let again = get_recommendation(&ses, &id).await;
        assert_eq!(
            again.member("Recommendation"),
            details,
            "case {case:?}: a read must leave the finding as it was, got {:?}",
            again.member("Recommendation")
        );
    }

    // An id of no finding of the account is an id of nothing, whatever it is shaped like.
    for (case, id) in [
        ("an id this account never handed out", "0".repeat(32)),
        ("an id of the longest form the model admits", "f".repeat(64)),
    ] {
        let read = get_recommendation(&ses, &id).await;
        assert_eq!(
            (read.status, read.error_code().as_str()),
            (404, "NotFoundException"),
            "case {case:?}: expected the modelled 404, got {} {:?}",
            read.status,
            read.message()
        );
        assert_eq!(
            read.message(),
            format!("Recommendation with id: {id} doesn't exist."),
            "case {case:?}: expected the service's own sentence, got {:?}",
            read.message()
        );
    }
}

#[tokio::test]
async fn amazon_ses_proposes_a_change_only_where_it_can_make_it_itself() {
    // The DKIM records are published in the account's own DNS zone, which Amazon SES does
    // not write, so it proposes no change for that finding; a custom MAIL FROM domain is
    // part of Amazon SES's own configuration of the identity, so it proposes that one.
    let cases: [(&str, bool); 2] = [
        (RECOMMENDATION_TYPE_DKIM, false),
        (RECOMMENDATION_TYPE_SPF, true),
    ];
    let ses = one_identity().await;
    for (case, proposes) in cases {
        let id = finding_id(&ses, case).await;
        let read = get_recommendation(&ses, &id).await;
        let action = read
            .pointer("/Recommendation/Action")
            .unwrap_or(Value::Null);
        assert_eq!(
            !action.is_null(),
            proposes,
            "case {case:?}: expected a proposed change {proposes}, got {action:?}"
        );
        if proposes {
            assert_eq!(
                (
                    member(&action, "ActionType"),
                    member(&action, "Status"),
                ),
                (
                    RECOMMENDATION_ACTION_TYPE_SES_MANAGED.to_string(),
                    RECOMMENDATION_ACTION_STATUS_PENDING.to_string()
                ),
                "case {case:?}: expected an unexecuted Amazon-SES-managed change, got {action:?}"
            );
            assert!(
                member(&action, "Description").contains(MANAGED_MAIL_FROM),
                "case {case:?}: the proposal must name the domain it configures, got {action:?}"
            );
        }
    }
}

#[tokio::test]
async fn recording_a_decision_moves_the_finding_and_applies_the_change() {
    // Every decision a caller may record on a change Amazon SES proposed, with the status
    // it leaves the finding in and whether Amazon SES applied the change.
    let cases: [(&str, &str, bool); 2] = [
        ("ACCEPTED", RECOMMENDATION_STATUS_MONITORING, true),
        ("REJECTED", RECOMMENDATION_STATUS_REJECTED, false),
    ];
    for (decision, expected_status, applied) in cases {
        let ses = one_identity().await;
        let id = finding_id(&ses, RECOMMENDATION_TYPE_SPF).await;
        let recorded = update_recommendation(&ses, &id, json!({"Status": decision})).await;
        assert_eq!(
            recorded.status,
            200,
            "case {decision:?}: expected HTTP 200, got {} {:?}",
            recorded.status,
            recorded.message()
        );
        assert!(
            recorded.is_empty_body(),
            "case {decision:?}: expected an empty body, got {:?}",
            recorded.member("Status")
        );

        hold_transitions_pending(&ses);
        let read = get_recommendation(&ses, &id).await;
        assert_eq!(
            member(&read.member("Recommendation"), "Status"),
            expected_status,
            "case {decision:?}: expected the finding in {expected_status}, got {:?}",
            read.member("Recommendation")
        );
        assert_eq!(
            read.pointer("/Recommendation/Action/Status")
                .and_then(|status| status.as_str().map(str::to_string))
                .unwrap_or_default(),
            match applied {
                true => RECOMMENDATION_ACTION_STATUS_SUCCESS,
                false => RECOMMENDATION_ACTION_STATUS_PENDING,
            },
            "case {decision:?}: expected the execution status of the change to follow the decision, got {:?}",
            read.pointer("/Recommendation/Action")
        );

        // The change is one Amazon SES makes to the identity's own configuration, so an
        // accepted one is there to be read back through the identity itself.
        let identity = ses
            .call("GET", &format!("/v2/email/identities/{DOMAIN}"), None)
            .await;
        let configured = identity
            .pointer("/MailFromAttributes/MailFromDomain")
            .and_then(|domain| domain.as_str().map(str::to_string))
            .unwrap_or_default();
        assert_eq!(
            configured,
            match applied {
                true => MANAGED_MAIL_FROM.to_string(),
                false => String::new(),
            },
            "case {decision:?}: expected the identity's custom MAIL FROM domain to follow the decision, got {configured:?}"
        );

        // Repeating a recorded decision preserves it, and the finding stands where it was.
        let repeated = update_recommendation(&ses, &id, json!({"Status": decision})).await;
        assert_eq!(
            repeated.status,
            200,
            "case {decision:?}: repeating the decision must be accepted, got {} {:?}",
            repeated.status,
            repeated.message()
        );
        hold_transitions_pending(&ses);
        assert_eq!(
            member(
                &get_recommendation(&ses, &id).await.member("Recommendation"),
                "Status"
            ),
            expected_status,
            "case {decision:?}: expected the repeated decision to change nothing"
        );
    }
}

#[tokio::test]
async fn an_accepted_change_settles_the_finding_once_its_success_condition_is_met() {
    let ses = one_identity().await;
    let id = finding_id(&ses, RECOMMENDATION_TYPE_SPF).await;
    update_recommendation(&ses, &id, json!({"Status": "ACCEPTED"})).await;
    // The success condition of this finding is that Amazon SES finds the MX record of the
    // domain it configured: a search the clock owes, made due here rather than slept out.
    make_mx_lookup_due(&ses);
    let settled = get_recommendation(&ses, &id).await;
    assert_eq!(
        member(&settled.member("Recommendation"), "Status"),
        RECOMMENDATION_STATUS_FIXED,
        "expected the finding to be fixed once the search settled, got {:?}",
        settled.member("Recommendation")
    );
    // A finding that is settled has nothing left to decide.
    let late = update_recommendation(&ses, &id, json!({"Status": "REJECTED"})).await;
    assert_eq!(
        (late.status, late.error_code().as_str()),
        (409, "ConflictException"),
        "expected the modelled conflict, got {} {:?}",
        late.status,
        late.message()
    );
}

#[tokio::test]
async fn a_decision_amazon_ses_cannot_record_is_refused() {
    let ses = one_identity().await;
    let spf = finding_id(&ses, RECOMMENDATION_TYPE_SPF).await;
    let dkim = finding_id(&ses, RECOMMENDATION_TYPE_DKIM).await;
    // `(case, the finding addressed, the request body, the status and error shape)`.
    let cases: Vec<(&str, String, Value, u16, &str)> = vec![
        (
            "a request that records no decision at all",
            spf.clone(),
            json!({}),
            400,
            "BadRequestException",
        ),
        (
            "a decision outside the modelled value set",
            spf.clone(),
            json!({"Status": "APPROVED"}),
            400,
            "BadRequestException",
        ),
        (
            "a finding Amazon SES proposes no change for",
            dkim.clone(),
            json!({"Status": "ACCEPTED"}),
            404,
            "NotFoundException",
        ),
        (
            "an id of no finding of this account",
            "0".repeat(32),
            json!({"Status": "ACCEPTED"}),
            404,
            "NotFoundException",
        ),
        (
            "the reserved decision",
            spf.clone(),
            json!({"Status": "REVERTED"}),
            409,
            "ConflictException",
        ),
    ];
    for (case, id, body, status, error) in cases {
        let refused = update_recommendation(&ses, &id, body).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (status, error),
            "case {case:?}: expected HTTP {status} {error}, got {} {:?}",
            refused.status,
            refused.message()
        );
        assert!(
            !refused.message().is_empty(),
            "case {case:?}: expected a refusal that says why, got {:?}",
            refused.message()
        );
    }

    // A decision that is not the one already recorded conflicts with where the finding
    // stands, and the recorded one stays.
    update_recommendation(&ses, &spf, json!({"Status": "REJECTED"})).await;
    hold_transitions_pending(&ses);
    let changed = update_recommendation(&ses, &spf, json!({"Status": "ACCEPTED"})).await;
    assert_eq!(
        (changed.status, changed.error_code().as_str()),
        (409, "ConflictException"),
        "case a changed decision: expected the modelled conflict, got {} {:?}",
        changed.status,
        changed.message()
    );
    assert_eq!(
        member(
            &get_recommendation(&ses, &spf).await.member("Recommendation"),
            "Status"
        ),
        RECOMMENDATION_STATUS_REJECTED,
        "case a changed decision: the recorded decision must stand"
    );
}

#[tokio::test]
async fn the_history_of_a_finding_is_what_happened_to_it() {
    let ses = one_identity().await;
    let id = finding_id(&ses, RECOMMENDATION_TYPE_SPF).await;

    // A finding nothing has happened to since it was raised carries just what Amazon SES
    // observed.
    let raised = list_events(&ses, &id, json!({"SortOrder": "ASCENDING"})).await;
    assert_eq!(
        events(&raised)
            .iter()
            .map(|(_, kind)| kind.clone())
            .collect::<Vec<_>>(),
        vec![RECOMMENDATION_EVENT_EVIDENCE.to_string()],
        "case raised: expected the evidence alone, got {:?}",
        events(&raised)
    );

    // A decision and the change it settles each add one.
    update_recommendation(&ses, &id, json!({"Status": "ACCEPTED"})).await;
    make_mx_lookup_due(&ses);
    let whole = list_events(&ses, &id, json!({"SortOrder": "ASCENDING"})).await;
    let ordered: Vec<String> = events(&whole).iter().map(|(_, kind)| kind.clone()).collect();
    assert_eq!(
        ordered,
        vec![
            RECOMMENDATION_EVENT_EVIDENCE.to_string(),
            RECOMMENDATION_EVENT_ACTION.to_string(),
            RECOMMENDATION_EVENT_OUTCOME.to_string(),
        ],
        "case settled: expected the whole history oldest first, got {:?}",
        events(&whole)
    );
    let ids: Vec<String> = events(&whole).iter().map(|(id, _)| id.clone()).collect();
    assert!(
        ids.iter().all(|id| !id.is_empty()) && {
            let mut unique = ids.clone();
            unique.sort();
            unique.dedup();
            unique.len() == ids.len()
        },
        "case settled: every event must carry an id of its own, got {ids:?}"
    );

    // The default order is the newest event first, and the request can ask for either.
    let defaulted = list_events(&ses, &id, json!({})).await;
    let mut newest_first = ordered.clone();
    newest_first.reverse();
    assert_eq!(
        events(&defaulted)
            .iter()
            .map(|(_, kind)| kind.clone())
            .collect::<Vec<_>>(),
        newest_first,
        "case default order: expected the newest event first, got {:?}",
        events(&defaulted)
    );

    // Each type lists only its own events.
    for kind in [
        RECOMMENDATION_EVENT_EVIDENCE,
        RECOMMENDATION_EVENT_ACTION,
        RECOMMENDATION_EVENT_OUTCOME,
    ] {
        let only = list_events(&ses, &id, json!({"Type": kind})).await;
        assert_eq!(
            events(&only)
                .iter()
                .map(|(_, listed)| listed.clone())
                .collect::<Vec<_>>(),
            vec![kind.to_string()],
            "case {kind:?}: expected only the events of that type, got {:?}",
            events(&only)
        );
    }

    // A walk of the history in pages of every size reports every event once, in order.
    for size in 1..=3 {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({"PageSize": size, "SortOrder": "ASCENDING"});
            if let Some(token) = token.as_deref() {
                body["NextToken"] = json!(token);
            }
            let page = list_events(&ses, &id, body).await;
            assert!(
                events(&page).len() <= size as usize,
                "case page size {size}: a page must hold at most the size asked for, got {:?}",
                events(&page)
            );
            walked.extend(events(&page).into_iter().map(|(_, kind)| kind));
            token = page
                .member("NextToken")
                .as_str()
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, ordered,
            "case page size {size}: expected the whole history once, in order, got {walked:?}"
        );
    }

    // `(case, the request body, the message the refusal must carry)`.
    let refusals: Vec<(&str, Value, &str)> = vec![
        (
            "a page size below the documented range",
            json!({"PageSize": 0}),
            "The page size must be between 1 and 100",
        ),
        (
            "a page size that is not a count of items at all",
            json!({"PageSize": -1}),
            "The page size must be between 1 and 100",
        ),
        (
            "a page size above the documented range",
            json!({"PageSize": 101}),
            "The page size must be between 1 and 100",
        ),
        (
            "a token this listing never handed out",
            json!({"NextToken": "bm90LWEtdG9rZW4="}),
            "Invalid next token.",
        ),
    ];
    for (case, body, expected) in refusals {
        let refused = list_events(&ses, &id, body).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected the modelled 400, got {} {:?}",
            refused.status,
            refused.message()
        );
        assert_eq!(
            refused.message(),
            expected,
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            refused.message()
        );
    }
    // Both documented page-size bounds are inside the range.
    for size in [1, 100] {
        let accepted = list_events(&ses, &id, json!({"PageSize": size})).await;
        assert_eq!(
            accepted.status, 200,
            "case page size {size}: expected the documented bound to be accepted, got {} {:?}",
            accepted.status,
            accepted.message()
        );
    }
    // A history of an id of no finding of the account is a history of nothing.
    let unknown = list_events(&ses, &"0".repeat(32), json!({})).await;
    assert_eq!(
        (unknown.status, unknown.error_code().as_str()),
        (404, "NotFoundException"),
        "case an unknown id: expected the modelled 404, got {} {:?}",
        unknown.status,
        unknown.message()
    );
}

#[tokio::test]
async fn the_account_health_is_what_its_findings_add_up_to() {
    // An account with no resource whose setup Amazon SES keeps records for has nothing to
    // assess.
    let empty = Ses::new();
    let unassessed = get_health(&empty).await;
    assert_eq!(
        unassessed.status, 200,
        "case empty account: expected HTTP 200, got {} {:?}",
        unassessed.status,
        unassessed.message()
    );
    assert_eq!(
        unassessed
            .member("Status")
            .as_str()
            .unwrap_or_default()
            .to_string(),
        HEALTH_STATUS_INSUFFICIENT_DATA.to_string(),
        "case empty account: expected insufficient information, got {:?}",
        unassessed.member("Status")
    );
    assert_eq!(
        unassessed.member("Score"),
        Value::Null,
        "case empty account: expected no score to report, got {:?}",
        unassessed.member("Score")
    );
    let vitals = unassessed
        .member("Vitals")
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        vitals
            .iter()
            .map(|vital| member(vital, "VitalName"))
            .collect::<Vec<_>>(),
        vec![
            HEALTH_VITAL_READINESS.to_string(),
            HEALTH_VITAL_DELIVERY.to_string(),
            HEALTH_VITAL_ENGAGEMENT.to_string(),
        ],
        "case empty account: expected every deliverability category, got {vitals:?}"
    );
    for vital in &vitals {
        assert_eq!(
            (member(vital, "Status"), member(vital, "Reason")),
            (
                HEALTH_STATUS_INSUFFICIENT_DATA.to_string(),
                HEALTH_REASON_NOT_APPLICABLE.to_string()
            ),
            "case empty account: a vital with nothing to assess must say so, got {vital:?}"
        );
    }

    // An account whose findings are outstanding has them as the problems that lower the
    // one vital they concern, each naming the findings it is about.
    let ses = one_identity().await;
    let open = get_health(&ses).await;
    let readiness = open
        .member("Vitals")
        .as_array()
        .and_then(|vitals| vitals.first().cloned())
        .unwrap_or(Value::Null);
    let issues = readiness
        .get("Issues")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        issues
            .iter()
            .map(|issue| member(issue, "Title"))
            .collect::<Vec<_>>(),
        vec![
            DKIM_RECOMMENDATION_TITLE.to_string(),
            SPF_RECOMMENDATION_TITLE.to_string(),
        ],
        "case open findings: expected one problem per outstanding mechanism, got {issues:?}"
    );
    for issue in &issues {
        let ids = issue
            .get("RecommendationIds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            ids.len(),
            1,
            "case open findings: expected one finding per affected resource, got {ids:?}"
        );
        let id = ids[0].as_str().unwrap_or_default();
        let read = get_recommendation(&ses, id).await;
        assert_eq!(
            read.status, 200,
            "case open findings: every id a problem names must address a finding, got {} for {id:?}",
            read.status
        );
    }
    let deducted: i64 = issues
        .iter()
        .map(|issue| issue.get("Points").and_then(Value::as_i64).unwrap_or_default())
        .sum();
    assert_eq!(
        deducted,
        POINTS_PER_PROBLEM * 2,
        "case open findings: expected every problem to deduct its points, got {issues:?}"
    );
    let max_score = readiness
        .get("MaxScore")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let score = readiness
        .get("Score")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    assert_eq!(
        (max_score, max_score - score),
        (i64::from(MAX_HEALTH_SCORE), deducted),
        "case open findings: the points deducted must be the difference the vital lost, got {readiness:?}"
    );
    assert_eq!(
        (
            open.member("Status").as_str().unwrap_or_default().to_string(),
            open.member("Score").as_i64().unwrap_or_default()
        ),
        (HEALTH_STATUS_WARNING.to_string(), score),
        "case open findings: expected the account to need attention and to score the sum of its vitals, got {:?}",
        open.member("Status")
    );
    assert!(
        open.member("LastUpdatedTimestamp") != Value::Null,
        "case open findings: expected the instant the health last changed, got {:?}",
        open.member("LastUpdatedTimestamp")
    );

    // And an account with nothing left to fix is healthy, with the whole score.
    ses.call(
        "PUT",
        &format!("/v2/email/identities/{DOMAIN}/mail-from"),
        Some(json!({"MailFromDomain": MANAGED_MAIL_FROM})),
    )
    .await;
    make_mx_lookup_due(&ses);
    make_verification_due(&ses);
    let healthy = get_health(&ses).await;
    assert_eq!(
        (
            healthy.member("Status").as_str().unwrap_or_default().to_string(),
            healthy.member("Score").as_i64().unwrap_or_default()
        ),
        (
            HEALTH_STATUS_HEALTHY.to_string(),
            i64::from(MAX_HEALTH_SCORE)
        ),
        "case every finding fixed: expected nothing to fix and the whole score, got {:?}",
        healthy.member("Vitals")
    );
}
