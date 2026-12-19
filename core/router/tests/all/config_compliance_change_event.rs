// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the suites that already pin every rule it
//! read.
//!
//! It read ONE rule: that a Config rule's verdict CHANGING publishes one `Config Rules
//! Compliance Change` event on the account's default EventBridge bus, carrying the verdict
//! that now holds and — only where the change replaced one — the verdict it replaced, so an
//! EventBridge rule targeting a queue receives one message per change and none for a verdict
//! delivered again unchanged. That rule is pinned in full, over a TABLE of verdict sequences
//! and with Config, EventBridge and Amazon SQS mounted on one engine, by the Config crate's
//! own `config_recorded_resource_compliance` suite
//! (`services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/`), which
//! asserts the same envelope, the same `newEvaluationResult`/`oldEvaluationResult` pair and
//! the same silence when nothing moved; the delivered-verdict half this suite drove it from is
//! pinned by that crate's `config_external_evaluation_compliance` suite, and the publication
//! itself is ONE code path whichever half produced the verdict.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate and every suite beside it, and its compiled code has to stay inside the
//! link budget.
