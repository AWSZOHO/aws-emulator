// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the alarm-action
//! rule its two siblings pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and nothing in this checkout can remove a file.
//!
//! It wrote a topic, a queue, that queue's policy, an `sqs` subscription and a metric alarm as a
//! CLIENT does — each over the wire an SDK addresses that service on, against the built binary on
//! its own port — then FORCED the alarm with `SetAlarmState` and asserted the rule that an alarm
//! whose `AlarmActions` names an SNS topic executes that action on every transition into `ALARM`,
//! one message per transition carrying the alarm's name, `NewStateValue` and `NewStateReason`,
//! with `ActionsEnabled` the switch that withholds the publish while the transition still happens.
//!
//! Both halves of that are driven elsewhere, each over a table rather than over this one estate:
//! [`crate::cloudwatch_client_evaluation_driven_alarm_action_on_a_started_emulator`] drives the
//! whole delivery chain on the STARTED binary with every resource written by a client, over both
//! wires this service's model declares — the `awsQuery` form body, where an action list arrives as
//! `AlarmActions.member.1`, and the `awsJson1_0` body — and over the same two scopings of the
//! subscribed queue's policy; and
//! [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`] drives the forced transition and
//! the `ActionsEnabled` contrast itself, in process over the whole mounted service set. So no rule
//! this file read is left without a reader: what it alone added was one more driving of the forced
//! leg on the started process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving, on the
//! started binary, of a rule two siblings pin is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
