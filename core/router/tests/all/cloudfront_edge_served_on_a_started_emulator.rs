// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary leg, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the CloudFront edge, and the `AWS/CloudFront` series it fills, against the emulator
//! a customer STARTS. The rule its rows are rows of — that the value a distribution publishes
//! as `Distribution$DomainName` is answered on, that a viewer request carrying it is served out
//! of the distribution's own origin once the distribution reports `Deployed`, and that every
//! answer served there is counted into that distribution's own series, with the additional
//! series published exactly while its monitoring subscription is `Enabled` — is stated and
//! spanned by [`crate::cloudfront_dialled_edge_scheme_publishes_its_series`], which also pins
//! both halves of the published address, and by
//! `all/cloudfront_subscribed_minute_of_additional_metrics`, as this file's own header said.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A leg that re-drives a
//! rule its named in-process siblings already pin is where that reach is bought most cheaply,
//! so it asserts nothing, on purpose. That a published address is dialable from outside the
//! process that opened it, over the certificate the start published, stays pinned by the
//! started-emulator suites beside this one, which dial such an address on the shared harness
//! ([`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`]) — among them
//! [`crate::s3_object_created_invalidation_chain_on_a_started_emulator`], which drives this
//! service's own estate there.
