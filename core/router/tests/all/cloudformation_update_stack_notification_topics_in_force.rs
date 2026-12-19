// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its sibling pins.
//!
//! What it held: the notification topics an `UpdateStack` puts in force, and the stack events
//! published to them afterwards.
//!
//! The rule — a stack's own events are published to the notification topics in force on it — is
//! pinned by the sibling this suite named itself,
//! [`super::cloudformation_stack_event_notifications`], for the operations that put such a topic in
//! force and for the events each publishes.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its sibling pins is the first thing to go.
