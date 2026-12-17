// SPDX-License-Identifier: CC0-1.0

//! A notification topic an identity does NOT have is absent from what this service reports,
//! rather than reported as an empty value.
//!
//! `GetIdentityNotificationAttributes` answers "whether an identity has Amazon Simple
//! Notification Service (Amazon SNS) topics set for bounce, complaint, and/or delivery
//! notifications" (`IdentityNotificationAttributes`), and the member naming each of those topics
//! carries "the Amazon Resource Name (ARN) of the Amazon SNS topic where Amazon SES publishes"
//! that class of notification. A class the identity has no topic for has no such ARN — "if the
//! parameter is omitted from the request or a null value is passed, `SnsTopic` is cleared and
//! publishing is disabled" (`SetIdentityNotificationTopicRequest$SnsTopic`) — so this wire
//! states that by leaving the member OUT of the attributes it reports, which is how a reader
//! tells "no topic" from a topic whose ARN happens to be empty text.
//!
//! The members are modelled `@required`
//! (`smithy_query(query="shape",shape="IdentityNotificationAttributes")`), so the generated
//! structure holds each as a plain `String` and the generated serializer writes every one of
//! them: there is no value an operation can put in such a field that renders as an absent
//! member. The report below is where the absent member is stated instead — it drops exactly the
//! EMPTY element of each of those three members from the document the renderer wrote, leaving
//! every other byte, the status and every header as the framework rendered them. A member
//! carrying a topic is untouched, so what the reporting operation computes from the store is
//! what the response states.
//!
//! It is applied to every response of this service, as the request-id report beside it is
//! ([`service_common::query_error_envelope`]), because a report is a property of the RESPONSE:
//! the three element names belong to that one shape of this model, so no other answer of this
//! service carries them.

use aws_smithy_runtime_api::http::Response as RtResponse;
use aws_smithy_types::body::SdkBody;

/// The members of `IdentityNotificationAttributes` that name a topic, each of which is reported
/// only for a class the identity really has a topic for.
const NOTIFICATION_TOPIC_MEMBERS: [&str; 3] = ["BounceTopic", "ComplaintTopic", "DeliveryTopic"];

/// The header a renderer that advertised a body length wrote it in, which a rewritten document
/// has to agree with.
const CONTENT_LENGTH: &str = "content-length";

/// The response with every EMPTY notification-topic member dropped from its document.
///
/// Lossless otherwise: a response whose body holds none of them — every other operation of this
/// service, and an identity reporting a topic for each class — is returned exactly as the
/// renderer wrote it, and a streamed body (which no `awsQuery` response has) is left alone.
pub fn without_unset_notification_topics(mut resp: RtResponse) -> RtResponse {
    let rewritten = {
        // An `awsQuery` document is built in memory by its renderer, so the bytes are readable
        // here.
        let Some(bytes) = resp.body().bytes() else {
            return resp;
        };
        let Ok(text) = ::std::str::from_utf8(bytes) else {
            return resp;
        };
        without_empty_topic_members(text)
    };
    let Some(rewritten) = rewritten else {
        return resp;
    };
    // Only a renderer that advertised a length needs it corrected.
    if resp.headers().get(CONTENT_LENGTH).is_some() {
        let length = rewritten.len().to_string();
        let _ = resp.headers_mut().try_insert(CONTENT_LENGTH, length);
    }
    *resp.body_mut() = SdkBody::from(rewritten);
    resp
}

