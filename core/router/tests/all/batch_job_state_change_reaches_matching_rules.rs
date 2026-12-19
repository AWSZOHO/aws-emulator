// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its siblings pin.
//!
//! What it held: a Batch job's state changes delivered to the EventBridge rules whose patterns
//! match them — by source and detail type, by the queue inside `detail`, by the status inside
//! `detail` — and to no rule naming another queue, through the whole mounted service set.
//!
//! The rule — every status a job MOVES INTO is published once on the default bus as
//! `aws.batch` / `Batch Job State Change`, the submitted status excepted, and EventBridge routes
//! it by its content — is pinned by the siblings this suite named itself: the Batch crate's
//! `job_state_change_events.rs` over a table of job LIFECYCLES, with each published `detail` held
//! against what `DescribeJobs` reports, `job_submission_publishes_no_event.rs` over a table of
//! first moves, and `events_fan_out_to_each_matched_target` for the fan-out to several targets of
//! several services.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its siblings pin is the first thing to go.
