// SPDX-License-Identifier: CC0-1.0

//! The configuration of a space, and how a requested change to it is resolved.
//!
//! `UpdateSpace`'s own doc states the rules this module implements: "Supply only the
//! fields to change. Omitted fields keep their current values", and "If the request
//! changes the set of strategies, a strategy's configuration, a retention setting, or the
//! extraction model, the space moves to `UPDATING` ... A request that only changes
//! strategy descriptions or repeats the values the space has stored is applied immediately
//! and doesn't change the status."
//!
//! So a change is resolved in two steps, both here: [`SpaceConfiguration::merged_with`]
//! builds the configuration the space would hold, member by member, from the request and
//! from what the space already holds; [`SpaceConfiguration::changes_behaviour`] answers
//! whether that configuration differs from the stored one in anything extraction depends
//! on — the strategy set, a strategy's configuration, a retention setting or the extraction
//! model — which is what the move to `UPDATING` is owed for. A description is deliberately
//! not part of that comparison.

use std::collections::BTreeMap;

use crate::ops::types::{MemoryStrategy, MemoryStrategyConfiguration, ValidationException};

use super::{
    check_custom_strategy, invalid_field, name_memory_strategies, render_configuration, Space,
};

/// The members of a space that `UpdateSpace` can change: the strategies that extract its
/// memories, its two retention settings and the model that does the extraction.
#[derive(Debug, Clone)]
pub struct SpaceConfiguration {
    /// Every strategy the space declares, each carrying the name it is stored under.
    pub memory_strategies: Vec<MemoryStrategy>,
    pub event_expiry_days: Option<i32>,
    pub memory_expiry_days: Option<i32>,
    pub extraction_model_id: Option<String>,
}

/// What one `UpdateSpace` request asks to change. Every member is absent when the request
/// omitted it, which the merge below reads as "keep the current value".
#[derive(Debug, Clone, Default)]
pub struct SpaceConfigurationChange {
    pub memory_strategies: Option<Vec<MemoryStrategy>>,
    pub event_expiry_days: Option<i32>,
    pub memory_expiry_days: Option<i32>,
    pub extraction_model_id: Option<String>,
}

impl SpaceConfiguration {
    /// The configuration a space would hold after `change` is applied, or the refusal the
    /// request earns.
    ///
    /// Each absent member of the request keeps the value this configuration holds. A
    /// supplied strategy list is the COMPLETE new set: "The service removes strategies that
    /// aren't in the list from the space", with each kept strategy — one the list names
    /// with the type and name the space already stores — keeping every configuration member
    /// the request omits for it.
    pub fn merged_with(
        &self,
        change: SpaceConfigurationChange,
    ) -> Result<Self, ValidationException> {
        let memory_strategies = match change.memory_strategies {
            None => self.memory_strategies.clone(),
            Some(requested) => self.merge_strategies(requested)?,
        };
        Ok(Self {
            memory_strategies,
            event_expiry_days: change.event_expiry_days.or(self.event_expiry_days),
            memory_expiry_days: change.memory_expiry_days.or(self.memory_expiry_days),
            extraction_model_id: change
                .extraction_model_id
                .or_else(|| self.extraction_model_id.clone()),
        })
    }

    /// Resolve the complete new strategy list against the stored one.
    fn merge_strategies(
        &self,
        requested: Vec<MemoryStrategy>,
    ) -> Result<Vec<MemoryStrategy>, ValidationException> {
        // "The list must name at least one strategy. You can't remove every strategy from
        // a space with UpdateSpace." The shape itself bounds only the maximum, so an empty
        // list reaches a handler and is refused here.
        if requested.is_empty() {
            return Err(invalid_field(
                "memoryStrategies",
                "memoryStrategies must name at least one strategy. You can't remove every \
                 memory strategy from a space with UpdateSpace.",
                "fieldValidationFailed",
            ));
        }

        let requested = name_memory_strategies(requested)?;
        let mut merged = Vec::with_capacity(requested.len());
        for strategy in requested {
            let kept = self.stored_strategy(&strategy);
            let strategy = match kept {
                None => strategy,
                Some(stored) => MemoryStrategy {
                    r#type: strategy.r#type,
                    name: strategy.name,
                    // The operation's own rule for every member of the request, "Omitted
                    // fields keep their current values".
                    description: strategy.description.or_else(|| stored.description.clone()),
                    configuration: merge_configuration(
                        stored.configuration.as_ref(),
                        strategy.configuration,
                    ),
                },
            };
            // "A CUSTOM strategy must set extractionPrompt": checked on the MERGED
            // strategy, because a kept one that omits the prompt still has the one the
            // space stores.
            check_custom_strategy(&strategy)?;
            merged.push(strategy);
        }
        Ok(merged)
    }

