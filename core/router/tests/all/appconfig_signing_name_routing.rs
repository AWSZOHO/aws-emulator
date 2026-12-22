// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of what it read are carried by a
//! superset elsewhere, and this crate's one integration-test target links every service
//! crate, so its compiled code has to stay inside the link budget.
//!
//! What it held, and where each half is carried:
//!
//! * the CLAIM SPLIT of the shared `appconfig` signing name — that each service signing
//!   under it is claimed by exactly one claimant in the assembled router, over the
//!   framework's path-segment conjunct rather than the endpoint host — by
//!   [`super::appconfig_cloud_extension_signing_name_routing`], which pins the same split
//!   over THREE services sharing that name (the control plane, the data plane and the Cloud
//!   Extensions model) instead of the two this suite mounted, with the same "never a
//!   router-level refusal" assertions;
//! * the DEPLOYED-CONFIGURATION flow it built that split on — the application, environment
//!   and configuration profile created through the control plane, a configuration deployed
//!   into that environment, and the data plane then serving a session of it — by
//!   [`super::apigatewayv2_appconfig_get_configuration_subtype_estate`], which drives that
//!   same hierarchy and deployment and reads the deployed configuration back through the
//!   data plane.
