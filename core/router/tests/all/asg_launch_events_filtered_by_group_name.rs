// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the launch envelopes of two Auto Scaling groups against EventBridge rules filtered
//! by the groups' names. Both halves of what it held are pinned by the suites that own them:
//! that every instance a group brings into service is published once onto the account's default
//! bus as `aws.autoscaling` / `EC2 Instance Launch Successful`, naming the group and the
//! instance, is stated and spanned by
//! [`crate::asg_lifecycle_event_delivery_over_a_capacity_walk`] over a capacity walk and by
//! [`crate::asg_lifecycle_events_on_a_started_emulator`] on the started binary; WHICH rules an
//! envelope reaches for a pattern of a given shape (an exact value, a `prefix`, and the near
//! misses of each) is EventBridge's own rule, spanned by that service's own crate. What this
//! file held was those two rules driven together over one more capacity source.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
