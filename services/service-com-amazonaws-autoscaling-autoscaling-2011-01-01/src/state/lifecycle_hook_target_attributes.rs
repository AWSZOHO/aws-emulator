// SPDX-License-Identifier: CC0-1.0

//! The ONE read of a notification TARGET's own attributes, for every gate that judges a lifecycle
//! hook's target before the hook is written.
//!
//! Two of those gates ask the target's own service what it reports about itself: the customer
//! managed key it seals what it receives under ([`super::lifecycle_hook_target_key`]) and the
//! resource-based policy it carries ([`super::lifecycle_hook_target_policy`]). Both are attributes
//! of the SAME resource, published by the SAME operation of the service that owns it
//! (`GetQueueAttributes` for an Amazon SQS queue, `GetTopicAttributes` for an Amazon SNS topic), so
//! the read is stated here once rather than per gate: two gates cannot address one target
//! differently, and what an unanswered read establishes is read the same way for both.
//!
//! The hop is the AWS SDK over the emulator's own IN-PROCESS callback, exactly as the publish
//! itself is ([`super::lifecycle_hook_notifications`]): nothing here opens a socket or leaves the
//! host. A queue is addressed through the workspace's one reading of a queue ARN into the url
//! Amazon SQS takes ([`::service_common::sqs_client::queue_url_of_arn`]), which is also what the
//! delivery of the message is addressed by — so the queue whose attributes are read is the queue
//! the message would be sent to.
//!
//! A target whose own service did not answer is `None`: nothing about that target is established,
//! so the gate that asked withholds nothing and the publish itself answers for it.
//!
//! LOCK ORDER: nothing here takes a lock of this service's store, and every hop is made with none
//! held.

/// The attribute the target `target_arn` reports under `name`, as the service that OWNS that
/// target reports it: the value it carries, the EMPTY value for a target that carries none of that
/// attribute, and `None` for a target of a kind this service publishes nothing to and for one its
/// own service did not answer about at all.
pub async fn target_attribute(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    target_arn: &str,
    name: &str,
) -> Option<String> {
    let vendor = ::service_common::arn::vendor(target_arn)?;
    if vendor == super::lifecycle_hook_notifications::SQS_PUBLISH.0 {
        return queue_attribute(callback, region, target_arn, name).await;
    }
    if vendor == super::sns_notifications::SNS_ARN_VENDOR {
        return topic_attribute(callback, region, target_arn, name).await;
    }
    None
}

/// The attribute `name` Amazon SQS reports for the queue `queue_arn` names.
async fn queue_attribute(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    queue_arn: &str,
    name: &str,
) -> Option<String> {
    let queue_url = ::service_common::sqs_client::queue_url_of_arn(queue_arn)?;
    let attribute = ::aws_sdk_sqs::types::QueueAttributeName::from(name);
    let answered = ::service_common::sqs_client::sqs_client_over_callback(callback, region)
        .get_queue_attributes()
        .queue_url(&queue_url)
        .attribute_names(attribute.clone())
        .send()
        .await;
    match answered {
        Ok(reported) => Some(
            reported
                .attributes()
                .and_then(|held| held.get(&attribute))
                .cloned()
                .unwrap_or_default(),
        ),
        Err(error) => {
            unread_target(queue_arn, &error);
            None
        }
    }
}

/// The attribute `name` Amazon SNS reports for the topic `topic_arn` names, read for the same
/// reason and in the same way a queue's is.
async fn topic_attribute(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    topic_arn: &str,
    name: &str,
) -> Option<String> {
    let answered = super::sns_notifications::sns_client(callback, region)
        .get_topic_attributes()
        .topic_arn(topic_arn)
        .send()
        .await;
    match answered {
        Ok(reported) => Some(
            reported
                .attributes()
                .and_then(|held| held.get(name))
                .cloned()
                .unwrap_or_default(),
        ),
        Err(error) => {
            unread_target(topic_arn, &error);
            None
        }
    }
}

/// Note that the target's own service did not state its attributes, so nothing of that target is
/// judged by the gate that asked and the publish itself answers for it.
///
/// Visible to an operator: a lookup nothing answered lets the publish through, so without this line
/// it would be indistinguishable from a target whose own service admitted the publish. The ARN is
/// rendered in its escaped `Debug` form, so a request naming a target that carries a newline cannot
/// forge a log line.
fn unread_target<E: ::std::error::Error + 'static, R: ::std::fmt::Debug>(
    target_arn: &str,
    error: &::aws_smithy_runtime_api::client::result::SdkError<E, R>,
) {
    ::tracing::warn!(
        target = ?target_arn,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "this notification target was not judged: nothing answered for its attributes, so the \
         publish answers for it"
    );
}
