// SPDX-License-Identifier: CC0-1.0

//! The ARRANGEMENT that puts this crate's HAND-WRITTEN type declarations in force.
//!
//! Four of this crate's type modules are written by hand rather than rendered from the model
//! snapshot: three shapes declared from the overlay models beside it, because the service's
//! wire carries what the snapshot does not declare (`smithy-model/LOCAL-ADDITIONS.md` states
//! each), and the projection that decides how a response headers policy's security headers
//! reach the wire. Every OTHER module of `src/ops/types/` is rendered from the snapshot and
//! rewritten whole by a model refresh, and each of them resolves a shape's Rust type by its
//! NAME through `types/mod.rs`.
//!
//! So the rule this suite pins is the arrangement itself: for a shape this crate declares by
//! hand, the type the generated modules resolve has to BE that declaration. A refresh that
//! renders a declaration of its own beside it — which is what a refreshed snapshot does,
//! since the snapshot still declares each of these shapes — would leave the generated
//! operation types carrying the snapshot's shape and silently drop from the wire exactly what
//! the hand-written declaration exists for.
//!
//! The rows span every hand-written shape declaration of this crate, each checked on the
//! members only that declaration carries. What each one then puts on the wire is pinned by
//! the suite named in its row.

use std::any::TypeId;

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::types_local;

/// One hand-written declaration: the type every GENERATED module resolves under that name,
/// the hand-written declaration itself, and the members only the hand-written declaration
/// carries.
struct Declaration {
    case: &'static str,
    /// The type a rendered module resolves for the shape.
    rendered: TypeId,
    /// The type the hand-written module declares for it.
    hand_written: TypeId,
    /// The member names the resolved type's own schema states.
    members: fn() -> Vec<&'static str>,
    /// The members the overlay adds to what the snapshot declares, which the resolved
    /// schema therefore has to state.
    added: &'static [&'static str],
}

/// Every hand-written shape declaration of this crate.
fn declarations() -> Vec<Declaration> {
    vec![
        Declaration {
            // `tests/all/distribution_summary_reported_members.rs` pins what it serves.
            case: "DistributionSummary",
            rendered: TypeId::of::<types::DistributionSummary>(),
            hand_written: TypeId::of::<
                types_local::distribution_summary_wire::DistributionSummary,
            >(),
            members: || member_names(types::DistributionSummary::SCHEMA),
            added: &["Logging", "AdminEnabled"],
        },
        Declaration {
            // `tests/all/continuous_deployment_policy_traffic_config_wire.rs` pins what it
            // serves.
            case: "ContinuousDeploymentPolicyConfig",
            rendered: TypeId::of::<types::ContinuousDeploymentPolicyConfig>(),
            hand_written: TypeId::of::<
                types_local::continuous_deployment_policy_config_wire::ContinuousDeploymentPolicyConfig,
            >(),
            members: || member_names(types::ContinuousDeploymentPolicyConfig::SCHEMA),
            added: &[
                "Type",
                "SingleWeightPolicyConfig",
                "SingleHeaderPolicyConfig",
            ],
        },
        Declaration {
            // `tests/all/origin_access_control_origin_type_set.rs` pins what it serves: the
            // origin type set is a property of the member's TARGET rather than of the member
            // list, so the declaration's identity is what this row has to check. That suite
            // also reads the snapshot itself, which declares four origin types and not the
            // API Gateway one — the rendered `ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES` is
            // no evidence either way, being rendered with this crate's overlays applied.
            case: "OriginAccessControlConfig",
            rendered: TypeId::of::<types::OriginAccessControlConfig>(),
            hand_written: TypeId::of::<
                types_local::origin_access_control_wire::OriginAccessControlConfig,
            >(),
            members: || member_names(types::OriginAccessControlConfig::SCHEMA),
            added: &[],
        },
        Declaration {
            case: "OriginAccessControlSummary",
            rendered: TypeId::of::<types::OriginAccessControlSummary>(),
            hand_written: TypeId::of::<
                types_local::origin_access_control_wire::OriginAccessControlSummary,
            >(),
            members: || member_names(types::OriginAccessControlSummary::SCHEMA),
            added: &[],
        },
    ]
}

/// The member names a shape's schema states, in the order it states them.
fn member_names(schema: ::aws_smithy_schema::Schema) -> Vec<&'static str> {
    schema
        .members()
        .iter()
        .filter_map(|member| member.member_name())
        .collect()
}

/// For every shape this crate declares by hand, the type the generated modules resolve is
/// that declaration — and its schema states the members only that declaration carries.
#[test]
fn every_generated_module_resolves_the_hand_written_declaration() {
    for declaration in declarations() {
        let case = declaration.case;
        assert_eq!(
            declaration.rendered, declaration.hand_written,
            "case {case}: the type the generated modules resolve is not the hand-written \
             declaration, so a rendered declaration of the same shape is in force"
        );
        let members = (declaration.members)();
        for added in declaration.added {
            assert!(
                members.contains(added),
                "case {case}: expected the resolved shape to state {added:?}, got {members:?}"
            );
        }
    }
}

/// The security headers a response headers policy configures travel through the hand-written
/// PROJECTION: this compiles only while the generated `ResponseHeadersPolicyConfig` holds it,
/// which is what makes every member of the configuration occupy an element of a serialized
/// policy (`tests/all/response_headers_policy_security_headers.rs` pins what that serves).
fn security_headers_member(
    config: types::ResponseHeadersPolicyConfig,
) -> Option<types_local::security_headers_wire::SecurityHeadersConfigProjection> {
    config.security_headers_config
}

/// A policy configuration that sets no security headers holds no projection, which is the
/// one statement that reads the member above at run time.
#[test]
fn the_security_headers_member_holds_the_hand_written_projection() {
    let configured = security_headers_member(types::ResponseHeadersPolicyConfig::default());
    assert!(
        configured.is_none(),
        "expected a default policy configuration to set no security headers, got {configured:?}"
    );
}
