// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how the event-subscription front door READS the values a request
//! carries: which of them it refuses, in what order it resolves the resources they name, and
//! which members the subscription it answers with carries at all.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (through `db_instances::emulator`, the one mounting helper
//! this test target has), and each request is a real awsQuery form POST carrying the SigV4
//! credential scope the router keys on. The assertions read the XML the emulator answers
//! with, so a handler that computed nothing could not pass them.
//!
//! The rules under test, each over the whole class it holds for rather than the one call that
//! showed it:
//!
//! 1. A member the API documents as not currently supported is ACCEPTED and IGNORED, never
//!    refused: `DescribeEventCategories` declares no error at all
//!    (`smithy_query(query="operation", operation="DescribeEventCategories")`), so a request
//!    carrying `Filters` is answered with the same report as the request without it and only
//!    `SourceType` narrows what is reported.
//! 2. A source identifier a request names is a REFERENCE, so it is resolved rather than held
//!    to the identifier grammar this service's create members publish: a value outside that
//!    grammar names no stored source of the subscription's source type, which is the modelled
//!    `SourceNotFoundFault` (HTTP 404, awsQuery code `SourceNotFound`), and for a source type
//!    this service resolves nothing against it is stored exactly as sent.
//! 3. A list member the subscription holds no entries in is OMITTED from the answer rather
//!    than serialized empty, so removing the last source leaves no `SourceIdsList` on either
//!    the operation's own answer or a following read.
//! 4. An operation that acts ON a subscription resolves THAT subscription before it validates
//!    any other resource the request names, so an unknown name is reported as
//!    `SubscriptionNotFoundFault` whatever else the same request carries.
//! 5. A required parameter that arrives PRESENT but blank is refused as a missing parameter —
//!    with the sentence this front door answers every blank parameter with — rather than by
//!    the member's length ceiling, and the refusal changes nothing.

use service_com_amazonaws_rds_amazonrdsv19::state::EVENT_SUBSCRIPTION_SOURCE_TYPES;

use crate::db_instances::{
    call, call_in, emulator, expect_error, expect_ok, member_names, subtrees, text, texts, REGION,
};
use crate::event_subscription_sources::{
    add_source, create_subscription, described_source_ids, seed_sources, topic_arn,
    SEEDED_CLUSTER, SEEDED_PARAMETER_GROUP, SEEDED_SNAPSHOT,
};

// ---------------------------------------------------------------------------
// Rule 1: Filters is accepted and ignored
// ---------------------------------------------------------------------------

/// One row of the filter table: the `Filters` entries one request carries.
struct FilterCase {
    case: &'static str,
    /// Each entry's `Name` and its `Values`, in the order the request carries them.
    filters: &'static [(&'static str, &'static [&'static str])],
}

/// The rows differ along what the rule generalises over: how many filter entries the request
/// carries, how many values each carries, and whether the name is one a report of this service
/// publishes elsewhere (`source-type`, `event-category`, `db-instance-id`), a name no report
/// publishes at all, or a value that selects nothing.
const FILTER_CASES: &[FilterCase] = &[
    FilterCase {
        case: "one filter on a name this service uses elsewhere",
        filters: &[("source-type", &["db-instance"])],
    },
    FilterCase {
        case: "one filter whose value names no category",
        filters: &[("event-category", &["no-such-category"])],
    },
    FilterCase {
        case: "one filter carrying three values",
        filters: &[("event-category", &["backup", "failover", "deletion"])],
    },
    FilterCase {
        case: "two filters at once",
        filters: &[
            ("source-type", &["db-cluster"]),
            ("event-category", &["backup"]),
        ],
    },
    FilterCase {
        case: "a filter name no report of this service publishes",
        filters: &[("not-a-filter-at-all", &["anything"])],
    },
    FilterCase {
        case: "a filter whose value is empty text",
        filters: &[("source-type", &[""])],
    },
];

/// The `Filters.Filter.N.*` parameters one row sends.
fn filter_params(filters: &[(&str, &[&str])]) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = Vec::new();
    for (index, (name, values)) in filters.iter().enumerate() {
        params.push((
            format!("Filters.Filter.{}.Name", index + 1),
            (*name).to_string(),
        ));
        for (at, value) in values.iter().enumerate() {
            params.push((
                format!("Filters.Filter.{}.Values.Value.{}", index + 1, at + 1),
                (*value).to_string(),
            ));
        }
    }
    params
}

