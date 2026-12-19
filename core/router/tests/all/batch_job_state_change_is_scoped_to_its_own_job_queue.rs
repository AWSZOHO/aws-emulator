// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its siblings pin.
//!
//! What it held: a Batch job submitted to one of two sibling queues, its `RUNNABLE` and `FAILED`
//! envelopes read off the queue an EventBridge rule pinned to that job queue's ARN delivers to,
//! with the other queue's rule observably empty until a job is submitted to it.
//!
//! The rule — every status a job MOVES INTO is published once on the default bus as
//! `aws.batch` / `Batch Job State Change` carrying the job's own record, the submitted status
//! excepted, and EventBridge routes each envelope by its content — is pinned by the siblings this
//! suite named itself: the Batch crate's `job_state_change_events.rs` over a table of job
//! lifecycles, with each `detail` held against what `DescribeJobs` reports, and
//! `job_submission_publishes_no_event.rs` over a table of first moves; the routing of one
//! envelope to the rules that match it and to no others is pinned by
//! `events_fan_out_to_each_matched_target` and by the other whole-router event suites beside it.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its siblings pin is the first thing to go.
