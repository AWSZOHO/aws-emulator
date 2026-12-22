// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the intersection of three rules its siblings each pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and nothing in this
//! checkout can remove a file.
//!
//! It drove a Container Insights alarm whose series holds NO datapoint at all: the alarm settling
//! into `ALARM` on the clock because its missing data is `breaching`, and the notification that
//! transition fires reaching exactly the subscribed queues whose own `Policy` grants the SNS
//! service principal `sqs:SendMessage` and no other, over the whole mounted service set.
//!
//! Each dimension of that is driven elsewhere, over a table rather than over this one wiring:
//! [`crate::cloudwatch_breaching_alarm_fires_through_the_whole_router`] drives the alarm over an
//! ABSENT series settling on the clock with `TreatMissingData` `breaching`, over the production
//! service set, with the action judged against the target's own access policy;
//! [`crate::ecs_container_insights_alarm_fans_out_to_its_granted_queues`] drives the clock-settled
//! transition of a Container Insights alarm through to the DESTINATION QUEUE's resource policy,
//! both halves of that decision on one topic at once;
//! [`crate::alarm_transition_rounds_reach_only_the_granted_queues`] drives that same queue-policy
//! decision round after round, reading the withheld half off the depths Amazon SQS reports; and
//! whether a cluster publishes its Container Insights series at all — the collection switch, a
//! cluster the account does not hold, a service a cluster does not hold — is owned by the Amazon
//! ECS crate's own suites. So no rule this file read is left without a reader: what it alone added
//! was the three driven together once.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The intersection of rules its
//! siblings already pin, over four services and a whole-emulator assembly, is where that reach is
//! bought most cheaply. It asserts nothing, on purpose.
