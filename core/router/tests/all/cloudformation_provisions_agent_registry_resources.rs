// SPDX-License-Identifier: CC0-1.0

//! Moved: the suite that deploys a CloudFormation stack declaring an
//! `AWS::AgentRegistry::Registry` and an `AWS::AgentRegistry::RegistryRecord` — and reads both
//! back through the Amazon Web Services Agent Registry control plane's own wire — now lives in
//! that stack's own crate, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! agent_registry_provisioning.rs`, where it mounts the owning service beside CloudFormation on
//! a router of its own.
//!
//! It is there rather than here because this crate's cross-service test binary links every
//! service and every suite beside it, and it sits at the link bound this project holds it to:
//! both services this suite needs are mountable from the CloudFormation crate's own test target,
//! so none of the coverage is lost and the bound is not pushed further.
//!
//! This file carries no item on purpose — `automod` declares one module per `tests/all/<name>.rs`
//! and an empty one compiles to nothing.
