// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! The failover order an `AWS::RDS::DBInstance` declares in an Aurora stack is asserted in the
//! CloudFormation crate's own target, at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_db_instance_failover_order.rs`:
//! that crate's harness mounts Amazon RDS beside CloudFormation on one engine for exactly this
//! reason, so the deployment and both of Amazon RDS's reads of the member are driven there
//! without a suite here.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that one
//! service crate's target can run belongs in that crate.
