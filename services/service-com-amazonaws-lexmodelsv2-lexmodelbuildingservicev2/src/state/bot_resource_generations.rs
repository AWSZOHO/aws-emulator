// SPDX-License-Identifier: CC0-1.0

//! The generation requests this control plane holds for a bot locale: what
//! `StartBotResourceGeneration` records, and what `DescribeBotResourceGeneration` and
//! `ListBotResourceGenerations` read back off those records.
//!
//! A generation request is a JOB over one locale of one bot version, so the locale the request
//! names is resolved against the stored locales BEFORE any record is written, and a request
//! naming a locale the store does not hold leaves nothing behind. The locale also decides
//! whether a request is taken at all: the descriptive bot builder is a buildtime capability a
//! locale turns ON ([`BotLocale::descriptive_bot_builder`]), and a locale that has not is
//! refused ([`descriptive_bot_builder_disabled`]) rather than recorded against.
//!
//! A recorded request starts [`GENERATION_STATUS_IN_PROGRESS`] and the terminal status the
//! clock owes is due [`GENERATION_SETTLES_AFTER`] later: the due instant is stored and the
//! status is materialised by the next read, so a caller reading the request straight back
//! still observes the transient status, and nothing sleeps for it. The instant the transition
//! fell due is what `lastUpdatedDateTime` then reports ([`PendingJobStatus`]), so the order
//! two requests settle in is the order they were submitted in.
//!
//! The terminal status owed is the modelled FAILED state, carrying
//! [`GENERATION_NOT_PERFORMED_REASON`]: generating a bot locale configuration from a
//! natural-language prompt means running a foundation model over that prompt, which this
//! emulator does not do, so no request of it produces a configuration and none reaches the
//! status that says one is ready to retrieve. The record states that outcome where the
//! service states it — the status and the reasons beside it — rather than reporting work
//! that nothing performed, so the per-request read
//! (`src/ops/describe_bot_resource_generation.rs`) reports those reasons through the
//! `failureReasons` member documented for them and announces no `generatedBotLocaleUrl`:
//! there is no generated configuration for such an address to lead to.
//!
//! Every member a per-request read or a listing entry reports is read off the record
//! ([`BotResourceGeneration::summary`]) — the id the start minted, the prompt it was given,
//! the status the record carries, and the instants it was created and last updated at — so
//! both reads state what the store holds and nothing a read invented.
//!
//! The map is bounded by [`GENERATIONS_PER_LOCALE_QUOTA`] requests per locale, and a
//! generation cannot outlive the locale it was requested for, so it goes when that locale
//! goes.

use super::*;

use crate::ops::types::GenerationSummary;

/// `GenerationStatus` members this crate names. The full modelled set is
/// `smithy_query(query="shape",shape="GenerationStatus")`: Failed | Complete | InProgress. AWS
/// documents this one as the status a submitted generation request is in while Amazon Lex is
/// still generating the bot locale configuration.
pub const GENERATION_STATUS_IN_PROGRESS: &str = "InProgress";
/// See [`GENERATION_STATUS_IN_PROGRESS`]. The status of a request that has generated its bot
/// locale configuration: `StartBotResourceGeneration` documents it as the status to wait for
/// ("use the DescribeBotResourceGeneration operation to check on the status of the generation
/// and for the generatedBotLocaleUrl when the generation is complete").
///
/// It is here to record the modelled enum, not because a request of this control plane can
/// reach it: no configuration is generated here, so nothing schedules this status — see
/// [`BotResourceGeneration::started`].
pub const GENERATION_STATUS_COMPLETE: &str = "Complete";
/// See [`GENERATION_STATUS_IN_PROGRESS`]. The modelled status of a request that generated
/// nothing; `DescribeBotResourceGeneration` documents `failureReasons` as carrying "a list of
/// reasons why the generation of bot resources through natural language description failed".
pub const GENERATION_STATUS_FAILED: &str = "Failed";

/// Every member of the modelled `GenerationSortByAttribute` enum
/// (`smithy_query(query="shape",shape="GenerationSortByAttribute")`), which is what a
/// `ListBotResourceGenerations` request may name: a value outside this set is not a member of
/// the enum at all.
///
/// Both of them are attributes this listing sorts by, because the sort member's own
/// documentation (`smithy_query(query="doc",shape="GenerationSortBy",member="attribute")`)
/// lists both: `creationStartTime`, "the time at which the generation request was created",
/// and `lastUpdatedTime`, "the time at which the generation request was last updated".
pub const GENERATION_SORT_ATTRIBUTES: [&str; 2] = ["creationStartTime", "lastUpdatedTime"];

/// The attribute of [`GENERATION_SORT_ATTRIBUTES`] naming the instant a request was created —
/// the order a listing that asks for none is returned in.
pub const GENERATION_SORT_BY_CREATION: &str = "creationStartTime";

