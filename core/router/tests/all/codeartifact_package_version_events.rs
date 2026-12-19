// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its sibling pins.
//!
//! What it held: a CodeArtifact publish over a repository's npm endpoint and the retention a
//! downstream repository makes from an upstream one, each announced on the default bus as
//! `aws.codeartifact` / `CodeArtifact Package Version State Change` and routed to the rules whose
//! patterns match it, over the whole mounted service set.
//!
//! The rule is pinned by the sibling this suite named itself, the CodeArtifact crate's
//! `package_version_state_change_events.rs`, over a TABLE of triggers (a publish on either plane, a
//! status move, a removal, a copy, a retention), with each announced `detail` held against what
//! `DescribePackageVersion` reports; that an in-process publication addressed to the `events` key
//! is claimed and routed by the right mounted model with every service mounted is one rule, held by
//! the whole-router event suites that remain beside this one.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its sibling pins over a wider table is the first thing to go.