/// `body` with the empty element of each notification-topic member removed, or `None` when it
/// holds none — which is what leaves a document nothing is dropped from byte-identical.
///
/// Both spellings of an empty element are read, because which one a document carries is the
/// renderer's choice and not this service's.
fn without_empty_topic_members(body: &str) -> Option<String> {
    let mut text = ::std::borrow::Cow::Borrowed(body);
    for member in NOTIFICATION_TOPIC_MEMBERS {
        for empty in [format!("<{member}></{member}>"), format!("<{member}/>")] {
            if text.contains(empty.as_str()) {
                text = ::std::borrow::Cow::Owned(text.replace(empty.as_str(), ""));
            }
        }
    }
    match text {
        ::std::borrow::Cow::Borrowed(_) => None,
        ::std::borrow::Cow::Owned(owned) => Some(owned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An attributes document reporting `topics` as the three topic members, in the order
    /// `IdentityNotificationAttributes` declares them.
    fn attributes(topics: [&str; 3]) -> String {
        let members: String = NOTIFICATION_TOPIC_MEMBERS
            .iter()
            .zip(topics)
            .map(|(member, topic)| format!("<{member}>{topic}</{member}>"))
            .collect();
        format!(
            "<GetIdentityNotificationAttributesResponse><NotificationAttributes><entry>\
             <key>sender@example.com</key><value>{members}<ForwardingEnabled>true\
             </ForwardingEnabled></value></entry></NotificationAttributes>\
             </GetIdentityNotificationAttributesResponse>"
        )
    }

    /// Only the members carrying no topic are dropped, whichever of the three they are.
    #[test]
    fn an_unset_topic_member_is_dropped_and_a_bound_one_is_kept() {
        let bound = "arn:aws:sns:us-east-1:123456789012:ses-bounce";
        // (case, the three topics the document reports, the members that must survive)
        let cases: [(&str, [&str; 3], &[&str]); 5] = [
            ("no topic at all", ["", "", ""], &[]),
            (
                "a bounce topic alone",
                [bound, "", ""],
                &["BounceTopic"],
            ),
            (
                "a complaint topic alone",
                ["", bound, ""],
                &["ComplaintTopic"],
            ),
            (
                "a delivery topic alone",
                ["", "", bound],
                &["DeliveryTopic"],
            ),
            (
                "a topic for every class",
                [bound, bound, bound],
                &["BounceTopic", "ComplaintTopic", "DeliveryTopic"],
            ),
        ];
        for (case, topics, kept) in cases {
            let document = attributes(topics);
            let reported = without_empty_topic_members(&document).unwrap_or(document.clone());
            for member in NOTIFICATION_TOPIC_MEMBERS {
                let expected = kept.contains(&member);
                let found = reported.contains(&format!("<{member}>"));
                assert_eq!(
                    found, expected,
                    "case {case:?}: expected {member} present={expected}, got {reported}"
                );
            }
            // Nothing but those members is touched: the entry and every other member stand.
            assert!(
                reported.contains("<ForwardingEnabled>true</ForwardingEnabled>")
                    && reported.contains("<key>sender@example.com</key>"),
                "case {case:?}: expected the rest of the document to stand, got {reported}"
            );
        }
    }

    /// A document holding no empty topic member is left byte-identical, which is what keeps every
    /// other answer of this service untouched.
    #[test]
    fn a_document_with_nothing_to_drop_is_left_alone() {
        for (case, document) in [
            ("another operation's answer", "<VerifyEmailIdentityResponse/>"),
            (
                "an error envelope",
                "<ErrorResponse><Error><Code>InvalidParameterValue</Code></Error></ErrorResponse>",
            ),
            (
                "an identity reporting every topic",
                "<GetIdentityNotificationAttributesResponse><BounceTopic>arn:aws:sns:us-east-1:\
                 123456789012:t</BounceTopic></GetIdentityNotificationAttributesResponse>",
            ),
        ] {
            let rewritten = without_empty_topic_members(document);
            assert!(
                rewritten.is_none(),
                "case {case:?}: expected the document to stand, got {rewritten:?}"
            );
        }
    }

    /// The SELF-CLOSING spelling of an empty member is dropped as well.
    #[test]
    fn a_self_closing_empty_member_is_dropped() {
        let document = "<GetIdentityNotificationAttributesResponse><BounceTopic/>\
                        <ForwardingEnabled>true</ForwardingEnabled>\
                        </GetIdentityNotificationAttributesResponse>";
        let reported = without_empty_topic_members(document)
            .unwrap_or_else(|| panic!("the empty member must be dropped from {document}"));
        assert!(
            !reported.contains("BounceTopic") && reported.contains("<ForwardingEnabled>"),
            "expected only the empty member to be dropped, got {reported}"
        );
    }
}
