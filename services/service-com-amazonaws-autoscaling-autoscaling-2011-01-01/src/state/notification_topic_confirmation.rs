// SPDX-License-Identifier: CC0-1.0

//! The confirmation a notification configuration is CONFIRMED on its topic by, as the call that
//! stores it makes it — and the refusal Amazon SNS answered that call, relayed to the caller.
//!
//! # The rule this module implements
//!
//! A notification configuration names a `TopicARN`, "the Amazon Resource Name (ARN) of the
//! Amazon SNS topic"
//! (`smithy_query(query="operation",operation="PutNotificationConfiguration")`), and the
//! configuration confirms itself on that topic the moment it is made
//! ([`super::sns_notifications`]). So the value does not stay inside this service: it is handed
//! to Amazon SNS with the notification, and Amazon SNS is what judges it as a parameter.
//!
//! A value that is a well-formed ARN of ANOTHER service's namespace
//! ([`super::notification_configurations::names_another_services_resource`]) is exactly such a
//! value — it addresses a service and a Region, so there is a call to make — and Amazon SNS
//! refuses it. The caller is then told what that service answered rather than a sentence this
//! service worded of its own: the downstream reason verbatim, inside the envelope the SDK layer
//! that relayed the call states around a failed call — which service answered, with what HTTP
//! status, under which request id and after how many attempts
//! ([`::service_common::relayed_refusal`], the workspace's ONE rendering of that envelope). That
//! is the only thing distinguishing "Auto Scaling asked Amazon SNS and Amazon SNS rejected the
//! ARN" from a parameter check made here, and it is the form every Auto Scaling SDK surfaces, so
//! a client that matches on it recognises this refusal too.
//!
//! Nothing is stored for such a value, whatever came of the call: the configuration's whole point
//! is a topic that can receive the group's notifications, and the value names none. Where nothing
//! ANSWERED at all — an emulator with no Amazon SNS mounted beside this service, a call the
//! transport itself refused — there is no downstream answer to relay, so the caller gets this
//! service's own form refusal for the member
//! ([`super::notification_configurations::invalid_topic_arn_message`]).
//!
//! LOCK ORDER: nothing here takes a lock of this service's store, and the call is made with none
//! held — the caller renders the notification in its own critical section and asks afterwards, so
//! nothing awaits while this service's state is locked.
//!
//! The call is made the way every call of this service to another is: the AWS SDK over the
//! emulator's own IN-PROCESS callback ([`super::sns_notifications::sns_client`]). Nothing here
//! opens a socket or leaves the host — the ARN a caller supplied is not an address this code
//! dials, it is a value handed to Amazon SNS INSIDE this process, and the only thing read out of
//! it is which Region of this emulator the call is addressed in, under the workspace's one
//! Region-label grammar.

/// The name the SDK layer that relays a call to Amazon SNS reports that service by, which is the
/// name the relayed envelope carries — neither its endpoint prefix nor the casing of its `sdkId`.
const SNS_SDK_SERVICE: &str = "Sns";

/// The status a relayed answer is reported under when the answer itself carried none: a refusal
/// of the caller's own parameter is a client fault, which is the class every such answer belongs
/// to.
const DEFAULT_REFUSED_STATUS: u16 = 400;

/// The refusal Amazon SNS answered the confirmation of `topic_arn` with, as this service relays
/// it — or `None` when nothing answered about the value at all.
///
/// `document` is the notification the configuration owes its topic, rendered against the group as
/// it stands, so the call that asks about the value is the call the configuration would have
/// made. `region` is the Region the request was signed for, used only where the value names no
/// Region of its own.
pub async fn relayed_confirmation_refusal<E>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    topic_arn: &str,
    document: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    answered_refusal(callback, region, topic_arn, document)
        .await
        .map(crate::scaffolded::Scaffolded::validation_error)
}

/// The whole message such a refusal carries: the sentence Amazon SNS worded, then the clause
/// naming the call it came from.
///
/// `None` when the call was not answered by that service — see this module's own documentation.
async fn answered_refusal(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    topic_arn: &str,
    document: &str,
) -> Option<String> {
    // The Region reaches the authority of the endpoint this hop is addressed on, so it is read
    // under the Region grammar — of the value's own field where it carries one, else of the
    // Region the request was signed for — exactly as every other call of this service is
    // addressed ([`super::sns_notifications::sns_client`]).
    let named = ::service_common::arn::parse(topic_arn).map(|arn| arn.region);
    let region = named
        .and_then(::service_common::arn::region_label)
        .or_else(|| ::service_common::arn::region_label(region))?;
    let answered = super::sns_notifications::sns_client(callback, region)
        .publish()
        .topic_arn(topic_arn)
        .message(document)
        .send()
        .await;
    let error = match answered {
        // Amazon SNS took the notification, so it did not refuse the value and there is nothing
        // to relay.
        Ok(_) => return None,
        Err(error) => error,
    };
    // Only an answer OF THAT SERVICE is relayed: the in-process transport's own refusals reach no
    // service at all, so they establish nothing about the value — the same reading every delivery
    // of this service makes of an answer ([`super::lifecycle_hook_notifications::answered_delivery`]).
    if super::lifecycle_hook_notifications::answered_delivery(&error)
        != super::lifecycle_hook_notifications::Delivery::Refused
    {
        ::tracing::warn!(
            topic = ?topic_arn,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "nothing answered about this notification configuration's topic, so the member's own \
             form refusal is what the caller is told"
        );
        return None;
    }
    let reason = ::aws_smithy_types::error::metadata::ProvideErrorMetadata::message(&error)
        .unwrap_or_default()
        .to_string();
    let raw = error.raw_response();
    let status = raw.map_or(DEFAULT_REFUSED_STATUS, |response| {
        response.status().as_u16()
    });
    // The identifier belongs to the ANSWER, so the one that answer carried is the one the envelope
    // states ([`::service_common::relayed_refusal::answered_request_id`]).
    let request_id = raw.map_or_else(
        ::service_common::query_error_envelope::new_request_id,
        |response| ::service_common::relayed_refusal::answered_request_id(response.headers()),
    );
    Some(format!(
        "{reason}{}",
        ::service_common::relayed_refusal::relay_envelope_of(
            ::service_common::relayed_refusal::RelayedCall::once(SNS_SDK_SERVICE, status),
            &request_id,
        )
    ))
}
