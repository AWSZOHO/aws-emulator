// SPDX-License-Identifier: CC0-1.0

//! What a CloudWatch event destination's DIMENSIONS have to be, end to end over the wire.
//!
//! Every call here goes through `MultiServiceRouter::dispatch`, so each one is a real awsQuery
//! request: form-urlencoded body in, XML out, one shared engine behind all of them. What is
//! asserted is the RULE each operation follows over a SET of inputs rather than one recorded
//! request:
//!
//! * a dimension NAME is built from ASCII letters, numbers, underscores and dashes, and carries
//!   at most the published number of characters; a name outside either is refused as an invalid
//!   parameter value naming the name, and nothing is stored;
//! * a name under the namespace Amazon SES reserves for the tags it applies to a send itself is
//!   the one that carries the colon the member's prose lists: such a name is stored as sent and
//!   the destination it dimensions can be removed again, while a colon anywhere else is refused;
//! * a dimension's DEFAULT VALUE is built from ASCII letters, numbers, underscores, dashes, at
//!   signs and periods, and carries at most the published number of characters; one past the
//!   ceiling is refused naming the value, the dimension and the ceiling, while one AT the
//!   ceiling is stored whole;
//! * a dimension that takes its value from a tag on a LINK of the message needs the click event
//!   matched, because that is the only event carrying one: a destination that does not match it
//!   is refused as the modelled `InvalidCloudWatchDestination`, and the identical destination
//!   matching it is stored.
//!
//! Both writers of an event destination are driven, because they hold one `EventDestination` to
//! one rule between them.

use crate::harness::{
    call, create_event_destination, described_event_destinations, element, elements, emulator,
    error_envelope, field, update_event_destination, Destination,
};
use smithy_server_runtime::MultiServiceRouter;

/// The longest dimension NAME admitted (`CloudWatchDimensionConfiguration$DimensionName`:
/// "Contain 256 characters or fewer").
const MAX_DIMENSION_NAME: usize = 256;

/// The longest DEFAULT VALUE admitted: the member documents "Contain 256 characters or fewer"
/// and Amazon SES holds a default value to one character fewer, naming this ceiling when it
/// refuses one.
const MAX_DEFAULT_DIMENSION_VALUE: usize = 255;

/// The event types a destination of this suite matches when the rule under test is not about
/// them.
const EVENT_TYPES: &[&str] = &["send", "open"];