#[tokio::test]
async fn describe_event_categories_accepts_and_ignores_every_filter() {
    let router = emulator();

    // The scopes the report is read in: the whole catalog, and three single source types —
    // including `db-parameter-group` and `db-cluster`, which the filtered reads below narrow
    // nothing further within.
    for scope in [
        None,
        Some("db-instance"),
        Some("db-parameter-group"),
        Some("db-cluster"),
    ] {
        let scoped = |extra: Vec<(String, String)>| {
            let mut params: Vec<(String, String)> = Vec::new();
            if let Some(source_type) = scope {
                params.push(("SourceType".to_string(), source_type.to_string()));
            }
            params.extend(extra);
            params
        };
        let case = format!("the {scope:?} scope with no filter");
        let unfiltered = expect_ok(
            &case,
            call(&router, "DescribeEventCategories", &scoped(Vec::new())).await,
        );
        let expected_types = texts(&unfiltered, "SourceType");
        let expected_categories = texts(&unfiltered, "EventCategory");
        assert!(
            !expected_categories.is_empty(),
            "case {case:?}: expected the scope to report categories at all, got {unfiltered}"
        );

        for row in FILTER_CASES {
            let case = format!("{} in the {scope:?} scope", row.case);
            let filtered = expect_ok(
                &case,
                call(
                    &router,
                    "DescribeEventCategories",
                    &scoped(filter_params(row.filters)),
                )
                .await,
            );
            assert_eq!(
                texts(&filtered, "SourceType"),
                expected_types,
                "case {case:?}: expected the same source types as the unfiltered report \
                 ({expected_types:?}), got {filtered}"
            );
            assert_eq!(
                texts(&filtered, "EventCategory"),
                expected_categories,
                "case {case:?}: expected the same categories as the unfiltered report, got \
                 {filtered}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: a source identifier is resolved, not held to the identifier grammar
// ---------------------------------------------------------------------------

/// Identifiers outside the grammar this service's create members publish ("must begin with a
/// letter … must not end with a hyphen or contain two consecutive hyphens"), one per clause of
/// it plus a value outside its alphabet: each of these names a source that does not exist, not
/// a malformed request.
const MALFORMED_SOURCE_IDS: &[(&str, &str)] = &[
    ("a leading digit", "7emu-absent-source"),
    ("a trailing hyphen", "emu-absent-source-"),
    ("two consecutive hyphens", "emu--absent-source"),
    ("a character outside the alphabet", "emu_absent_source"),
    ("a leading hyphen", "-emu-absent-source"),
];

/// The message the `SourceNotFoundFault` carries: fixed text, then the identifier the request
/// named, carried verbatim.
fn source_not_found_message(source_identifier: &str) -> String {
    format!("Could not find source :{source_identifier}")
}

/// The source types a source identifier is resolved against — the published list this service
/// serves (`EVENT_SUBSCRIPTION_SOURCE_TYPES`, from
/// `CreateEventSubscriptionMessage$SourceType`'s own value list) narrowed to the ones this
/// test seeds a resource of, including `db-cluster-snapshot`, which the issue cited none of.
const RESOLVED_SOURCE_TYPES: &[&str] = &[
    "db-instance",
    "db-parameter-group",
    "db-cluster",
    "db-snapshot",
];

#[tokio::test]
async fn a_source_id_outside_the_identifier_grammar_is_a_source_that_does_not_exist() {
    let router = emulator();
    seed_sources(&router).await;

    for source_type in RESOLVED_SOURCE_TYPES {
        assert!(
            EVENT_SUBSCRIPTION_SOURCE_TYPES.contains(source_type),
            "case {source_type:?}: the rows must name source types a subscription may name, \
             got {EVENT_SUBSCRIPTION_SOURCE_TYPES:?}"
        );
    }

    // The create: every malformed entry, against every source type this service resolves one
    // against, is the modelled 404 and stores no subscription at all.
    for (index, source_type) in RESOLVED_SOURCE_TYPES.iter().enumerate() {
        for (shape, source_id) in MALFORMED_SOURCE_IDS {
            let case = format!("{shape} on a {source_type} subscription, created");
            let name = format!("emu-resolve-create-{index}");
            let body = expect_error(
                &case,
                create_subscription(&router, REGION, &name, Some(source_type), &[source_id]).await,
                404,
                "SourceNotFound",
            );
            let message = text(&body, "Message");
            assert_eq!(
                message,
                source_not_found_message(source_id),
                "case {case:?}: expected the fixed text and the identifier the request named, \
                 got {message:?}"
            );
            // The refused create stored nothing, which the name's own read reports.
            let absent = expect_error(
                &case,
                call(
                    &router,
                    "DescribeEventSubscriptions",
                    &[("SubscriptionName", name.as_str())],
                )
                .await,
                404,
                "SubscriptionNotFound",
            );
            assert_eq!(
                text(&absent, "Message"),
                format!("Event Subscription {name} not found."),
                "case {case:?}: expected the read to name the subscription nothing created, \
                 got {absent}"
            );
        }
    }

    // The add resolves the same identifier the same way, against a subscription that exists.
    let held = "emu-resolve-add";
    expect_ok(
        "a db-instance subscription the adds resolve against",
        create_subscription(&router, REGION, held, Some("db-instance"), &[]).await,
    );
    for (shape, source_id) in MALFORMED_SOURCE_IDS {
        let case = format!("{shape}, added");
        let body = expect_error(
            &case,
            add_source(&router, held, source_id).await,
            404,
            "SourceNotFound",
        );
        assert_eq!(
            text(&body, "Message"),
            source_not_found_message(source_id),
            "case {case:?}: expected the same fault wording as the create's, got {body}"
        );
    }
    let reported = described_source_ids(&router, "after the refused adds", held).await;
    assert!(
        reported.is_empty(),
        "expected the refused adds to store no source, got {reported:?}"
    );

    // The removal resolves against the subscription's OWN sources, so an identifier outside
    // the grammar is simply one the subscription does not cover.
    let removal = expect_error(
        "a malformed identifier, removed",
        call(
            &router,
            "RemoveSourceIdentifierFromSubscription",
            &[
                ("SubscriptionName", held),
                ("SourceIdentifier", "7emu-absent-source"),
            ],
        )
        .await,
        404,
        "SourceNotFound",
    );
    assert_eq!(
        text(&removal, "Code"),
        "SourceNotFound",
        "expected the removal to report the source and not the request, got {removal}"
    );

    // And the same text, for a source type this service resolves NOTHING against, is stored
    // as sent: the refusals above are about resolution, not about the text's shape.
    let stored = expect_ok(
        "a malformed identifier on a source type nothing resolves",
        create_subscription(
            &router,
            REGION,
            "emu-resolve-unresolved",
            Some("db-security-group"),
            &["7emu--absent-source-"],
        )
        .await,
    );
    assert_eq!(
        texts(&stored, "SourceId"),
        vec!["7emu--absent-source-".to_string()],
        "expected the identifier to be stored exactly as sent, got {stored}"
    );
    let reported = described_source_ids(
        &router,
        "the stored identifier of an unresolved type",
        "emu-resolve-unresolved",
    )
    .await;
    assert_eq!(
        reported,
        vec!["7emu--absent-source-".to_string()],
        "expected the read to report the stored identifier, got {reported:?}"
    );
}

// ---------------------------------------------------------------------------
// Rule 3: an empty list member is omitted, not serialized empty
// ---------------------------------------------------------------------------

/// One row of the source-list table: the subscription the row builds, the identifiers it
/// removes one call each, and whether a `SourceIdsList` is left.
struct SourceListCase {
    case: &'static str,
    source_type: Option<&'static str>,
    seeded: &'static [&'static str],
    removed: &'static [&'static str],
    /// The sources left afterwards; empty means the member must be absent entirely.
    left: &'static [&'static str],
}

/// The rows differ along the source type (two resolved against stored resources, one this
/// service holds no records of, and none at all), how many sources the subscription carried,
/// and how many of them are removed.
const SOURCE_LIST_CASES: &[SourceListCase] = &[
    SourceListCase {
        case: "a subscription created with no sources at all",
        source_type: Some("db-instance"),
        seeded: &[],
        removed: &[],
        left: &[],
    },
    SourceListCase {
        case: "a subscription that names no source type",
        source_type: None,
        seeded: &[],
        removed: &[],
        left: &[],
    },
    SourceListCase {
        case: "the only source removed",
        source_type: Some("db-parameter-group"),
        seeded: &[SEEDED_PARAMETER_GROUP],
        removed: &[SEEDED_PARAMETER_GROUP],
        left: &[],
    },
    SourceListCase {
        case: "one of two removed, the other left",
        source_type: Some("db-security-group"),
        seeded: &["emu-list-secgrp-a", "emu-list-secgrp-b"],
        removed: &["emu-list-secgrp-a"],
        left: &["emu-list-secgrp-b"],
    },
    SourceListCase {
        case: "both of two removed, one call each",
        source_type: Some("db-security-group"),
        seeded: &["emu-list-secgrp-a", "emu-list-secgrp-b"],
        removed: &["emu-list-secgrp-b", "emu-list-secgrp-a"],
        left: &[],
    },
    SourceListCase {
        case: "a cluster source removed",
        source_type: Some("db-cluster"),
        seeded: &[SEEDED_CLUSTER],
        removed: &[SEEDED_CLUSTER],
        left: &[],
    },
    SourceListCase {
        case: "a snapshot source removed",
        source_type: Some("db-snapshot"),
        seeded: &[SEEDED_SNAPSHOT],
        removed: &[SEEDED_SNAPSHOT],
        left: &[],
    },
];

/// The members the one `EventSubscription` in `xml` carries, in reported order.
fn subscription_members(case: &str, xml: &str) -> Vec<String> {
    let found = subtrees(xml, "EventSubscription");
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one EventSubscription, got {xml}"
    );
    member_names(&found[0])
}

