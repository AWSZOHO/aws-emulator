// SPDX-License-Identifier: CC0-1.0

//! Which GATE a stage-transition call addresses.
//!
//! A pipeline's stages are a chain, and the boundary between two consecutive stages is
//! ONE thing: artifacts leaving the upstream stage and artifacts entering the downstream
//! one are the same crossing. `DisableStageTransition` / `EnableStageTransition` let a
//! caller address that one boundary from either side — as the upstream stage's
//! `Outbound` transition or as the downstream stage's `Inbound` one — and
//! `StageState$inboundTransitionState` reports it once, under the stage it leads INTO.
//!
//! So the stored state is keyed by the BOUNDARY rather than by the address the call used:
//! otherwise a hold taken from one side would be invisible to a reader looking from the
//! other, and releasing it from the other side would leave the boundary shut while the
//! reader called it open.
//!
//! The two boundaries at the ends of the chain have one address each — the first stage's
//! `Inbound` (the crossing INTO the pipeline) and the last stage's `Outbound` (the one
//! out of it) — so each is its own gate.

use super::*;

impl Pipeline {
    /// The gate `transition_type` of `stage_name` addresses, as the key its state is
    /// stored under: the stage the crossing leads INTO, and `Inbound`.
    ///
    /// An `Outbound` transition of a stage another stage follows names the boundary
    /// between the two, which is that next stage's `Inbound` transition. Every other
    /// address — any `Inbound` one, and the last stage's `Outbound` — is a gate of its
    /// own and is stored under itself.
    pub fn transition_gate(&self, stage_name: &str, transition_type: &str) -> (String, String) {
        if transition_type == TRANSITION_TYPE_OUTBOUND {
            if let Some(next) = self.stage_after(stage_name) {
                return (next, TRANSITION_TYPE_INBOUND.to_string());
            }
        }
        (stage_name.to_string(), transition_type.to_string())
    }

    /// The stage declared after `stage_name`, or `None` when `stage_name` is the last
    /// stage or is not declared at all.
    fn stage_after(&self, stage_name: &str) -> Option<String> {
        let index = self
            .declaration
            .stages
            .iter()
            .position(|stage| stage.name == stage_name)?;
        self.declaration
            .stages
            .get(index + 1)
            .map(|stage| stage.name.clone())
    }

    /// The stage declared before `stage_name`, or `None` when `stage_name` is the first
    /// stage or is not declared at all.
    fn stage_before(&self, stage_name: &str) -> Option<String> {
        let index = self
            .declaration
            .stages
            .iter()
            .position(|stage| stage.name == stage_name)?;
        self.declaration
            .stages
            .get(index.checked_sub(1)?)
            .map(|stage| stage.name.clone())
    }

    /// Every `(stage name, StageTransitionType)` address whose gate is DISABLED.
    ///
    /// One disabled gate answers to both of its addresses, because they name the same
    /// crossing: the engine asks whether an execution may leave a stage (`Outbound`) and
    /// whether it may enter the next one (`Inbound`), and a hold taken from either side
    /// has to stop both.
    pub fn disabled_transition_addresses(&self) -> BTreeSet<(String, String)> {
        let mut addresses: BTreeSet<(String, String)> = BTreeSet::new();
        for ((stage, transition_type), transition) in &self.transitions {
            if transition.enabled {
                continue;
            }
            addresses.insert((stage.clone(), transition_type.clone()));
            if transition_type == TRANSITION_TYPE_INBOUND {
                if let Some(previous) = self.stage_before(stage) {
                    addresses.insert((previous, TRANSITION_TYPE_OUTBOUND.to_string()));
                }
            }
        }
        addresses
    }
}