/// Create the configuration set `name`, which a destination has to be attached to.
async fn given_configuration_set(router: &MultiServiceRouter, name: &str) {
    let (status, body) = crate::harness::call(
        router,
        "CreateConfigurationSet",
        &[field("ConfigurationSet.Name", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup {name}: expected 200 from CreateConfigurationSet, got {status} with {body}"
    );
}

/// One CloudWatch destination carrying a single dimension.
fn one_dimension(name: &str, source: &str, default_value: &str) -> Destination {
    Destination::CloudWatch(vec![(
        name.to_string(),
        source.to_string(),
        default_value.to_string(),
    )])
}

/// Drive both writers of an event destination with `destination` and assert each is refused
/// with `expected_code` and `expected_message`, storing nothing.
async fn refused_by_both_writers(
    case: &str,
    destination: &Destination,
    event_types: &[&str],
    expected_code: &str,
    expected_message: &str,
) {
    for action in ["create", "update"] {
        let router = emulator();
        given_configuration_set(&router, "set").await;
        let (status, body) = match action {
            "create" => {
                create_event_destination(&router, "set", "dest", true, event_types, destination)
                    .await
            }
            _ => {
                // An update replaces the destination a set already carries, so one is written
                // first with a destination the rule admits.
                let (status, body) = create_event_destination(
                    &router,
                    "set",
                    "dest",
                    true,
                    &["click"],
                    &one_dimension("campaign", "messageTag", "none"),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 writing the destination an update replaces, \
                     got {status} with {body}"
                );
                update_event_destination(&router, "set", "dest", true, event_types, destination)
                    .await
            }
        };
        assert_eq!(
            status, 400,
            "case {case:?} ({action}): expected HTTP 400, got {status} with {body}"
        );
        let (code, message) = error_envelope(&body);
        assert_eq!(
            code.as_deref(),
            Some(expected_code),
            "case {case:?} ({action}): expected {expected_code}, got {body}"
        );
        assert_eq!(
            message.as_deref(),
            Some(expected_message),
            "case {case:?} ({action}): expected the refusal above, got {message:?}"
        );
        // Nothing was added: a refused create leaves the set with no destination, and a refused
        // update leaves the one the set already carried.
        let reported = described_event_destinations(&router, "set").await;
        let dimensions = elements(&reported, "DimensionName");
        let expected_dimensions: Vec<String> = match action {
            "create" => Vec::new(),
            _ => vec!["campaign".to_string()],
        };
        assert_eq!(
            dimensions, expected_dimensions,
            "case {case:?} ({action}): a refused write must change no dimension, got {reported}"
        );
    }
}

/// RULE: a dimension name outside the characters Amazon SES admits, or past its published
/// length, is refused as an invalid parameter value naming the name.
#[tokio::test]
async fn a_dimension_name_outside_its_form_is_refused_naming_it() {
    // The rows differ along what the rule generalises over: which excluded character the name
    // carries and where, and the name's length.
    let past_the_length = "a".repeat(MAX_DIMENSION_NAME + 1);
    let grammar: Vec<(&str, String)> = vec![
        ("a period", "order.campaign".to_string()),
        (
            "a colon outside the namespace Amazon SES reserves",
            "order:campaign".to_string(),
        ),
        ("a space", "order campaign".to_string()),
        ("a slash", "order/campaign".to_string()),
        ("an at sign", "order@campaign".to_string()),
        ("a plus", "order+campaign".to_string()),
        ("a trailing period", "campaign.".to_string()),
        ("a non-ASCII letter", "kampagne-ü".to_string()),
        ("no character at all", String::new()),
    ];
    for (case, name) in grammar {
        let case = format!("a dimension name carrying {case}");
        refused_by_both_writers(
            &case,
            &one_dimension(&name, "messageTag", "none"),
            EVENT_TYPES,
            "InvalidParameterValue",
            &format!(
                "Invalid dimension name <{name}>: only alphanumeric ASCII characters, \"_\", \
                 and \"-\" are allowed."
            ),
        )
        .await;
    }
    // One character past the published length, whose characters are all admitted: the length
    // clause on its own.
    refused_by_both_writers(
        "a dimension name one character past the published length",
        &one_dimension(&past_the_length, "messageTag", "none"),
        EVENT_TYPES,
        "InvalidParameterValue",
        &format!(
            "Dimension name <{past_the_length}> exceeds the maximum length \
             <{MAX_DIMENSION_NAME}>."
        ),
    )
    .await;
}

/// RULE: a default dimension value past the published ceiling is refused naming the value, the
/// dimension and the ceiling; one AT the ceiling is stored whole.
#[tokio::test]
async fn a_default_dimension_value_is_bounded_at_the_published_ceiling() {
    let router = emulator();
    given_configuration_set(&router, "set").await;
    // At the ceiling, and one character under it: both are stored, and the stored value is the
    // whole value rather than a shortened one.
    for (case, length) in [
        ("one character", 1_usize),
        ("one under the ceiling", MAX_DEFAULT_DIMENSION_VALUE - 1),
        ("exactly the ceiling", MAX_DEFAULT_DIMENSION_VALUE),
    ] {
        let value = "v".repeat(length);
        let name = format!("dest-{length}");
        let (status, body) = create_event_destination(
            &router,
            "set",
            &name,
            true,
            EVENT_TYPES,
            &one_dimension("tenant", "messageTag", &value),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 for a default value of {length} characters, got \
             {status} with {body}"
        );
        let reported = described_event_destinations(&router, "set").await;
        assert!(
            elements(&reported, "DefaultDimensionValue").contains(&value),
            "case {case:?}: expected the whole {length}-character value stored, got {reported}"
        );
    }

    // One character past it, under each dimension name a case names, so the refusal is read to
    // name the dimension from the request.
    for dimension in ["tenant", "campaign-9", "A_Dimension"] {
        let value = "v".repeat(MAX_DEFAULT_DIMENSION_VALUE + 1);
        refused_by_both_writers(
            &format!("a default value one character past the ceiling for {dimension}"),
            &one_dimension(dimension, "messageTag", &value),
            EVENT_TYPES,
            "InvalidParameterValue",
            &format!(
                "Default value <{value}> for dimension <{dimension}> exceeds the maximum \
                 length <{MAX_DEFAULT_DIMENSION_VALUE}>."
            ),
        )
        .await;
    }

    // And a value carrying a character its own rule excludes is refused naming it too, which is
    // the other half of the member's form.
    refused_by_both_writers(
        "a default value carrying a space",
        &one_dimension("tenant", "messageTag", "no ne"),
        EVENT_TYPES,
        "InvalidParameterValue",
        "Invalid default value <no ne> for dimension <tenant>: only alphanumeric ASCII \
         characters, \"_\", \"-\", \"@\", and \".\" are allowed.",
    )
    .await;
}

/// RULE: a dimension whose value comes from a link tag needs the click event matched; without it
/// the destination is refused as the modelled `InvalidCloudWatchDestination`, and with it the
/// identical destination is stored.
#[tokio::test]
async fn a_link_tag_dimension_needs_the_click_event_matched() {
    // The rows differ along the event types the destination matches and how many dimensions it
    // carries: every set that omits the click event is refused, whatever else it holds.
    let without_the_click: Vec<(&str, Vec<&str>)> = vec![
        ("one event type that is not the click", vec!["send"]),
        ("two event types, neither the click", vec!["send", "open"]),
        (
            "every event type but the click",
            vec![
                "send",
                "reject",
                "bounce",
                "complaint",
                "delivery",
                "open",
                "renderingFailure",
            ],
        ),
    ];
    for (case, event_types) in &without_the_click {
        refused_by_both_writers(
            &format!("a link tag dimension matching {case}"),
            &one_dimension("link_tag-9", "linkTag", "v1.0"),
            event_types,
            "InvalidCloudWatchDestination",
            "Click event type must be specified for a link tag dimension",
        )
        .await;
        // The same refusal when the link-tag dimension sits BESIDE one that needs no click.
        refused_by_both_writers(
            &format!("a link tag dimension beside a message-tag one, matching {case}"),
            &Destination::CloudWatch(vec![
                (
                    "campaign".to_string(),
                    "messageTag".to_string(),
                    "none".to_string(),
                ),
                (
                    "link_tag-9".to_string(),
                    "linkTag".to_string(),
                    "v1-0".to_string(),
                ),
            ]),
            event_types,
            "InvalidCloudWatchDestination",
            "Click event type must be specified for a link tag dimension",
        )
        .await;
    }

    // With the click matched, the identical destination is stored — and a destination whose
    // dimensions take their values from anywhere else needs no click at all.
    let router = emulator();
    let admitted: Vec<(&str, Vec<&str>, Destination)> = vec![
        (
            "a link tag dimension matching the click alone",
            vec!["click"],
            one_dimension("link_tag-9", "linkTag", "v1.0"),
        ),
        (
            "a link tag dimension matching the click beside other events",
            vec!["send", "open", "click"],
            one_dimension("link_tag-9", "linkTag", "v1.0"),
        ),
        (
            "a message tag dimension, which needs no click",
            vec!["send"],
            one_dimension("campaign", "messageTag", "none"),
        ),
        (
            "an email header dimension, which needs no click",
            vec!["send", "open"],
            one_dimension("tenant", "emailHeader", "ops@example.com"),
        ),
    ];
    for (index, (case, event_types, destination)) in admitted.iter().enumerate() {
        let set = format!("set-{index}");
        given_configuration_set(&router, &set).await;
        let (status, body) =
            create_event_destination(&router, &set, "dest", true, event_types, destination).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
        let reported = described_event_destinations(&router, &set).await;
        let Destination::CloudWatch(dimensions) = destination else {
            panic!("case {case:?}: every row of this suite writes a CloudWatch destination");
        };
        let expected: Vec<String> = dimensions.iter().map(|(name, _, _)| name.clone()).collect();
        assert_eq!(
            elements(&reported, "DimensionName"),
            expected,
            "case {case:?}: expected the stored dimensions, got {reported}"
        );
        assert_eq!(
            element(&reported, "Name").as_deref(),
            Some("dest"),
            "case {case:?}: expected the stored destination name, got {reported}"
        );
    }
}

/// The namespace Amazon SES reserves for the tags it stamps a send with itself, and so the
/// only place a dimension name carries the colon
/// `CloudWatchDimensionConfiguration$DimensionName` lists
/// (`smithy_query(query="doc",shape="CloudWatchDimensionConfiguration",member="DimensionName")`:
/// "Contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), dashes (-), or
/// colons (:)").
const RESERVED_TAG_NAMESPACE: &str = "ses:";

/// The tags Amazon SES applies to every send through a configuration set itself, by the names
/// it publishes them under: the configuration set the send went through, the IP it was
/// submitted from, its from-domain, the identity that called and the IP it left on. Each is a
/// dimension name a destination may be dimensioned by, and each sits under
/// [`RESERVED_TAG_NAMESPACE`].
const RESERVED_TAG_DIMENSION_NAMES: &[&str] = &[
    "ses:configuration-set",
    "ses:source-ip",
    "ses:from-domain",
    "ses:caller-identity",
    "ses:outgoing-ip",
];

/// `DeleteConfigurationSetEventDestination`, which takes a destination off the set by the name
/// it was recorded under.
async fn delete_event_destination(
    router: &MultiServiceRouter,
    configuration_set: &str,
    name: &str,
) -> (u16, String) {
    call(
        router,
        "DeleteConfigurationSetEventDestination",
        &[
            field("ConfigurationSetName", configuration_set),
            field("EventDestinationName", name),
        ],
    )
    .await
}

/// Drive both writers of an event destination with a dimension named `name` and assert each
/// stores it exactly as sent; then take the destination off again, which has to answer 200 and
/// leave the set carrying no destination at all.
async fn stored_by_both_writers(case: &str, name: &str) {
    let dimension = one_dimension(name, "messageTag", "none");
    for action in ["create", "update"] {
        let router = emulator();
        given_configuration_set(&router, "set").await;
        let (status, body) = match action {
            "create" => {
                create_event_destination(&router, "set", "dest", true, EVENT_TYPES, &dimension)
                    .await
            }
            _ => {
                // An update replaces the destination a set already carries, so one is written
                // first with a dimension of the plainest form.
                let (status, body) = create_event_destination(
                    &router,
                    "set",
                    "dest",
                    true,
                    EVENT_TYPES,
                    &one_dimension("campaign", "messageTag", "none"),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 writing the destination an update replaces, \
                     got {status} with {body}"
                );
                update_event_destination(&router, "set", "dest", true, EVENT_TYPES, &dimension)
                    .await
            }
        };
        assert_eq!(
            status, 200,
            "case {case:?} ({action}): expected HTTP 200, got {status} with {body}"
        );
        let reported = described_event_destinations(&router, "set").await;
        assert_eq!(
            elements(&reported, "DimensionName"),
            vec![name.to_string()],
            "case {case:?} ({action}): expected the dimension stored as sent, got {reported}"
        );
        assert_eq!(
            element(&reported, "Name").as_deref(),
            Some("dest"),
            "case {case:?} ({action}): expected the stored destination name, got {reported}"
        );
        let (status, body) = delete_event_destination(&router, "set", "dest").await;
        assert_eq!(
            status, 200,
            "case {case:?} ({action}): expected 200 removing the destination, got {status} with \
             {body}"
        );
        let reported = described_event_destinations(&router, "set").await;
        assert!(
            elements(&reported, "DimensionName").is_empty(),
            "case {case:?} ({action}): expected the removed destination gone, got {reported}"
        );
    }
}

/// RULE: a dimension name under the namespace Amazon SES reserves for the tags it applies
/// itself carries the colon that separates it, is stored as sent, and the destination it
/// dimensions can be removed again by its name.
#[tokio::test]
async fn a_dimension_name_under_the_reserved_namespace_is_stored_as_sent() {
    // The rows differ along which reserved tag the dimension names and along how long a name
    // under the namespace is: every published tag, the shortest name the namespace admits, and
    // one at the published ceiling.
    let mut names: Vec<String> = RESERVED_TAG_DIMENSION_NAMES
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    names.push(format!("{RESERVED_TAG_NAMESPACE}a"));
    names.push(format!(
        "{RESERVED_TAG_NAMESPACE}{}",
        "a".repeat(MAX_DIMENSION_NAME - RESERVED_TAG_NAMESPACE.len())
    ));
    for name in names {
        stored_by_both_writers(&format!("a dimension named {name:?}"), &name).await;
    }
}

/// RULE (the other side of the same one): the colon belongs to the reserved namespace alone, so
/// a name carrying one anywhere else is refused as an invalid parameter value naming the name.
#[tokio::test]
async fn a_colon_outside_the_reserved_namespace_is_refused_naming_the_name() {
    // The rows differ along WHERE the colon sits with respect to the reserved namespace: a
    // namespace of the caller's own, the reserved one spelled differently, the reserved one
    // with nothing or something illegal under it, and a second colon.
    let rows = [
        ("a namespace of the caller's own", "campaign:order"),
        ("a namespace that differs in case", "SES:configuration-set"),
        ("a namespace that merely starts the same", "sesv2:configuration-set"),
        ("the reserved namespace with nothing under it", "ses:"),
        ("a period under the reserved namespace", "ses:configuration.set"),
        ("a second colon under the reserved namespace", "ses:configuration:set"),
        ("a leading colon under no namespace at all", ":configuration-set"),
    ];
    for (case, name) in rows {
        refused_by_both_writers(
            &format!("a dimension name carrying {case}"),
            &one_dimension(name, "messageTag", "none"),
            EVENT_TYPES,
            "InvalidParameterValue",
            &format!(
                "Invalid dimension name <{name}>: only alphanumeric ASCII characters, \"_\", \
                 and \"-\" are allowed."
            ),
        )
        .await;
    }
}
