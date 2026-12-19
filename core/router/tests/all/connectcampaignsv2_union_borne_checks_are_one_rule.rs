// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read ONE service's rule — which layer of ConnectCampaignsV2 refuses a constrained leaf
//! that arrives behind a union member, the boundary walk or the handler's own check — and drove
//! only that service's operations, mounting Amazon Connect beside it solely so the fixture
//! could register the instance its campaign and its integrations belong to. That registration
//! is a write through the Connect crate's own seam, which the owning crate's test harness makes
//! as well, so the suite needed no second service on the router. Every row it read, and both
//! its cases, are read by
//! `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/union_borne_checks_are_one_rule.rs`,
//! which replaces it.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