/// How long after a start the `InProgress` -> terminal transition of a generation request
/// falls due.
///
/// AWS documents the transition but not its duration (`StartBotResourceGeneration` answers
/// while the generation is under way, and the request later reaches the status in which the
/// generated bot locale configuration can be retrieved), so the span is CHOSEN: non-zero, so
/// a caller that reads the request straight back still observes `InProgress`, and short enough
/// that a client polling for the terminal status moves on quickly. Nothing sleeps for it — the
/// due instant is stored and the status is materialised by the next read, which is what the
/// clock already owed.
pub const GENERATION_SETTLES_AFTER: Duration = Duration::from_secs(3);

/// How many generation requests one bot locale may hold.
///
/// AWS publishes no quota for the descriptive bot builder's generation requests, so this
/// number is CHOSEN, and it is what bounds the stored requests: `StartBotResourceGeneration`
/// answers the modelled `ServiceQuotaExceededException` ("You have reached a quota for your
/// bot", HTTP 402) once a locale holds this many, so at most the locales this store may hold
/// times this many records, which a caller cannot grow past.
pub const GENERATIONS_PER_LOCALE_QUOTA: usize = 1_000;

/// Why a generation request this control plane recorded reaches
/// [`GENERATION_STATUS_FAILED`] rather than the status that says a configuration is ready.
///
/// Generating a bot locale configuration means running a foundation model over the prompt,
/// which this emulator does not do, so the request produces no configuration and the reason
/// says which part of it was not performed. It is reported through the `failureReasons`
/// member `DescribeBotResourceGeneration` documents for exactly that, and it is fixed text:
/// nothing of the request is interpolated into it.
pub const GENERATION_NOT_PERFORMED_REASON: &str =
    "The descriptive bot builder did not generate a bot locale configuration for this prompt: \
     this emulator runs no foundation model for it.";

/// What this control plane says when a generation is asked for in a locale that has not turned
/// the descriptive bot builder on.
///
/// The builder is a buildtime capability of the locale — the modelled
/// `BuildtimeSettings.descriptiveBotBuilder` carries `enabled`
/// (`smithy_query(query="shape",shape="DescriptiveBotBuilderSpecification")`) — so a locale
/// that has not enabled it has no builder to generate anything, and the start is refused with
/// the modelled `ValidationException` ("One of the input parameters in your request isn't
/// valid", HTTP 400) stated with this sentence. The locale the request named is the only
/// variable part; the rest is fixed text for this refusal.
#[must_use]
pub fn descriptive_bot_builder_disabled(locale_id: &str) -> String {
    format!(
        "descriptive-bot-builder is not enabled within the bot locale {locale_id}. \
         Please enable it and try again."
    )
}

/// A generation request, as `StartBotResourceGeneration` recorded it and
/// `ListBotResourceGenerations` reads it back.
#[derive(Debug, Clone)]
pub struct BotResourceGeneration {
    pub generation_id: String,
    /// The locale this request was made for: a generation belongs to one locale of one bot
    /// version, so every record carries that triple and every read is scoped by it.
    pub bot_id: String,
    pub bot_version: String,
    pub locale_id: String,
    /// The prompt the start was given, exactly as it specified it: one read reports it back,
    /// so what a caller asked for is what every later read states.
    pub generation_input_prompt: String,
    /// The Bedrock model the locale's descriptive bot builder names, or `None` where the
    /// locale named none — which is not the same as a model this service chose.
    pub model_arn: Option<String>,
    pub generation_status: String,
    pub failure_reasons: Vec<String>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The transition the clock owes this request. `None` once the request has reached a
    /// status nothing further is owed from. Set it through
    /// [`BotResourceGeneration::schedule_status`] rather than by hand.
    pub pending_status: Option<PendingJobStatus>,
}

impl BotResourceGeneration {
    /// The request a start records: in progress from the call that submitted it, with the
    /// terminal status the clock owes due [`GENERATION_SETTLES_AFTER`] later.
    ///
    /// That terminal status is [`GENERATION_STATUS_FAILED`], carrying
    /// [`GENERATION_NOT_PERFORMED_REASON`]: the status says what became of the WORK, and the
    /// work a generation request exists for — turning a natural-language prompt into a bot
    /// locale configuration — is not work this emulator performs, so a request cannot reach
    /// the status that says a configuration is there to retrieve. The modelled failure state
    /// is what the service has for a request that produced no configuration, and
    /// `failureReasons` is the member `DescribeBotResourceGeneration` documents for "a list
    /// of reasons why the generation of bot resources through natural language description
    /// failed", so the reason names what was not generated rather than leaving a caller to
    /// discover it from an address that resolves to nothing.
    pub fn started(
        generation_id: String,
        bot_id: String,
        bot_version: String,
        locale_id: String,
        generation_input_prompt: String,
        model_arn: Option<String>,
        now: SystemTime,
    ) -> Self {
        let mut generation = Self {
            generation_id,
            bot_id,
            bot_version,
            locale_id,
            generation_input_prompt,
            model_arn,
            generation_status: GENERATION_STATUS_IN_PROGRESS.to_string(),
            failure_reasons: Vec::new(),
            creation_date_time: now,
            last_updated_date_time: now,
            pending_status: None,
        };
        generation.schedule_status(
            GENERATION_STATUS_FAILED,
            vec![GENERATION_NOT_PERFORMED_REASON.to_string()],
            GENERATION_SETTLES_AFTER,
            now,
        );
        generation
    }

