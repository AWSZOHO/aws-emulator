// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept for the reason
//! [`crate::cognito_user_pool_replica_lifecycle_on_a_started_emulator`] is.
//!
//! It drove a group's Amazon SNS notifications to a client reading its queue with Amazon SQS's
//! longest long poll. The rule all of its rows are rows of (an Auto Scaling group configured with
//! `PutNotificationConfiguration` publishes each event type that configuration names onto the
//! topic it names, and a message published onto a topic reaches the queue subscribed to it) is
//! stated and spanned by [`crate::asg_notifications_for_an_endpoint_addressed_client`], which
//! drives the same rows for a client that reads its queue with repeated short polls, and by
//! [`crate::asg_notification_configurations_reach_only_their_topics`], which pins the selection;
//! what this file held was that same delivery read through one long poll instead.
//!
//! It asserts nothing, on purpose.
