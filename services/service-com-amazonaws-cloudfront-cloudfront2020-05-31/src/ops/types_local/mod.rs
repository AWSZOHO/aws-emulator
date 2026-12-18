// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type modules.
//!
//! WHY THIS MODULE EXISTS. Four of this service's type modules are written by hand rather
//! than rendered from the model snapshot: three shapes whose published member list or value
//! set is not the one the service serializes, declared from the overlay models beside the
//! snapshot (see `smithy-model/LOCAL-ADDITIONS.md`), and the projection that decides how a
//! response headers policy's security headers reach the wire (each module's own docs say
//! why). What cannot live in `types/mod.rs` is their DECLARATION: that file carries
//! `@generated`, so a model update rewrites it listing exactly the modules the generator
//! rendered and drops every hand-written module's `mod` line from it. The `mod` line lives
//! here instead, in a module the generator does not write, declared from `src/service.rs` —
//! one of the files this crate's scaffold emits once and never regenerates.
//!
//! Each module keeps its file where the shapes it belongs with live (a file at a generated
//! path without the `@generated` marker is hand-written, and an update neither overwrites
//! nor deletes one), so the `#[path]` below points back into `types/`. Everything is
//! re-exported here, so `use crate::service::types_local::*;` resolves what the model's own
//! rendering does not carry; the generated `shared_types.rs` re-exports each type as well,
//! so `use super::types::*` in a handler resolves it exactly as it resolves a rendered
//! shape.

/// The `ContinuousDeploymentPolicyConfig` a policy is submitted and reported as, declared
/// from the overlay model so the three traffic-configuration elements the snapshot omits
/// reach the wire.
#[path = "../types/continuous_deployment_policy_config_wire.rs"]
pub mod continuous_deployment_policy_config_wire;

#[allow(unused_imports)]
pub use continuous_deployment_policy_config_wire::*;

/// The `DistributionSummary` every distribution listing reports, declared from the overlay
/// model so the two elements the snapshot omits reach the wire.
#[path = "../types/distribution_summary_wire.rs"]
pub mod distribution_summary_wire;

#[allow(unused_imports)]
pub use distribution_summary_wire::*;

/// The origin access control shapes carrying an origin type, declared from the overlay model
/// so the value set a request may carry is the one the service admits.
#[path = "../types/origin_access_control_wire.rs"]
pub mod origin_access_control_wire;

#[allow(unused_imports)]
pub use origin_access_control_wire::*;

/// How a response headers policy's security headers reach the wire: every member of the
/// configuration occupies an element, an unset one as the empty element.
#[path = "../types/security_headers_wire.rs"]
pub mod security_headers_wire;

#[allow(unused_imports)]
pub use security_headers_wire::*;
