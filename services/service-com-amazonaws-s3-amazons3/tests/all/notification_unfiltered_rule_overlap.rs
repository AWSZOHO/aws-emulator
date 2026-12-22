// SPDX-License-Identifier: CC0-1.0

//! What an UNFILTERED notification rule overlaps: a configuration carrying no key-name rule is
//! notified about every key of the bucket, so it admits every key a key-filtered configuration
//! admits too.
//!
//! The rule under test: **a configuration that restricts no key matches every key, so it
//! collides with any configuration of the same bucket that is notified of a common event
//! whatever that one's key filter is; the collision has a key-name rule in it — the filtered
//! side's — so S3 refuses the whole document about those RULES, with HTTP 400
//! `InvalidArgument` and the fixed sentence "Configuration is ambiguously defined. Cannot have
//! overlapping suffixes in two rules if the prefixes are overlapping for the same event type.",
//! naming the `FilterRule` and no value, and the bucket keeps exactly the configuration it
//! already carried.**
//!
//! Where it comes from:
//!
//! * A key filter states which keys a configuration is notified about: "if you want only to
//!   receive notifications when objects with a prefix are added, you can set up a filter"
//!   (Amazon S3 User Guide, *Configuring event notifications using object key name
//!   filtering*) — so a configuration stating no such rule narrows nothing and is notified
//!   about the whole bucket, which is the key set every filtered rule's own key set sits
//!   inside.
//! * Which field the refusal is ABOUT follows from whether a key-name rule takes part in the
//!   collision, the way [`super::notification_overlap_sentence_classes`] pins over both
//!   classes: where either side restricts a key the rules are what the caller has to change,
//!   and only where NEITHER side restricts one is nothing but the shared event type left to
//!   tell the pair apart.
//! * "The PUT notification is an atomic operation … If the message fails, the entire PUT
//!   action will fail, and Amazon S3 will not add the configuration to your bucket"
//!   (`PutBucketNotificationConfiguration`'s own documentation): a refused re-put leaves the
//!   bucket's stored configuration exactly as it was.
//!
//! The rows span what the rule generalises over: WHICH kind of key-name rule the filtered side
//! states (a prefix, a suffix, both), WHERE in the document the unfiltered side stands (before
//! or after the filtered one), HOW the unfiltered side says it filters nothing (no `Filter`
//! element at all, or a rule whose `Value` is empty), and how the two name the event they share
//! (the same value, or a type's wildcard beside one event of that type). The rows that must be
//! STORED are the ones whose events are disjoint — the same filtered rule beside an unfiltered
//! rule on another type, and two different events of one type — because what makes the pair
//! collide is the shared event, not the missing filter.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! document and the configuration a later read reports.

use service_com_amazonaws_s3_amazons3::state::canonical_filter_rule_name;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The queues the configurations below publish to, in this emulator's account. Which
/// destination a configuration names is not what tells two rules apart, so the rows use two
/// standard queues to keep the documents realistic.
const QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:123456789012:object-events-one";
const SECOND_QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:123456789012:object-events-two";

/// The code and status both halves of this refusal class carry.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INVALID_ARGUMENT_STATUS: u16 = 400;

/// The fixed sentence S3 refuses a document whose key-name rules leave it ambiguous with, and
/// the `<ArgumentName>` it names: the rules are what the caller has to change, and no single
/// rule is the one the ambiguity is in, so the document carries no `<ArgumentValue>`.
const AMBIGUOUS: &str = "Configuration is ambiguously defined. Cannot have overlapping \
                         suffixes in two rules if the prefixes are overlapping for the same \
                         event type.";
const FILTER_RULE_ARGUMENT: &str = "FilterRule";

/// One `QueueConfiguration` of a document: the id it is stored under, the queue it publishes
/// to, the events it is notified of, and the key-name filter rules it states as
/// `(Name, Value)` — none at all for a configuration that states no `Filter`.
#[derive(Debug, Clone)]
struct Rule {
    id: &'static str,
    arn: &'static str,
    events: Vec<&'static str>,
    filter_rules: Vec<(&'static str, &'static str)>,
}