/// Assert what one answered subscription says about its source list: the entries it reports,
/// and the member's presence — absent entirely when there are none.
fn assert_source_list(case: &str, xml: &str, left: &[&str]) {
    let reported = texts(xml, "SourceId");
    let expected: Vec<String> = left.iter().map(|source| (*source).to_string()).collect();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the sources {expected:?}, got {reported:?} in {xml}"
    );
    let members = subscription_members(case, xml);
    assert_eq!(
        members.contains(&"SourceIdsList".to_string()),
        !left.is_empty(),
        "case {case:?}: expected SourceIdsList to be {} the answer, got the members \
         {members:?} in {xml}",
        if left.is_empty() { "absent from" } else { "on" }
    );
}

#[tokio::test]
async fn a_subscription_with_no_sources_carries_no_source_list_member() {
    let router = emulator();
    seed_sources(&router).await;

    for (index, row) in SOURCE_LIST_CASES.iter().enumerate() {
        let name = format!("emu-list-sub-{index}");
        let created = expect_ok(
            row.case,
            create_subscription(&router, REGION, &name, row.source_type, row.seeded).await,
        );
        // A subscription created with no categories carries no `EventCategoriesList` either:
        // one rule, over every list the projection reports.
        let members = subscription_members(row.case, &created);
        assert!(
            !members.contains(&"EventCategoriesList".to_string()),
            "case {:?}: expected no EventCategoriesList on a subscription with no categories, \
             got the members {members:?}",
            row.case
        );

        let mut answered = created;
        for source_identifier in row.removed {
            answered = expect_ok(
                row.case,
                call(
                    &router,
                    "RemoveSourceIdentifierFromSubscription",
                    &[
                        ("SubscriptionName", name.as_str()),
                        ("SourceIdentifier", source_identifier),
                    ],
                )
                .await,
            );
        }
        // What the last call answered, and what a following read reports, say the same thing.
        assert_source_list(row.case, &answered, row.left);
        let described = expect_ok(
            row.case,
            call(
                &router,
                "DescribeEventSubscriptions",
                &[("SubscriptionName", name.as_str())],
            )
            .await,
        );
        assert_source_list(row.case, &described, row.left);
    }
}