    /// Apply the status transition the clock has already made due, if any — the same contract
    /// as [`Export::settle`]. The instant the request was last updated moves to the instant
    /// that transition fell due, because that transition is what updated it, and the reasons
    /// the new status reports arrive with it.
    pub fn settle(&mut self) {
        let Some(pending) = self.pending_status.take() else {
            return;
        };
        if Instant::now() >= pending.due {
            self.generation_status = pending.status;
            self.failure_reasons = pending.failure_reasons;
            self.last_updated_date_time = pending.due_at;
        } else {
            self.pending_status = Some(pending);
        }
    }

    /// Schedule `status`, and the `failure_reasons` it reports, to become this request's once
    /// `after` has elapsed from `now`, which is the wall clock reading of the call that
    /// scheduled it.
    pub fn schedule_status(
        &mut self,
        status: &str,
        failure_reasons: Vec<String>,
        after: Duration,
        now: SystemTime,
    ) {
        self.pending_status = Some(PendingJobStatus {
            status: status.to_string(),
            due: Instant::now() + after,
            due_at: now + after,
            failure_reasons,
        });
    }

    /// Is this request one of the locale the triple names?
    #[must_use]
    pub fn is_in_locale(&self, bot_id: &str, bot_version: &str, locale_id: &str) -> bool {
        self.bot_id == bot_id && self.bot_version == bot_version && self.locale_id == locale_id
    }

    /// The stored `failureReasons`, as the wire shape renders them: absent rather than an empty
    /// list while the request has reached no status that reports one — the same contract as
    /// [`BotRecommendation::wire_failure_reasons`].
    #[must_use]
    pub fn wire_failure_reasons(&self) -> Option<Vec<String>> {
        (!self.failure_reasons.is_empty()).then(|| self.failure_reasons.clone())
    }

    /// This request as a `ListBotResourceGenerations` summary entry.
    #[must_use]
    pub fn summary(&self) -> GenerationSummary {
        GenerationSummary {
            generation_id: Some(self.generation_id.clone()),
            generation_status: Some(self.generation_status.clone()),
            creation_date_time: Some(to_date_time(self.creation_date_time)),
            last_updated_date_time: Some(to_date_time(self.last_updated_date_time)),
        }
    }
}

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// Mint an unused `generationId`, from the same counter and in the same `[0-9A-Z]{10}`
    /// space [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::mint_bot_id`] draws
    /// from, and checked against the stored generation requests before it is handed out.
    pub fn mint_generation_id(&mut self) -> String {
        loop {
            self.id_seq += 1;
            let candidate = render_id(self.id_seq);
            if !self.bot_resource_generations.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// How many generation requests the locale the triple names holds — what
    /// [`GENERATIONS_PER_LOCALE_QUOTA`] bounds.
    #[must_use]
    pub fn bot_resource_generations_in_locale(
        &self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
    ) -> usize {
        self.bot_resource_generations
            .values()
            .filter(|generation| generation.is_in_locale(bot_id, bot_version, locale_id))
            .count()
    }

    /// The stored generation request the triple and the id name, with any due status transition
    /// applied first — the same contract as
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::settled_bot_recommendation`], so
    /// a per-request read reports the status a listing of its locale would.
    ///
    /// A request is made FOR one locale of one bot version, so the triple is part of what
    /// identifies it: an id recorded against another locale is not this locale's request and is
    /// answered as a request this read holds none of.
    pub fn settled_bot_resource_generation(
        &mut self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
        generation_id: &str,
    ) -> Option<&BotResourceGeneration> {
        let generation = self.bot_resource_generations.get_mut(generation_id)?;
        if !generation.is_in_locale(bot_id, bot_version, locale_id) {
            return None;
        }
        generation.settle();
        Some(generation)
    }

    /// Every generation request of one locale, each with any due status transition applied
    /// first — the same contract as
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::settled_bot`], so a listing
    /// reports the status a per-request read would.
    pub fn settled_bot_resource_generations(
        &mut self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
    ) -> Vec<&BotResourceGeneration> {
        self.bot_resource_generations
            .values_mut()
            .filter_map(|generation| {
                if !generation.is_in_locale(bot_id, bot_version, locale_id) {
                    return None;
                }
                generation.settle();
                Some(&*generation)
            })
            .collect()
    }

    /// Drop every generation request of the locale the triple names, and answer how many went:
    /// a generation request cannot outlive the locale it was made for any more than any other
    /// resource of a locale can.
    pub fn remove_bot_resource_generations(
        &mut self,
        bot_id: &str,
        bot_version: Option<&str>,
        locale_id: Option<&str>,
    ) -> usize {
        let before = self.bot_resource_generations.len();
        self.bot_resource_generations.retain(|_, generation| {
            !(generation.bot_id == bot_id
                && bot_version.is_none_or(|version| generation.bot_version == version)
                && locale_id.is_none_or(|locale| generation.locale_id == locale))
        });
        before - self.bot_resource_generations.len()
    }
}