impl Rule {
    /// A configuration of the first queue, stating no key filter.
    fn queue(id: &'static str, events: &[&'static str]) -> Self {
        Self {
            id,
            arn: QUEUE_ARN,
            events: events.to_vec(),
            filter_rules: Vec::new(),
        }
    }

    /// A configuration of the SECOND queue, so a pair can name two destinations.
    fn second_queue(id: &'static str, events: &[&'static str]) -> Self {
        Self {
            arn: SECOND_QUEUE_ARN,
            ..Self::queue(id, events)
        }
    }

    /// The same configuration stating `rules` as its key filter.
    fn filtering(mut self, rules: &[(&'static str, &'static str)]) -> Self {
        self.filter_rules = rules.to_vec();
        self
    }

    /// This configuration as the XML element a client sends.
    fn xml(&self) -> String {
        let mut body = format!(
            "<QueueConfiguration><Id>{}</Id><Queue>{}</Queue>",
            self.id, self.arn
        );
        for event in &self.events {
            body.push_str(&format!("<Event>{event}</Event>"));
        }
        if !self.filter_rules.is_empty() {
            body.push_str("<Filter><S3Key>");
            for (name, value) in &self.filter_rules {
                body.push_str(&format!(
                    "<FilterRule><Name>{name}</Name><Value>{value}</Value></FilterRule>"
                ));
            }
            body.push_str("</S3Key></Filter>");
        }
        body.push_str("</QueueConfiguration>");
        body
    }

    /// The `<Value>` of each key-name rule this configuration states, in document order — what
    /// a read reports them as.
    fn filter_values(&self) -> Vec<String> {
        self.filter_rules
            .iter()
            .map(|(_, value)| (*value).to_string())
            .collect()
    }

    /// The `<Name>` of each key-name rule as a READ reports it: S3 keeps a rule under the
    /// canonical spelling of its name, through the one reading of that question this crate has.
    fn reported_filter_names(&self) -> Vec<String> {
        self.filter_rules
            .iter()
            .map(|(name, _)| {
                canonical_filter_rule_name(name)
                    .unwrap_or_else(|| panic!("{name:?} must be a published filter rule name"))
                    .to_string()
            })
            .collect()
    }
}

/// `PUT /<bucket>?notification` carrying `rules` as the whole document.
async fn put_notification(router: &MultiServiceRouter, bucket: &str, rules: &[&Rule]) -> Answer {
    let mut body = format!("<NotificationConfiguration xmlns=\"{XMLNS}\">");
    for rule in rules {
        body.push_str(&rule.xml());
    }
    body.push_str("</NotificationConfiguration>");
    send(router, "PUT", &format!("/{bucket}?notification"), &[], &body).await
}

/// `GET /<bucket>?notification` — what the bucket carries afterwards.
async fn get_notification(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?notification"), &[], "").await
}

/// What a row expects of the document that re-puts the pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The pair is notified of a common event, so the key filters collide and the document is
    /// refused about the rules.
    AmbiguousFilters,
    /// The pair shares no event, so nothing collides and both configurations are kept.
    Stored,
}

/// One row: the case, the configuration the bucket already carries, the one that states no key
/// restriction, whether the unfiltered one stands FIRST in the re-put document, and what the
/// re-put must answer.
struct Row {
    case: &'static str,
    filtered: Rule,
    unrestricted: Rule,
    unrestricted_first: bool,
    expected: Expected,
}

