// SPDX-License-Identifier: CC0-1.0

//! The quick-connect CREATE request as the request boundary reads it: the modelled shapes,
//! with the phone destination's modelled `@pattern` withheld from the constraint walk so
//! the handler is the layer that judges that number.
//!
//! WHY this declaration exists. `com.amazonaws.connect#PhoneNumber` carries its `@pattern`
//! in the published snapshot with every backslash of the expression escaped a second time,
//! so the expression the trait holds asks for a LITERAL backslash where the published one
//! asks for a `+` or a digit class: no number of the documented E.164 form satisfies it, and
//! the boundary walk would refuse every destination a caller can send — for an operation AWS
//! answers — with a framework `ValidationException` this operation models nowhere. The same
//! member is already off the boundary for `ClaimPhoneNumber` and `SearchAvailablePhoneNumbers`
//! (`src/state/phone_number_syntax.rs` states the rule and holds the published expressions);
//! this module is that rule applied where the member sits one structure DOWN, inside
//! `QuickConnectConfig.PhoneConfig`, which a top-level `skip_validation` cannot reach: the
//! walk descends through each nested value's OWN member schemas, so the nested shape has to
//! be declared here for its member's traits to be withheld.
//!
//! WHY it is declared HERE rather than edited into `types/shared_types.rs`. That copy is
//! rendered from the model and rewritten by every model refresh, which takes
//! `skip_validation` back off and silently puts the unsatisfiable expression back in front of
//! the handler. This module is hand-written, so a refresh neither overwrites nor deletes it.
//! Its `mod` line lives in `src/ops/types_local/mod.rs` for the same reason —
//! `types/mod.rs` carries `@generated`.
//!
//! Everything else about these shapes is the MODEL's, captured by the same derive the
//! generated copies use: the shape ids, the member names and their HTTP bindings, checked
//! against the model at compile time. Only the one member's constraint traits are withheld
//! (and the request's `InstanceId` label, which the handler refuses as this plane's own
//! modelled `InvalidParameterException`, the way every other instance-scoped operation of
//! this service refuses one). The shapes convert to the modelled input every other layer
//! already speaks, so the handler holds the modelled request from its first line on.
//!
//! `tests/all/quick_connect_lifecycle.rs` pins each declaration against the member list the
//! snapshot declares for its shape, so a refreshed model that adds a member, or spells the
//! expression as published, fails there rather than silently narrowing what this operation
//! accepts.

use crate::ops::types::{
    CreateQuickConnectInput, FlowQuickConnectConfig, PhoneNumberQuickConnectConfig,
    QueueQuickConnectConfig, QuickConnectConfig, UserQuickConnectConfig,
};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-connect-amazonconnectservice.json");

/// `PhoneNumberQuickConnectConfig` as the boundary reads it: the modelled shape with
/// `PhoneNumber`'s modelled `@pattern` withheld from the constraint walk, so the number
/// reaches the handler, which applies the expression the model publishes.
#[smithy_macros::smithy(
    shape = "com.amazonaws.connect#PhoneNumberQuickConnectConfig",
    skip_validation = ["PhoneNumber"]
)]
#[derive(Debug, Clone, Default)]
pub struct BoundaryPhoneNumberQuickConnectConfig {
    pub phone_number: String,
}

impl BoundaryPhoneNumberQuickConnectConfig {
    /// This configuration as the modelled shape the handler serves.
    pub fn into_modelled(self) -> PhoneNumberQuickConnectConfig {
        PhoneNumberQuickConnectConfig {
            phone_number: self.phone_number,
        }
    }
}

/// `QuickConnectConfig` as the boundary reads it: the modelled shape whose phone
/// destination is [`BoundaryPhoneNumberQuickConnectConfig`]. Every other member keeps the
/// modelled shape and every one of its constraints.
#[smithy_macros::smithy(shape = "com.amazonaws.connect#QuickConnectConfig")]
#[derive(Debug, Clone, Default)]
pub struct BoundaryQuickConnectConfig {
    pub quick_connect_type: String,
    pub user_config: Option<UserQuickConnectConfig>,
    pub queue_config: Option<QueueQuickConnectConfig>,
    pub phone_config: Option<BoundaryPhoneNumberQuickConnectConfig>,
    pub flow_config: Option<FlowQuickConnectConfig>,
}

impl BoundaryQuickConnectConfig {
    /// This configuration as the modelled shape the handler serves.
    pub fn into_modelled(self) -> QuickConnectConfig {
        QuickConnectConfig {
            quick_connect_type: self.quick_connect_type,
            user_config: self.user_config,
            queue_config: self.queue_config,
            phone_config: self
                .phone_config
                .map(BoundaryPhoneNumberQuickConnectConfig::into_modelled),
            flow_config: self.flow_config,
        }
    }
}

/// `CreateQuickConnectRequest` as the boundary reads it: the modelled shape carrying
/// [`BoundaryQuickConnectConfig`], with the `InstanceId` label's modelled `@length`
/// withheld as well, so the handler words this plane's refusal of a label it cannot read.
#[smithy_macros::smithy(
    shape = "com.amazonaws.connect#CreateQuickConnectRequest",
    skip_validation = ["InstanceId"]
)]
#[derive(Debug, Clone, Default)]
pub struct BoundaryCreateQuickConnectInput {
    pub instance_id: String,
    pub name: String,
    pub description: Option<String>,
    pub quick_connect_config: BoundaryQuickConnectConfig,
    pub tags: Option<std::collections::HashMap<String, String>>,
}

impl BoundaryCreateQuickConnectInput {
    /// This request as the modelled input the handler serves.
    pub fn into_modelled(self) -> CreateQuickConnectInput {
        CreateQuickConnectInput {
            instance_id: self.instance_id,
            name: self.name,
            description: self.description,
            quick_connect_config: self.quick_connect_config.into_modelled(),
            tags: self.tags,
        }
    }
}
