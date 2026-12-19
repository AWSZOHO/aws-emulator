// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over the inputs it
//! generalises over, by the crate that owns it, and the claim it rested on by the CloudFront
//! siblings beside it.
//!
//! It read `GET /2020-05-31/distribution/{Id}/config` through
//! `aws_emulator_router::build_router` for the two refusal classes a distribution identifier
//! earns. Both sentences, over the values that earn each of them, are pinned by the owning
//! crate's own suites — `absent_identifier_is_not_a_malformed_identifier.rs`,
//! `read_by_id_admission_before_lookup.rs` and `identifier_naming_another_kinds_record.rs` of
//! `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31` — and that a CloudFront
//! control-plane route is claimed by the control plane on the assembled emulator, rather than
//! by this service's data plane or by another service that claims the host, is pinned by the
//! router siblings that reach that same front door: `cloudfront_key_value_store_derived_host`,
//! `cloudfront_api_call_rule_states` and
//! `cloudfront_website_endpoint_origin_at_its_published_address`.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`. Why it is empty at all: this one test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every
//! release.
