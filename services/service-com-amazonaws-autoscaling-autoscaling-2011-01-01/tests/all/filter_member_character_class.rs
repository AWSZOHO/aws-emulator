// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request whose FILTER carries a value its model does not admit,
//! over the awsQuery wire.
//!
//! The rule under test: a member is held to the character class the model declares for it
//! wherever that member SITS — at the top level of the request, as an element of a collection,
//! or as a member of a structure a collection holds — and a value outside it is refused with
//! HTTP 400 `ValidationError` and the one validation-error template, printing the class the
//! model declares. The clause states NO value, because no character
//! outside that class can be carried by the XML document the answer is written in.
//!
//! WHERE the clause is stated follows the kind of member the value sat on: a value on a
//! structure's own scalar member is stated at that member, the position the validating walk
//! reached the structure at included; a value in one of a LIST's elements is stated once at the
//! LIST member — no element position, no collection step — with the element shape's whole
//! declared constraint set nested inside `Member must satisfy constraint: [ … ]`, which is the
//! clause AWS states for a constraint a list's elements broke at whatever depth that list sits.
//!
//! `Filter` is the structure a describe's criteria arrive in
//! (`smithy_query(query="shape",shape="Filter")`): `Name` targets `XmlString` and `Values` a
//! list of it, so both carry the character class every string member of this model declares,
//! one as a scalar member and one as a list of them.
//!
//! The tables span what the rule generalises over: which of the three reads that take filters
//! carried the request, which member of the filter the value sat on, which element of each
//! list it sat in, which character put it outside the class, and where in the value that
//! character sat.

use crate::support::{
    borrowed, element_pattern_error, new_engine, p, pattern_error, query, router_with, tag_value,
    xml_unescape, XML_STRING_PATTERN,
};

/// The error code Amazon EC2 Auto Scaling answers a refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// A filter name every read that takes filters serves: the tag-key criterion the describes
/// document.
const LEGAL_FILTER_NAME: &str = "tag-key";

/// A filter value every read serves beside it.
const LEGAL_FILTER_VALUE: &str = "env";

/// The reads whose input declares `Filters`
/// (`grep -rn 'pub filters' services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/ops/types`).
const READS_WITH_FILTERS: [&str; 3] = [
    "DescribeAutoScalingGroups",
    "DescribeTags",
    "DescribeScalingActivities",
];