// ---------------------------------------------------------------------------
// Rule 4: the subscription is resolved before anything else the request names
// ---------------------------------------------------------------------------

/// One row of the modify-order table: the `SnsTopicArn` the request retargets the
/// subscription to, and whether the name it carries is one this suite created.
struct ModifyOrderCase {
    case: &'static str,
    held: bool,
    sns_topic_arn: &'static str,
    status: u16,
    code: &'static str,
}

/// The rows differ along the kind of topic value the same request carries — one that is no ARN
/// at all, an ARN of another service, an ARN naming an empty topic, and a well-formed topic
/// ARN — each against a name nothing created and against the one this suite holds.
const MODIFY_ORDER_CASES: &[ModifyOrderCase] = &[
    ModifyOrderCase {
        case: "an unknown subscription, retargeted to a value that is no ARN",
        held: false,
        sns_topic_arn: "rds-events",
        status: 404,
        code: "SubscriptionNotFound",
    },
    ModifyOrderCase {
        case: "an unknown subscription, retargeted to an ARN of another service",
        held: false,
        sns_topic_arn: "arn:aws:sqs:us-west-2:000000000000:rds-events",
        status: 404,
        code: "SubscriptionNotFound",
    },
    ModifyOrderCase {
        case: "an unknown subscription, retargeted to an ARN naming no topic",
        held: false,
        sns_topic_arn: "arn:aws:sns:us-west-2:000000000000:",
        status: 404,
        code: "SubscriptionNotFound",
    },
    ModifyOrderCase {
        case: "an unknown subscription, retargeted to a well-formed topic ARN",
        held: false,
        sns_topic_arn: "arn:aws:sns:us-west-2:000000000000:rds-events-other",
        status: 404,
        code: "SubscriptionNotFound",
    },
    // The topic gate still applies — it is second, not gone: the same values against the
    // subscription this suite holds are refused for the topic.
    ModifyOrderCase {
        case: "the held subscription, retargeted to a value that is no ARN",
        held: true,
        sns_topic_arn: "rds-events",
        status: 400,
        code: "SNSInvalidTopic",
    },
    ModifyOrderCase {
        case: "the held subscription, retargeted to an ARN of another service",
        held: true,
        sns_topic_arn: "arn:aws:sqs:us-west-2:000000000000:rds-events",
        status: 400,
        code: "SNSInvalidTopic",
    },
];

