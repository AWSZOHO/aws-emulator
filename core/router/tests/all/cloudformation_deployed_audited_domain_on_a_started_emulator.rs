// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a CloudFormation-deployed Amazon OpenSearch Service domain becoming a usable
//! cluster — reported `Processing=false` with the `Endpoint` it published, that endpoint serving
//! the signed REST data plane including the security plugin's audit-configuration resource, and
//! every decision about an audited request delivered to the log group `AUDIT_LOGS` names —
//! driven against the built binary over TLS with signed calls.
//!
//! Who holds that rule now: [`crate::cloudformation_deployed_audited_domain_lifecycle`], which
//! spans what it generalises over on a router built inside the test process, and which is also
//! where the estate and the audit record this file read were already stated.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
