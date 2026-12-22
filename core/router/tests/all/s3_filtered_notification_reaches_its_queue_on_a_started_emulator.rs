// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: key-name filtered bucket notifications reaching their Amazon SQS queue —
//! exactly one `Records` message per object change whose key passes every rule of the
//! configuration's key-name `Filter`, none at all for a key that fails one, and the queue's own
//! access policy narrowed by `aws:SourceArn` admitting the publication — driven against the
//! built binary over TLS with signed calls.
//!
//! Who holds that rule now: the Amazon S3 crate's own notification-filter suites, over a wider
//! table on a router assembled inside a test process, and
//! [`crate::s3_notification_delivery_follows_the_destination_grant`] for the policy that admits
//! the publication; the queue destination of the same emitter is driven on the STARTED binary
//! beside this file by [`crate::s3_notification_converts_on_a_started_emulator`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
