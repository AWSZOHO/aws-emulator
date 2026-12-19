// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of ONE rule, whose rows its sibling carries.
//!
//! What it held: a CloudFormation stack declaring an `AWS::GuardDuty::IPSet` — a CHILD resource
//! identified by the pair `(DetectorId, IpSetId)` — over the list formats, the S3 URL forms, the
//! named and unnamed declaration, both template spellings and the intrinsics the outputs read it
//! with.
//!
//! That rule — a stack's physical resource id is the identifier the OWNING service assigned, so
//! `Ref` and `Fn::GetAtt` resolve to a value that service's own read resolves — is pinned by the
//! sibling it named itself, `cloudformation_provisions_guardduty_detector`, for the detector such
//! a list hangs off, which is the half of the pair GuardDuty mints during the same deployment;
//! what an IP set's own members mean once stored is the GuardDuty crate's own suites'.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a second driving
//! of a rule a sibling pins is the first thing to go.
