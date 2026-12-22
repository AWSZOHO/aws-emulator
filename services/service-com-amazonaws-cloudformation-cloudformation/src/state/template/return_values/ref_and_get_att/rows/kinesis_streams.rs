// SPDX-License-Identifier: CC0-1.0

//! The two Amazon Kinesis Data Streams rows — the delivery CHANNEL and the registered CONSUMER —
//! carried in a file of their own so those rows live together and [`super`] stays inside the line
//! bound this project holds a file to.

use super::*;

/// What `Ref` returns for the delivery channel an `AWS::Kinesis::Channel` declares, and what
/// `Fn::GetAtt` reads off it.
///
/// "Ref returns the channel ARN", which is the handle every later call of that service on the
/// channel takes, so the ARN is the physical id — and it is the owning service's own, which
/// `super::super::provisioning` re-points once the create has answered
/// ([`crate::state::provisioner::kinesis_resources`]).
pub(super) fn channel_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let channel_arn = kinesis_channel_arn(region, name);
    attributes.insert(KINESIS_CHANNEL_ARN_ATTRIBUTE.to_string(), channel_arn.clone());
    (channel_arn, attributes)
}

/// The same for the consumer an `AWS::Kinesis::StreamConsumer` declares: "Ref returns the consumer
/// ARN", built around the stream its own `StreamARN` names, evaluated like any other declared
/// value; a declaration naming no stream has no ARN to build and keeps the name the naming rules
/// computed.
pub(super) fn consumer_return_values(
    properties: &Value,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let resolved = resolved_members(properties, &[KINESIS_STREAM_ARN_PROPERTY], scope, budget);
    let Some(stream_arn) = resolved
        .get(KINESIS_STREAM_ARN_PROPERTY)
        .and_then(Value::as_str)
    else {
        return (name.to_string(), attributes);
    };
    let consumer_arn = kinesis_consumer_arn(stream_arn, name);
    attributes.insert(
        KINESIS_CONSUMER_ARN_ATTRIBUTE.to_string(),
        consumer_arn.clone(),
    );
    attributes.insert(KINESIS_CONSUMER_NAME_ATTRIBUTE.to_string(), name.to_string());
    (consumer_arn, attributes)
}
