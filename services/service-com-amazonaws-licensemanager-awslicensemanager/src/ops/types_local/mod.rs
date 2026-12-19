// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type modules.
//!
//! WHY THIS MODULE EXISTS. Some of this service's type modules are written by
//! hand rather than rendered from the model snapshot:
//!
//! * `types/token_data_types.rs` — the one `TokenData` type of this crate,
//!   declared from the overlay model beside the snapshot because AWS answers
//!   with a member the snapshot does not declare
//!   (`smithy-model/LOCAL-ADDITIONS.md`).
//! * `types/license_configuration_wire.rs` — the two shapes a license
//!   configuration is READ through, declared from that same overlay for the same
//!   reason.
//!
//! What cannot live in `types/mod.rs` is its DECLARATION. That file carries
//! `@generated`: a model update rewrites it from the model and lists exactly the
//! modules the generator rendered, so a refresh drops every hand-authored
//! module's `mod` line from it and the crate stops building. The `mod` line
//! lives here instead, in a module the generator does not write, declared from
//! `src/service.rs`: the one file this crate's scaffold emits once and never
//! regenerates.
//!
//! The module keeps its file where it is (a file at a generated path without the
//! `@generated` marker is hand-written, and an update neither overwrites nor
//! deletes one), so the `#[path]` below points back into `types/`. Every shape
//! is declared exactly once across this module and the rendered ones, and it is
//! re-exported here as well as from the generated module that would otherwise
//! declare it.

/// The `TokenData` every token this service reports is carried in, declared from
/// the overlay model so the member the snapshot omits reaches the wire.
#[path = "../types/token_data_types.rs"]
pub mod token_data_types;

/// The `GetLicenseConfigurationResponse` a single-resource read answers with and
/// the `LicenseConfiguration` a list reports each element through, declared from
/// the overlay model so the member the snapshot omits reaches both.
#[path = "../types/license_configuration_wire.rs"]
pub mod license_configuration_wire;

#[allow(unused_imports)]
pub use license_configuration_wire::*;

#[allow(unused_imports)]
pub use token_data_types::*;