/// Post `action` with `params` on a fresh emulator and answer the status, the wire error code
/// and the message a client reads.
async fn answered(action: &str, params: &[(String, String)]) -> (u16, String, String) {
    let router = router_with(new_engine());
    let (status, body) = query(&router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// The parameters stating one filter at `position` (1-based) whose name is `name` and whose
/// single value is `value`.
fn filter_params(position: usize, name: &str, value: &str) -> Vec<(String, String)> {
    vec![
        p(&format!("Filters.member.{position}.Name"), name),
        p(
            &format!("Filters.member.{position}.Values.member.1"),
            value,
        ),
    ]
}

/// RULE: a filter NAME outside the class its member declares is refused, with the clause
/// stated at that member of the element the walk reached it in.
#[tokio::test]
async fn a_filter_name_outside_its_character_class_is_refused() {
    // (case, the character outside the class)
    let outside: [(&str, char); 4] = [
        ("a C0 control character", '\u{1}'),
        ("the bell character", '\u{7}'),
        ("a unit separator", '\u{1F}'),
        ("a noncharacter past the second range", '\u{FFFE}'),
    ];
    for (what, character) in outside {
        // The rows differ in where in the value the character sits, which element of the
        // filter list carried it, and which read the request reached.
        for (where_, name) in [
            ("leading", format!("{character}{LEGAL_FILTER_NAME}")),
            ("inside", format!("tag{character}key")),
            ("trailing", format!("{LEGAL_FILTER_NAME}{character}")),
        ] {
            for position in [1usize, 2] {
                for action in READS_WITH_FILTERS {
                    let case =
                        format!("{what} {where_} in the name of filter {position} of {action}");
                    let mut params = Vec::new();
                    // An element past the first is stated beside a legal one, so the position
                    // the clause names is the position the request carried.
                    if position > 1 {
                        params.extend(filter_params(1, LEGAL_FILTER_NAME, LEGAL_FILTER_VALUE));
                    }
                    params.extend(filter_params(position, &name, LEGAL_FILTER_VALUE));
                    let expected = pattern_error(
                        &format!("filters.{position}.member.name"),
                        XML_STRING_PATTERN,
                    );
                    let (status, code, message) = answered(action, &params).await;
                    assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (400, VALIDATION_ERROR, expected.as_str()),
                        "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, \
                         got {status} {code:?} with {message:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the same holds for a filter VALUE — which sits in a LIST, so the clause is stated at
/// that list's member whichever element carried the value and however many of them did.
#[tokio::test]
async fn a_filter_value_outside_its_character_class_is_refused() {
    // (case, the character outside the class)
    let outside: [(&str, char); 3] = [
        ("a C0 control character", '\u{1}'),
        ("a vertical tab", '\u{B}'),
        ("a noncharacter past the second range", '\u{FFFE}'),
    ];
    for (what, character) in outside {
        // The rows differ in which filter of the list carried it, which of that filter's values
        // carried the character, how many of them did, and which read the request reached.
        for filter_position in [1usize, 2] {
            for (how_many, offending) in [
                ("the first value", vec![1usize]),
                ("a later value", vec![2]),
                ("two values of the one filter", vec![1, 2]),
            ] {
                for action in READS_WITH_FILTERS {
                    let case = format!(
                        "{what} in {how_many} of filter {filter_position} of {action}"
                    );
                    let mut params = Vec::new();
                    // A filter past the first is stated beside a legal one, so the position the
                    // clause names is the position the request carried.
                    if filter_position > 1 {
                        params.extend(filter_params(1, LEGAL_FILTER_NAME, LEGAL_FILTER_VALUE));
                    }
                    params.push(p(
                        &format!("Filters.member.{filter_position}.Name"),
                        LEGAL_FILTER_NAME,
                    ));
                    for value_position in [1usize, 2] {
                        let value = if offending.contains(&value_position) {
                            format!("{LEGAL_FILTER_VALUE}{character}")
                        } else {
                            LEGAL_FILTER_VALUE.to_string()
                        };
                        params.push(p(
                            &format!(
                                "Filters.member.{filter_position}.Values.member.{value_position}"
                            ),
                            value,
                        ));
                    }
                    let expected = element_pattern_error(
                        &format!("filters.{filter_position}.member.values"),
                        XML_STRING_PATTERN,
                    );
                    let (status, code, message) = answered(action, &params).await;
                    assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (400, VALIDATION_ERROR, expected.as_str()),
                        "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, got \
                         {status} {code:?} with {message:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the other side of it — a filter whose name and values the class ADMITS is served, so
/// no row above passed because these reads refuse every filter.
///
/// The values span the characters the class names on its own and the ends of its ranges, each
/// carried on a filter VALUE: that is where a caller's own text goes, since the NAMES a
/// describe filters by are each read's own small documented set. The two reads whose filter
/// values are free text (a tag key, a tag value) carry every value; the activity read, whose
/// own criterion admits a documented status alone, carries one legal filter, which is what
/// shows it serves a filtered request at all.
#[tokio::test]
async fn a_filter_the_character_class_admits_is_served() {
    // (case, the value the filter carries)
    let admitted: [(&str, String); 6] = [
        ("plain text", LEGAL_FILTER_VALUE.to_string()),
        ("the lowest character the class names", "a b".to_string()),
        ("a tab, which the class names on its own", "a\tb".to_string()),
        ("a carriage return and a newline", "a\r\nb".to_string()),
        ("the top of the class's first range", "a\u{D7FF}b".to_string()),
        (
            "a character above the Basic Multilingual Plane",
            "a\u{1F600}b".to_string(),
        ),
    ];
    // (the read, the filter name it documents for a caller's own text)
    let free_text_reads: [(&str, &str); 2] = [
        ("DescribeAutoScalingGroups", LEGAL_FILTER_NAME),
        ("DescribeTags", "key"),
    ];
    let router = router_with(new_engine());
    for (case, value) in admitted {
        for (action, filter_name) in free_text_reads {
            let params = vec![
                p("Filters.member.1.Name", filter_name),
                p("Filters.member.1.Values.member.1", value.clone()),
            ];
            let (status, body) = query(&router, action, &borrowed(&params)).await;
            assert_eq!(
                status, 200,
                "case {case:?} through {action}: expected the filter to be served, got {status}: \
                 {body}"
            );
        }
    }

    // The activity read, filtered by the one criterion it documents, over a group the account
    // holds.
    let group = "asg-filter-class";
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", "lt-1"),
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the group the activity read filters over must be created, got {status}: {body}"
    );
    let (status, body) = query(
        &router,
        "DescribeScalingActivities",
        &[
            ("AutoScalingGroupName", group),
            ("Filters.member.1.Name", "Status"),
            ("Filters.member.1.Values.member.1", "Successful"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the activity read must serve its own documented filter, got {status}: {body}"
    );
}
