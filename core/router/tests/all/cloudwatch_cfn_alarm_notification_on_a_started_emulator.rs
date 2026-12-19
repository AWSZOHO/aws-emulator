// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process.
//!
//! What it held: a CloudFormation-deployed alarm's SNS action reaching the subscribed queue,
//! driven against the emulator a client starts (the built binary, on its own port, with request
//! authentication on, over TLS with SigV4-signed calls).
//!
//! `cloudwatch_cfn_alarm_action_topic_policy` pins that rule — an alarm moved into `ALARM`
//! executes the `AlarmActions` configured for that state, an SNS topic among them is published
//! the alarm's notification and hands it to every confirmed subscription, for a topic whose
//! access policy permits the publish and for no topic whose policy withholds it, the withheld
//! publish being accounted for in the alarm's own history — over a router assembled inside the
//! test process, and `crate::cloudwatch_cfn_generated_alarm_notification_envelope` pins the
//! envelope a generated-name estate delivers. So the rule itself stays asserted. The
//! configuration this suite added, the emulator as a client STARTS it, stays pinned by the
//! sibling alarm suites that drive the same started binary
//! (`crate::cloudwatch_client_forced_alarm_action_on_a_started_emulator`,
//! `crate::cloudwatch_client_evaluation_driven_alarm_action_on_a_started_emulator`).
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