/// The subscription name no row of the modify table creates.
const UNKNOWN_SUBSCRIPTION: &str = "emu-order-never-created";

#[tokio::test]
async fn a_modify_reports_the_subscription_it_names_before_the_topic_it_retargets() {
    let router = emulator();
    let held = "emu-order-held";
    expect_ok(
        "the subscription the held rows name",
        create_subscription(&router, REGION, held, Some("db-instance"), &[]).await,
    );

    for row in MODIFY_ORDER_CASES {
        let name = if row.held { held } else { UNKNOWN_SUBSCRIPTION };
        let body = expect_error(
            row.case,
            call(
                &router,
                "ModifyEventSubscription",
                &[
                    ("SubscriptionName", name),
                    ("SnsTopicArn", row.sns_topic_arn),
                ],
            )
            .await,
            row.status,
            row.code,
        );
        if row.code == "SubscriptionNotFound" {
            let message = text(&body, "Message");
            assert_eq!(
                message,
                format!("Event Subscription {UNKNOWN_SUBSCRIPTION} not found."),
                "case {:?}: expected the fault to name the subscription the request named, \
                 got {message:?}",
                row.case
            );
            assert!(
                !message.contains(row.sns_topic_arn),
                "case {:?}: expected the fault to say nothing about the topic, got \
                 {message:?}",
                row.case
            );
        }
    }

    // Nothing above changed the held subscription: it still publishes to the topic its create
    // named.
    let described = expect_ok(
        "the held subscription after the refusals",
        call(
            &router,
            "DescribeEventSubscriptions",
            &[("SubscriptionName", held)],
        )
        .await,
    );
    assert_eq!(
        text(&described, "SnsTopicArn"),
        topic_arn(REGION),
        "expected the held subscription to keep the topic its create named, got {described}"
    );
}

// ---------------------------------------------------------------------------
// Rule 5: a blank required parameter is a missing parameter
// ---------------------------------------------------------------------------