/// RULE: a configuration that restricts no key matches every key, so it collides with any
/// configuration of the same bucket notified of a common event whatever that one filters on —
/// and the refusal is the one about the key-name RULES, leaving the stored configuration
/// untouched; a pair sharing no event is stored.
#[tokio::test]
async fn an_unrestricted_rule_collides_with_every_filtered_rule_of_a_shared_event() {
    let router = router();
    let rows = [
        Row {
            // The pair a bucket already carrying a prefix-filtered rule is re-put with: the
            // second rule states no filter, so it is notified about the whole bucket and
            // therefore about every key under that prefix too.
            case: "an unfiltered rule beside a prefix-filtered rule on one event",
            filtered: Rule::queue("invoices-created", &["s3:ObjectCreated:*"])
                .filtering(&[("prefix", "invoices/")]),
            unrestricted: Rule::second_queue("any-key", &["s3:ObjectCreated:*"]),
            unrestricted_first: false,
            expected: Expected::AmbiguousFilters,
        },
        Row {
            // ...and the same pair with the unfiltered rule written FIRST: which side of the
            // document states the filter is not what decides the refusal.
            case: "an unfiltered rule written before the prefix-filtered rule",
            filtered: Rule::queue("invoices-created", &["s3:ObjectCreated:*"])
                .filtering(&[("prefix", "invoices/")]),
            unrestricted: Rule::second_queue("any-key", &["s3:ObjectCreated:*"]),
            unrestricted_first: true,
            expected: Expected::AmbiguousFilters,
        },
        Row {
            // The filtered side states a SUFFIX instead: which kind of key-name rule it states
            // is not what decides it either.
            case: "an unfiltered rule beside a suffix-filtered rule on one event",
            filtered: Rule::queue("csv-restored", &["s3:ObjectRestore:Post"])
                .filtering(&[("suffix", ".csv")]),
            unrestricted: Rule::second_queue("any-key", &["s3:ObjectRestore:Post"]),
            unrestricted_first: false,
            expected: Expected::AmbiguousFilters,
        },
        Row {
            // The filtered side states BOTH kinds and names a type's WILDCARD, the unfiltered
            // side one event of that type: the wildcard stands for every event of its type, so
            // the two are notified of that event in common.
            case: "an unfiltered rule naming an event of the filtered rule's wildcard type",
            filtered: Rule::queue("incoming-csv", &["s3:ObjectCreated:*"])
                .filtering(&[("prefix", "incoming/"), ("suffix", ".csv")]),
            unrestricted: Rule::second_queue("any-key", &["s3:ObjectCreated:Post"]),
            unrestricted_first: false,
            expected: Expected::AmbiguousFilters,
        },
        Row {
            // The unfiltered side states a rule whose VALUE is empty: a prefix of nothing
            // narrows nothing, so it restricts no key just as a missing `Filter` does.
            case: "a rule whose prefix value is empty beside a prefix-filtered rule",
            filtered: Rule::queue("invoices-created", &["s3:ObjectCreated:Put"])
                .filtering(&[("prefix", "invoices/")]),
            unrestricted: Rule::second_queue("any-key", &["s3:ObjectCreated:Put"])
                .filtering(&[("prefix", "")]),
            unrestricted_first: false,
            expected: Expected::AmbiguousFilters,
        },
        Row {
            // The control: the same prefix-filtered rule beside an unfiltered rule on another
            // TYPE. The pair is notified of no event in common, so the missing filter collides
            // with nothing and both are kept.
            case: "an unfiltered rule on another event type beside a prefix-filtered rule",
            filtered: Rule::queue("invoices-created", &["s3:ObjectCreated:*"])
                .filtering(&[("prefix", "invoices/")]),
            unrestricted: Rule::second_queue("any-removal", &["s3:ObjectRemoved:*"]),
            unrestricted_first: false,
            expected: Expected::Stored,
        },
        Row {
            // ...and two DIFFERENT events of one type, which share no event either: the type is
            // not what has to differ.
            case: "an unfiltered rule on another event of the filtered rule's own type",
            filtered: Rule::queue("deletes", &["s3:ObjectRemoved:Delete"])
                .filtering(&[("prefix", "invoices/")]),
            unrestricted: Rule::second_queue(
                "delete-markers",
                &["s3:ObjectRemoved:DeleteMarkerCreated"],
            ),
            unrestricted_first: false,
            expected: Expected::Stored,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            filtered,
            unrestricted,
            unrestricted_first,
            expected,
        } = row;
        let bucket = format!("unfiltered-overlap-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: the bucket must exist, got {} with body {:?}",
            created.status,
            text(&created)
        );

        // The bucket carries the filtered rule alone first, so the re-put below is judged
        // against a bucket that really holds a configuration.
        let stored = put_notification(&router, &bucket, &[filtered]).await;
        assert_eq!(
            stored.status,
            200,
            "case {case:?}: the filtered rule alone must be applied, got {} with body {:?}",
            stored.status,
            text(&stored)
        );
        assert_reports(&router, &bucket, case, &[filtered]).await;

        let pair: Vec<&Rule> = if *unrestricted_first {
            vec![unrestricted, filtered]
        } else {
            vec![filtered, unrestricted]
        };
        let answer = put_notification(&router, &bucket, &pair).await;

        match expected {
            Expected::Stored => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {case:?}: the pair shares no event and must be applied, got {} with \
                     body {:?}",
                    answer.status,
                    text(&answer)
                );
                assert_reports(&router, &bucket, case, &pair).await;
            }
            Expected::AmbiguousFilters => {
                assert_eq!(
                    (
                        answer.status,
                        answer.error_code(),
                        answer.error_message(),
                        answer.element("ArgumentName"),
                        answer.element("ArgumentValue"),
                    ),
                    (
                        INVALID_ARGUMENT_STATUS,
                        INVALID_ARGUMENT.to_string(),
                        AMBIGUOUS.to_string(),
                        Some(FILTER_RULE_ARGUMENT.to_string()),
                        None,
                    ),
                    "case {case:?}: expected the refusal about the key-name rules, got {:?} with \
                     body {:?}",
                    (
                        answer.status,
                        answer.error_code(),
                        answer.error_message(),
                        answer.element("ArgumentName"),
                        answer.element("ArgumentValue"),
                    ),
                    text(&answer)
                );
                // "Amazon S3 will not add the configuration to your bucket": the bucket keeps
                // exactly the configuration it carried before the refused re-put.
                assert_reports(&router, &bucket, case, &[filtered]).await;
            }
        }
    }
}

/// Assert that `GET /<bucket>?notification` reports exactly `rules`: their ids, the events each
/// is notified of and the key-name rules each states, all in document order.
async fn assert_reports(
    router: &MultiServiceRouter,
    bucket: &str,
    case: &str,
    rules: &[&Rule],
) {
    let read = get_notification(router, bucket).await;
    let expected_ids: Vec<String> = rules.iter().map(|rule| rule.id.to_string()).collect();
    let expected_events: Vec<String> = rules
        .iter()
        .flat_map(|rule| rule.events.iter().map(|event| (*event).to_string()))
        .collect();
    let expected_names: Vec<String> = rules
        .iter()
        .flat_map(|rule| rule.reported_filter_names())
        .collect();
    let expected_values: Vec<String> = rules
        .iter()
        .flat_map(|rule| rule.filter_values())
        .collect();
    assert_eq!(
        (
            read.elements("Id"),
            read.elements("Event"),
            read.elements("Name"),
            read.elements("Value"),
        ),
        (
            expected_ids,
            expected_events,
            expected_names,
            expected_values
        ),
        "case {case:?}: expected the bucket to report exactly those configurations, got body \
         {:?}",
        text(&read)
    );
}
