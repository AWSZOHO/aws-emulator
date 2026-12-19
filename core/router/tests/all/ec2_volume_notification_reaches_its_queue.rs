// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its sibling pins.
//!
//! What it held: the outcome of an EBS volume create — created, or failed with the cause the
//! service that refused it stated, followed by the withdrawal of the volume it answered with —
//! published on the default bus as `aws.ec2` / `EBS Volume Notification` and routed to the rule
//! whose pattern names that result, over the whole mounted service set.
//!
//! The rule is pinned by the sibling this suite named itself, the EC2 crate's
//! `volume_create_notifications.rs`, over a table of key states and the one-event-per-created-volume
//! guarantee; that an in-process publication addressed to the `events` key is claimed and routed by
//! the right mounted model with every service mounted is one rule, held by the whole-router event
//! suites that remain beside this one.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its sibling pins over a wider table is the first thing to go.