/// The sentence this front door answers a blank `SubscriptionName` with: the whole of it is
/// fixed text, naming the PARAMETER the API publishes rather than the wire member, and it
/// carries nothing from the request.
const BLANK_SUBSCRIPTION_NAME: &str =
    "The parameter Subscription Identifier must be provided and must not be blank.";

/// One row of the blank-name table: the operation, and the members it carries beyond the
/// blank `SubscriptionName`.
struct BlankNameCase {
    case: &'static str,
    action: &'static str,
    extra: &'static [(&'static str, &'static str)],
}

/// The rows: every operation of this front door that holds `SubscriptionName` to its
/// constraints (`smithy_query(query="operation", operation="CreateEventSubscription,
/// ModifyEventSubscription, AddSourceIdentifierToSubscription,
/// RemoveSourceIdentifierFromSubscription")` — the member is required on each).
const BLANK_NAME_CASES: &[BlankNameCase] = &[
    BlankNameCase {
        case: "RemoveSourceIdentifierFromSubscription",
        action: "RemoveSourceIdentifierFromSubscription",
        extra: &[("SourceIdentifier", "emu-blank-source")],
    },
    BlankNameCase {
        case: "AddSourceIdentifierToSubscription",
        action: "AddSourceIdentifierToSubscription",
        extra: &[("SourceIdentifier", "emu-blank-source")],
    },
    BlankNameCase {
        case: "ModifyEventSubscription",
        action: "ModifyEventSubscription",
        extra: &[("Enabled", "false")],
    },
    BlankNameCase {
        case: "CreateEventSubscription",
        action: "CreateEventSubscription",
        extra: &[("SnsTopicArn", "arn:aws:sns:us-west-2:000000000000:rds-events")],
    },
];

#[tokio::test]
async fn a_blank_subscription_name_is_refused_as_a_missing_parameter() {
    let router = emulator();
    seed_sources(&router).await;

    // A real subscription, so the refusals below can be shown to leave it untouched.
    let held = "emu-blank-held";
    expect_ok(
        "the subscription the refusals must not change",
        create_subscription(
            &router,
            REGION,
            held,
            Some("db-parameter-group"),
            &[SEEDED_PARAMETER_GROUP],
        )
        .await,
    );

    for row in BLANK_NAME_CASES {
        let mut params: Vec<(&str, &str)> = vec![("SubscriptionName", "")];
        params.extend(row.extra.iter().copied());
        let body = expect_error(
            row.case,
            call(&router, row.action, &params).await,
            400,
            "InvalidParameterValue",
        );
        let message = text(&body, "Message");
        assert_eq!(
            message, BLANK_SUBSCRIPTION_NAME,
            "case {:?}: expected the blank-parameter sentence, got {message:?}",
            row.case
        );
        // The refusal is about the parameter being empty, so it says nothing about a length
        // and counts nothing.
        assert!(
            !message.contains("characters"),
            "case {:?}: expected no length ceiling in a blank-parameter refusal, got \
             {message:?}",
            row.case
        );
    }

    // The same operations with a name the region really holds are served, and the blank
    // refusals changed nothing about it.
    let reported = described_source_ids(&router, "after the blank refusals", held).await;
    assert_eq!(
        reported,
        vec![SEEDED_PARAMETER_GROUP.to_string()],
        "expected the held subscription's source to be untouched, got {reported:?}"
    );

    // A name past the published ceiling is a DIFFERENT refusal, worded by the member and its
    // bound: the two refusals are not one gate with one sentence.
    let too_long = "a".repeat(256);
    let body = expect_error(
        "a name one character past the published bound",
        call_in(
            &router,
            REGION,
            "CreateEventSubscription",
            &[
                ("SubscriptionName".to_string(), too_long),
                ("SnsTopicArn".to_string(), topic_arn(REGION)),
            ],
        )
        .await,
        400,
        "InvalidParameterValue",
    );
    let message = text(&body, "Message");
    assert_ne!(
        message, BLANK_SUBSCRIPTION_NAME,
        "expected the length refusal to differ from the blank one, got {message:?}"
    );
    assert!(
        message.contains("255"),
        "expected the length refusal to name the published bound, got {message:?}"
    );
}
