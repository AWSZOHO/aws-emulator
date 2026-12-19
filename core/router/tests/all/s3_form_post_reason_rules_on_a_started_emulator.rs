// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove the two creation paths of one EventBridge-enabled bucket, routed by the reason
//! their envelopes carry — `PutObject` for a `PUT` and `POST Object` for a browser form POST,
//! so a rule whose pattern pins one of those reasons receives that path's events alone — on the
//! emulator a client STARTS, as a leg of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`].
//!
//! [`crate::s3_form_post_upload_routes_by_event_bridge_reason`] states and spans that rule on a
//! router assembled inside the test process, over both creation paths and both ways a client
//! addresses a bucket root for a form upload, and the S3 crate's own
//! `object_event_dual_destinations` pins it beside EventBridge and Amazon SQS alone. The front
//! door of the started binary — which service claims a request carrying no `Authorization`
//! header, no `X-Amz-Target` and a `Host` naming no service — is driven by
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`] itself and by the started-binary S3
//! suites beside it ([`crate::s3_notification_converts_on_a_started_emulator`] and
//! [`crate::s3_filtered_notification_reaches_its_queue_on_a_started_emulator`]).
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
