// SPDX-License-Identifier: CC0-1.0

//! The METADATA of a stored flow, and the one rule a write of it follows.
//!
//! One concern, so one file. Two operations change a flow's metadata — `UpdateContactFlowName`
//! (its `Name` and `Description`) and `UpdateContactFlowMetadata` (those two plus its
//! `ContactFlowState`) — and they are the same write: resolve the flow the label names, refuse
//! a name another flow of the instance already holds, then replace the members the request
//! carried and stamp the modification instant. Writing it once here is what keeps the two from
//! drifting; each handler maps [`ContactFlowMetadataRefusal`] onto its own modelled errors,
//! which is all that differs between them.

use std::time::SystemTime;

use super::InstanceRecord;

/// The metadata a flow mutation carries: each member as the request named it, and `None`
/// where the request named none.
///
/// An absent member states nothing about the flow rather than clearing it, so it is the
/// difference between "set this" and "leave this alone" — which is why the request's own
/// optionality is carried through to the write instead of being flattened on the way.
#[derive(Debug, Clone, Default)]
pub struct ContactFlowMetadata {
    /// The modelled `ContactFlowName`.
    pub name: Option<String>,
    /// The modelled `ContactFlowDescription`.
    pub description: Option<String>,
    /// The modelled `ContactFlowState`; only `UpdateContactFlowMetadata` carries it.
    pub state: Option<String>,
}

/// Why a flow-metadata write could not be applied — the two refusals both operations model,
/// stated once so neither can answer one of them where the other answers the other.
#[derive(Debug, Clone)]
pub enum ContactFlowMetadataRefusal {
    /// No flow of this instance answers the `ContactFlowId` label the request carried.
    NoSuchFlow,
    /// ANOTHER flow of this instance already holds the name the request named, which is
    /// carried here so the refusal can state it.
    DuplicateName(String),
}

impl InstanceRecord {
    /// Apply `metadata` to the flow the `ContactFlowId` label `label` names, stamping `now`
    /// and `region` as the flow's modification instant and Region.
    ///
    /// Nothing is written unless the whole write is applied: the flow is resolved and the name
    /// is judged first, so a refused write leaves the stored flow exactly as it was. A flow
    /// name is unique within its instance, and the flow's OWN current name is not a duplicate
    /// — the name is held by the flow being changed.
    pub fn write_contact_flow_metadata(
        &mut self,
        label: &str,
        metadata: ContactFlowMetadata,
        now: SystemTime,
        region: &str,
    ) -> Result<(), ContactFlowMetadataRefusal> {
        let flow_id = self
            .contact_flow_for_label(label)
            .map(|flow| flow.id.clone())
            .ok_or(ContactFlowMetadataRefusal::NoSuchFlow)?;

        if let Some(name) = &metadata.name {
            if self
                .contact_flow_id_named(name)
                .is_some_and(|holder| holder != flow_id)
            {
                return Err(ContactFlowMetadataRefusal::DuplicateName(name.clone()));
            }
        }

        let flow = self
            .contact_flows
            .get_mut(&flow_id)
            .ok_or(ContactFlowMetadataRefusal::NoSuchFlow)?;
        if let Some(name) = metadata.name {
            flow.name = name;
        }
        if let Some(description) = metadata.description {
            flow.description = Some(description);
        }
        if let Some(state) = metadata.state {
            flow.state = state;
        }
        flow.last_modified_time = now;
        flow.last_modified_region = region.to_string();
        Ok(())
    }
}
