// SPDX-License-Identifier: CC0-1.0

//! The contact READ request as the request boundary reads it: the modelled shape, with
//! both path labels' modelled `@length` withheld from the constraint walk, so the handler
//! is the layer that judges them.
//!
//! WHY this declaration exists. `DescribeContact` classifies both of its path labels
//! itself, before it resolves any state: a label the service could never have minted names
//! no contact that could exist whatever the store holds, so it is refused with this
//! operation's OWN modelled `InvalidParameterException` (HTTP 400), naming the member. A
//! member whose `@length` the boundary walk can still see never reaches the handler: the
//! walk refuses it first, with a framework `ValidationException` — an error shape this
//! operation models nowhere, and whose prose quotes the rejected label back to the caller.
//! So both labels carry `skip_validation` here, and the handler applies the bounds.
//!
//! WHY it is declared HERE rather than taken from `types/describe_contact_types.rs`. That
//! file is rendered from the model and rewritten by every model update that touches a shape
//! this operation reaches — `Contact` alone pulls in some fifty of them — which takes
//! `skip_validation` back off and silently puts the framework's envelope back in front of
//! the handler. This module is hand-written, so an update neither overwrites nor deletes
//! it. Its `mod` line lives in `src/ops/types_local/mod.rs` for the same reason —
//! `types/mod.rs` carries `@generated`.
//!
//! Everything else about the shape is the MODEL's, captured by the same derive the
//! generated copy uses: the shape id, the member names and their HTTP bindings, checked
//! against the model at compile time. Only those two members' constraint traits are
//! withheld, and nothing about the wire is hand-written. The shape converts to the
//! modelled input every other layer already speaks, so the handler holds the modelled
//! request from its first line on.

use crate::ops::types::DescribeContactInput;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-connect-amazonconnectservice.json");

/// `DescribeContactRequest` as the boundary reads it: the modelled shape with both labels'
/// modelled `@length` withheld from the constraint walk, so each reaches the handler that
/// words this plane's refusals.
#[smithy_macros::smithy(
    shape = "com.amazonaws.connect#DescribeContactRequest",
    skip_validation = ["InstanceId", "ContactId"]
)]
#[derive(Debug, Clone, Default)]
pub struct BoundaryDescribeContactInput {
    pub instance_id: String,
    pub contact_id: String,
}

impl BoundaryDescribeContactInput {
    /// This request as the modelled input the handler serves.
    pub fn into_modelled(self) -> DescribeContactInput {
        DescribeContactInput {
            instance_id: self.instance_id,
            contact_id: self.contact_id,
        }
    }
}