    /// The strategy this configuration stores under `strategy`'s type and name, which is
    /// what the doc calls a kept strategy: "To keep a strategy, include it with the same
    /// type and name that GetSpace returns."
    fn stored_strategy(&self, strategy: &MemoryStrategy) -> Option<&MemoryStrategy> {
        self.memory_strategies.iter().find(|stored| {
            stored.r#type == strategy.r#type && stored.name == strategy.name
        })
    }

    /// Whether moving from `self` to `next` changes anything extraction depends on: the set
    /// of strategies, a strategy's configuration, a retention setting or the extraction
    /// model. A strategy description is not one of them, so a request that only rewrites
    /// descriptions answers `false`.
    pub fn changes_behaviour(&self, next: &Self) -> bool {
        self.event_expiry_days != next.event_expiry_days
            || self.memory_expiry_days != next.memory_expiry_days
            || self.extraction_model_id != next.extraction_model_id
            || strategy_behaviour(&self.memory_strategies) != strategy_behaviour(&next.memory_strategies)
    }
}

impl Space {
    /// The configuration this space currently reports.
    pub fn configuration(&self) -> SpaceConfiguration {
        SpaceConfiguration {
            memory_strategies: self.memory_strategies.clone(),
            event_expiry_days: self.event_expiry_days,
            memory_expiry_days: self.memory_expiry_days,
            extraction_model_id: self.extraction_model_id.clone(),
        }
    }

    /// Make `configuration` the one this space reports from now on.
    pub fn apply_configuration(&mut self, configuration: SpaceConfiguration) {
        self.memory_strategies = configuration.memory_strategies;
        self.event_expiry_days = configuration.event_expiry_days;
        self.memory_expiry_days = configuration.memory_expiry_days;
        self.extraction_model_id = configuration.extraction_model_id;
    }
}

/// Merge one strategy's configuration: "For a kept strategy, any configuration member you
/// omit keeps its current value. It doesn't return to the default, and you can't clear a
/// member once it's set."
fn merge_configuration(
    stored: Option<&MemoryStrategyConfiguration>,
    requested: Option<MemoryStrategyConfiguration>,
) -> Option<MemoryStrategyConfiguration> {
    let Some(requested) = requested else {
        return stored.cloned();
    };
    let Some(stored) = stored else {
        return Some(requested);
    };
    Some(MemoryStrategyConfiguration {
        extraction_prompt: requested
            .extraction_prompt
            .or_else(|| stored.extraction_prompt.clone()),
        extract_every_n_messages: requested
            .extract_every_n_messages
            .or(stored.extract_every_n_messages),
        extract_every_n_tokens: requested
            .extract_every_n_tokens
            .or(stored.extract_every_n_tokens),
        idle_timeout_seconds: requested.idle_timeout_seconds.or(stored.idle_timeout_seconds),
        extraction_seed_top_k: requested
            .extraction_seed_top_k
            .or(stored.extraction_seed_top_k),
        extraction_seed_recent_n: requested
            .extraction_seed_recent_n
            .or(stored.extraction_seed_recent_n),
        consolidation_enabled: requested
            .consolidation_enabled
            .or(stored.consolidation_enabled),
    })
}

/// A strategy list as the SET the doc speaks of: each strategy keyed by the type and name
/// it is stored under, carrying the canonical text of its configuration. Two lists that
/// differ only in order, or only in a description, render alike.
fn strategy_behaviour(strategies: &[MemoryStrategy]) -> BTreeMap<(&str, &str), String> {
    strategies
        .iter()
        .map(|strategy| {
            (
                (strategy.r#type.as_str(), strategy.name.as_deref().unwrap_or("")),
                strategy
                    .configuration
                    .as_ref()
                    .map(render_configuration)
                    .unwrap_or_default(),
            )
        })
        .collect()
}
