// SPDX-License-Identifier: CC0-1.0

//! The BOT ANALYZER runs of a bot locale: the analysis `StartBotAnalyzer` records over one
//! locale of a bot version, and the recommendations
//! `DescribeBotAnalyzerRecommendation` reports of it.
//!
//! "Initiates an asynchronous analysis of your bot configuration [...] The analysis examines
//! your bot's configuration, including intents, utterances, slots, and conversation flows"
//! (`smithy_query(query="operation",operation="StartBotAnalyzer")`): the run is recorded
//! against ONE locale of one bot version, so every record carries that triple and every read
//! of it is scoped by the bot it was started for.
//!
//! What a run FOUND is examined off the stored configuration of that locale — its intents,
//! their utterances, their slots and what each intent answers with — by the call that records
//! the run ([`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::bot_locale_recommendations`]),
//! so the recommendations a caller reads back are over the definitions that were really there
//! when the analysis was asked for, and a later edit of the locale does not rewrite a finished
//! analysis.
//!
//! A run starts [`BOT_ANALYZER_STATUS_PROCESSING`] and the terminal
//! [`BOT_ANALYZER_STATUS_AVAILABLE`] falls due [`BOT_ANALYZER_SETTLES_AFTER`] later,
//! materialised by the next read exactly as an export's or a recommendation's own terminal
//! status is: the due instant is stored and nothing sleeps for it. The recommendations are
//! reported only once that status is the run's own — "The analysis must be in Available status
//! before recommendations can be retrieved".
//!
//! The map is BOUNDED by the locales the store may hold times
//! [`BOT_ANALYZER_RUNS_PER_LOCALE`]: once a locale holds that many, the OLDEST runs of it make
//! room for the new one, and a run that was dropped is reported exactly as one that was never
//! recorded.

use super::*;
use crate::ops::types::{BotAnalyzerHistorySummary, BotAnalyzerRecommendation, IssueLocation};

/// `BotAnalyzerStatus` members this crate names. The full modelled set is
/// `smithy_query(query="shape",shape="BotAnalyzerStatus")`: Processing | Available | Failed |
/// Stopping | Stopped. AWS documents this one as the status an analysis starts in — "The
/// initial status is Processing".
pub const BOT_ANALYZER_STATUS_PROCESSING: &str = "Processing";

/// See [`BOT_ANALYZER_STATUS_PROCESSING`]: the status in which the analysis results are there
/// to be read, which is what a recorded run reaches.
pub const BOT_ANALYZER_STATUS_AVAILABLE: &str = "Available";

/// See [`BOT_ANALYZER_STATUS_PROCESSING`]: the status an analysis carries while the cancel it
/// was asked for is taking effect — "Cancels an ongoing bot analysis execution."
pub const BOT_ANALYZER_STATUS_STOPPING: &str = "Stopping";

/// See [`BOT_ANALYZER_STATUS_PROCESSING`]: the terminal status a cancelled analysis reaches.
/// "Once stopped, the analysis cannot be resumed and no recommendations will be generated."
pub const BOT_ANALYZER_STATUS_STOPPED: &str = "Stopped";

/// The member of the modelled `AnalysisScope` enum
/// (`smithy_query(query="shape",shape="AnalysisScope")`, which declares exactly this one) that
/// asks for the analysis of one bot locale: "Currently only BotLocale scope is supported".
pub const ANALYSIS_SCOPE_BOT_LOCALE: &str = "BotLocale";

/// Members of the modelled `Priority` enum (`smithy_query(query="shape",shape="Priority")`:
/// High | Medium | Low), which is how a recommendation states how much it matters. This one is
/// what a finding that stops the locale from answering a user at all carries.
pub const PRIORITY_HIGH: &str = "High";

/// See [`PRIORITY_HIGH`]: what a finding that leaves the locale answering, but not the way AWS
/// recommends it answer, carries.
pub const PRIORITY_MEDIUM: &str = "Medium";

/// See [`PRIORITY_HIGH`]: what a finding about a conversation that ends without telling the
/// user anything carries — the bot still works, the turn is just silent.
pub const PRIORITY_LOW: &str = "Low";

/// The member of the modelled `SlotConstraint` enum
/// (`smithy_query(query="shape",shape="SlotConstraint")`: Optional | Required) that marks a
/// slot the bot must fill before the intent can be fulfilled.
const SLOT_CONSTRAINT_REQUIRED: &str = "Required";

/// The locales the bot analyzer analyses a bot in, in ascending order of their ids — which is
/// the order [`SUPPORTED_LOCALES`] lists the same ids in and the order a refusal of a locale
/// outside this set lists them in ([`locale_not_analysable_message`]).
///
/// The analysis is AI-powered, and the generative capabilities of Amazon Lex V2 are offered
/// for fewer locales than a bot can be built in, so the set an analysis may be asked for is
/// narrower than the locales themselves: a locale a bot holds is not necessarily one the
/// analyzer analyses, and not every English locale of [`SUPPORTED_LOCALES`] is one either.
pub const ANALYSABLE_LOCALES: [&str; 5] = ["en_AU", "en_GB", "en_IN", "en_US", "en_ZA"];

/// Does the bot analyzer analyse a bot in this locale? See [`ANALYSABLE_LOCALES`].
#[must_use]
pub fn is_analysable_locale(locale_id: &str) -> bool {
    ANALYSABLE_LOCALES.contains(&locale_id)
}

/// What this control plane says when an analysis is asked for a locale the bot analyzer does
/// not analyse.
///
/// The set a locale has to be drawn from is the SERVICE's rather than the model's — `localeId`
/// targets an unconstrained string — so the request is refused the way a value outside an
/// enumerated set is refused anywhere else in this tree: the counted envelope over the clause
/// that names the member the value was sent for and lists the values that member admits
/// (`::service_common::validation_message`, which spells both for every service), over
/// [`ANALYSABLE_LOCALES`]. The variable parts are the member name and that set; the locale the
/// request asked for is NOT echoed, because the clause states the admissible values in place of
/// the rejected one.
#[must_use]
pub fn locale_not_analysable_message() -> String {
    member_value_set_refusal(LOCALE_ID_MEMBER, &ANALYSABLE_LOCALES)
}

/// How the modelled requests of this plane name the member a locale is sent in
/// (`smithy_query(query="operation",operation="StartBotAnalyzer")`), which is how a constraint
/// clause about that member names it. See [`locale_not_analysable_message`].
pub const LOCALE_ID_MEMBER: &str = "localeId";

/// The refusal a value outside a set the SERVICE (not the model) restricts a member to earns:
/// the counted envelope over the member-path clause stating the admissible values.
///
/// Neither the envelope nor the clause nor the requirement sentence is spelled here — each is
/// taken from the shared home for boundary-refusal wording, so a set this service enforces in a
/// handler is stated with the same words the validating walk states a modelled enum with, and
/// `values` is listed in the order it is declared in.
#[must_use]
fn member_value_set_refusal(member: &str, values: &[&str]) -> String {
    let violation = ::smithy_server_runtime::Violation {
        path: member.to_string(),
        kind: ::smithy_server_runtime::ViolationKind::EnumValue(
            values.iter().map(|value| (*value).to_string()).collect(),
        ),
        // The clause states the set in place of the value, so there is none to echo.
        value: None,
        sensitive: false,
    };
    let clause = ::service_common::validation_message::valueless_clause(&violation)
        .unwrap_or_else(|| violation.message());
    ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause))
        .unwrap_or(clause)
}

/// What this plane says when a request does not carry the locale the call is about.
///
/// `localeId` is modelled OPTIONAL on the start and on the history, so the boundary validator
/// serves a request that names none and the operation itself is what refuses it: an analysis is
/// of ONE locale of a bot version, so a call that names no locale names nothing to analyse or
/// to list. The sentence has no variable part and names the member the way every other message
/// of this service names it ([`LOCALE_ID_LABEL`]).
#[must_use]
pub fn locale_id_required_message() -> String {
    format!("{LOCALE_ID_LABEL} is required")
}

/// What this control plane says when a cancel is asked for an analysis that is not ongoing.
///
/// "Cancels an ongoing bot analysis execution": only an analysis that is still processing has
/// anything left to cancel, and the refusal states which status the stored analysis carries
/// instead. The fixed text is `Can only stop analysis that is currently processing. Current
/// status: `, and the only variable part is that status, read off the record — a member of the
/// modelled `BotAnalyzerStatus` set ([`BOT_ANALYZER_STATUS_PROCESSING`]). No identifier of the
/// request is part of it.
#[must_use]
pub fn analysis_not_ongoing_message(status: &str) -> String {
    format!("Can only stop analysis that is currently processing. Current status: {status}")
}

/// How long after the call that started it an analysis reaches its terminal status.
///
/// AWS documents no duration for it (the API is asynchronous: the start answers `Processing`
/// and a client polls for the results), so the span is CHOSEN, and it is the one the other
/// jobs of this service settle in ([`EXPORT_SETTLES_AFTER`]): non-zero, so a caller that reads
/// the analysis straight back still observes `Processing`, and short enough that a client
/// polling for the results moves on quickly. Nothing sleeps for it — the due instant is stored
/// and the status is materialised by the next read, which is what the clock already owed.
pub const BOT_ANALYZER_SETTLES_AFTER: Duration = EXPORT_SETTLES_AFTER;

/// How many recommendations one page of `DescribeBotAnalyzerRecommendation` carries when the
/// request asks for no page size: the `maxResults` member documents it
/// (`smithy_query(query="doc",shape="DescribeBotAnalyzerRecommendationRequest",member="maxResults")`
/// — "The default is 5").
pub const DEFAULT_BOT_ANALYZER_PAGE: usize = 5;

/// How many history entries one page of `ListBotAnalyzerHistory` carries when the request asks
/// for no page size: that listing's own `maxResults` member documents it
/// (`smithy_query(query="doc",shape="ListBotAnalyzerHistoryRequest",member="maxResults")` —
/// "The default is 10"), which is not the default the recommendations are paged at.
pub const DEFAULT_BOT_ANALYZER_HISTORY_PAGE: usize = 10;

/// How many analysis runs this store keeps for one bot locale.
///
/// A CHOSEN bound, the one the other per-resource slices of this service are kept under: a run
/// is recorded by the operation that starts one, so without it a caller could grow the store
/// one record per call. Once a locale holds this many, the OLDEST runs of that locale are
/// dropped until the new one fits
/// ([`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::fit_bot_analyzer_runs`]), and a
/// run that was dropped is reported exactly as one that was never recorded.
pub const BOT_ANALYZER_RUNS_PER_LOCALE: usize = 100;

/// The most recommendations ONE analysis records, and therefore the most this store holds per
/// analysis.
///
/// A CHOSEN bound. A locale may hold as many intents and slots as its own quotas allow
/// ([`INTENTS_PER_LOCALE_QUOTA`], [`SLOTS_PER_INTENT_QUOTA`]), so without it the findings of
/// one analysis would grow with the product of those two: the examination stops once it has
/// this many, which is also the most a single page of them can carry ([`MAX_LIST_PAGE`]).
pub const BOT_ANALYZER_RECOMMENDATIONS_PER_ANALYSIS: usize = MAX_LIST_PAGE;

/// What this control plane says when a request names a resource it does not hold AND states
/// WHICH identifier failed to resolve.
///
/// It is [`resource_name_not_found`] with the identifier labelled: the fixed text is
/// `Failed to retrieve resource with name ` and ` since it does not exist`, and the variable
/// parts are how the service names the identifier that failed ([`LOCALE_ID_LABEL`],
/// [`BOT_ID_LABEL`]) and the value the REQUEST carried for it, copied verbatim — so a caller
/// reading the message sees which identifier it has to fix. No other identifier of the request
/// is part of it.
pub fn named_resource_not_found(label: &str, value: &str) -> String {
    resource_name_not_found(&format!("{label} {value}"))
}

/// How Amazon Lex V2 names a locale id in that sentence. See [`named_resource_not_found`].
pub const LOCALE_ID_LABEL: &str = "Locale ID";

/// How it names a bot id there. See [`named_resource_not_found`].
pub const BOT_ID_LABEL: &str = "Bot ID";

/// How it names the id an analysis of a bot was minted under there. See
/// [`named_resource_not_found`].
pub const BOT_ANALYZER_REQUEST_ID_LABEL: &str = "Request ID";

/// What an analysis of one bot locale is asked for and what it found, as the call that started
/// it recorded them, and `DescribeBotAnalyzerRecommendation` reads them back.
#[derive(Debug, Clone)]
pub struct BotAnalyzerRun {
    pub bot_analyzer_request_id: String,
    pub bot_id: String,
    pub bot_version: String,
    pub locale_id: String,
    /// The scope the request asked the analysis to run at, exactly as it named it: one read
    /// reports the locale it analysed, which is the scope's own subject.
    pub analysis_scope: String,
    pub bot_analyzer_status: String,
    pub creation_date_time: SystemTime,
    /// What the analysis found in the locale's configuration, in the order the results are
    /// served in. Examined by the call that recorded the run, so it is that instant's
    /// snapshot, and emptied by a cancel, which generates no recommendations at all.
    pub recommendations: Vec<BotAnalyzerRecommendation>,
    /// The transition the clock owes this run. `None` once it has reached a status nothing
    /// further is owed from. Set it through [`BotAnalyzerRun::schedule_status`] rather than by
    /// hand.
    pub pending_status: Option<PendingJobStatus>,
}

impl BotAnalyzerRun {
    /// The run a start records: processing from the call that submitted it, carrying what that
    /// call found in the locale's configuration, with
    /// [`BOT_ANALYZER_STATUS_AVAILABLE`] due [`BOT_ANALYZER_SETTLES_AFTER`] later.
    ///
    /// The examining an analysis exists to do is already done when the run is recorded, so
    /// what the clock owes is the status that tells a caller the results are there.
    pub fn started(
        bot_analyzer_request_id: String,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
        analysis_scope: &str,
        recommendations: Vec<BotAnalyzerRecommendation>,
        now: SystemTime,
    ) -> Self {
        let mut run = Self {
            bot_analyzer_request_id,
            bot_id: bot_id.to_string(),
            bot_version: bot_version.to_string(),
            locale_id: locale_id.to_string(),
            analysis_scope: analysis_scope.to_string(),
            bot_analyzer_status: BOT_ANALYZER_STATUS_PROCESSING.to_string(),
            creation_date_time: now,
            recommendations,
            pending_status: None,
        };
        run.schedule_status(BOT_ANALYZER_STATUS_AVAILABLE, BOT_ANALYZER_SETTLES_AFTER);
        run
    }

    /// Apply the status transition the clock has already made due, if any — the same contract
    /// as [`BotRecommendation::settle`].
    pub fn settle(&mut self) {
        let Some(pending) = self.pending_status.take() else {
            return;
        };
        if Instant::now() >= pending.due {
            self.bot_analyzer_status = pending.status;
        } else {
            self.pending_status = Some(pending);
        }
    }

    /// Schedule `status` to become this run's own once `after` has elapsed.
    ///
    /// A run reports no `lastUpdatedDateTime` of its own
    /// (`smithy_query(query="operation",operation="DescribeBotAnalyzerRecommendation")` carries
    /// only `creationDateTime`), so the wall clock reading the transition falls due at is of no
    /// use to any read and the transition carries only the instant it is owed at.
    pub fn schedule_status(&mut self, status: &str, after: Duration) {
        self.pending_status = Some(PendingJobStatus {
            status: status.to_string(),
            due: Instant::now() + after,
            due_at: SystemTime::now() + after,
            failure_reasons: Vec::new(),
        });
    }

    /// Has this run reached the status in which its results are there to be read?
    ///
    /// Read off the status the record CARRIES, so a run still inside the span the clock owes is
    /// not one yet: "The analysis must be in Available status before recommendations can be
    /// retrieved".
    #[must_use]
    pub fn available(&self) -> bool {
        self.bot_analyzer_status == BOT_ANALYZER_STATUS_AVAILABLE
    }

    /// The recommendations this run reports, which are the ones it found once its results are
    /// there to serve and none before that.
    #[must_use]
    pub fn reported_recommendations(&self) -> Vec<BotAnalyzerRecommendation> {
        if self.available() {
            self.recommendations.clone()
        } else {
            Vec::new()
        }
    }

    /// Is this analysis one a cancel can still stop — an ONGOING execution?
    ///
    /// Read off the status the record carries: an analysis that has reached a terminal status
    /// has nothing left to cancel, and one already stopping is being cancelled already.
    #[must_use]
    pub fn ongoing(&self) -> bool {
        self.bot_analyzer_status == BOT_ANALYZER_STATUS_PROCESSING
    }

    /// Cancel this analysis: it reports [`BOT_ANALYZER_STATUS_STOPPING`] from this call, with
    /// [`BOT_ANALYZER_STATUS_STOPPED`] due [`BOT_ANALYZER_SETTLES_AFTER`] later, and it
    /// generates no recommendations at all — "Once stopped, the analysis cannot be resumed and
    /// no recommendations will be generated" — so what it found is dropped as it is cancelled.
    pub fn stop(&mut self) {
        self.bot_analyzer_status = BOT_ANALYZER_STATUS_STOPPING.to_string();
        self.recommendations.clear();
        self.schedule_status(BOT_ANALYZER_STATUS_STOPPED, BOT_ANALYZER_SETTLES_AFTER);
    }

    /// This run as a `ListBotAnalyzerHistory` entry.
    #[must_use]
    pub fn summary(&self) -> BotAnalyzerHistorySummary {
        BotAnalyzerHistorySummary {
            bot_analyzer_status: self.bot_analyzer_status.clone(),
            creation_date_time: Some(to_date_time(self.creation_date_time)),
            bot_analyzer_request_id: self.bot_analyzer_request_id.clone(),
        }
    }
}

/// A run is held under the bot it analysed and the id it was minted with: one id names one
/// analysis of one bot.
pub type BotAnalyzerRunKey = (String, String);

/// [`BotAnalyzerRunKey`] for one run. ONE place states the form, so no two readers key the map
/// differently.
#[must_use]
pub fn bot_analyzer_run_key(bot_id: &str, bot_analyzer_request_id: &str) -> BotAnalyzerRunKey {
    (bot_id.to_string(), bot_analyzer_request_id.to_string())
}

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// Mint an unused `botAnalyzerRequestId`.
    ///
    /// The modelled `UUID` shape (len 36..36, pattern
    /// `^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$`) is the textual form of
    /// a version 4 UUID, so one is drawn with the `uuid` crate rather than rendered here, and
    /// the draw is checked against every stored run — across bots, so the id alone names one
    /// analysis.
    pub fn mint_bot_analyzer_request_id(&mut self) -> String {
        loop {
            let candidate = ::uuid::Uuid::new_v4().to_string();
            if !self
                .bot_analyzer_runs
                .keys()
                .any(|(_, id)| id == &candidate)
            {
                return candidate;
            }
        }
    }

    /// The stored run that bot and id name, with any due status transition applied first — the
    /// same contract as
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::settled_bot_recommendation`].
    pub fn settled_bot_analyzer_run(
        &mut self,
        bot_id: &str,
        bot_analyzer_request_id: &str,
    ) -> Option<&BotAnalyzerRun> {
        let run = self
            .bot_analyzer_runs
            .get_mut(&bot_analyzer_run_key(bot_id, bot_analyzer_request_id))?;
        run.settle();
        Some(run)
    }

    /// The stored run that bot and id name, mutably, with any due status transition applied
    /// first — what a cancel and a delete of its results move on.
    pub fn settled_bot_analyzer_run_mut(
        &mut self,
        bot_id: &str,
        bot_analyzer_request_id: &str,
    ) -> Option<&mut BotAnalyzerRun> {
        let run = self
            .bot_analyzer_runs
            .get_mut(&bot_analyzer_run_key(bot_id, bot_analyzer_request_id))?;
        run.settle();
        Some(run)
    }

    /// Every analysis recorded for one bot, NEWEST first — the order a history is read in — with
    /// each one's due status transition applied first, so the listing reports the status a
    /// per-analysis read would.
    ///
    /// `locale_id` and `bot_version` narrow the listing to the analyses of one locale or one
    /// version when the request names them: "You can filter the results by locale and bot
    /// version."
    pub fn settled_bot_analyzer_runs_of_bot(
        &mut self,
        bot_id: &str,
        locale_id: Option<&str>,
        bot_version: Option<&str>,
    ) -> Vec<&BotAnalyzerRun> {
        for run in self.bot_analyzer_runs.values_mut() {
            run.settle();
        }
        let mut listed: Vec<&BotAnalyzerRun> = self
            .bot_analyzer_runs
            .values()
            .filter(|run| run.bot_id == bot_id)
            .filter(|run| locale_id.is_none_or(|locale| run.locale_id == locale))
            .filter(|run| bot_version.is_none_or(|version| run.bot_version == version))
            .collect();
        listed.sort_by(|left, right| {
            right
                .creation_date_time
                .cmp(&left.creation_date_time)
                .then_with(|| {
                    left.bot_analyzer_request_id
                        .cmp(&right.bot_analyzer_request_id)
                })
        });
        listed
    }

    /// Forget one analysis of a bot: its results and the analysis itself, so neither a read of
    /// its recommendations nor the bot's history reports it any longer. Answers whether the
    /// control plane held one under that id.
    ///
    /// "Permanently deletes the recommendations and analysis results for a specific bot
    /// analysis request. This operation is provided for GDPR compliance and cannot be undone":
    /// what a delete leaves behind of the run is nothing, which is what a later read of the
    /// history reports.
    pub fn forget_bot_analyzer_run(
        &mut self,
        bot_id: &str,
        bot_analyzer_request_id: &str,
    ) -> bool {
        self.bot_analyzer_runs
            .remove(&bot_analyzer_run_key(bot_id, bot_analyzer_request_id))
            .is_some()
    }

    /// Drop the OLDEST runs of that locale until it holds fewer than
    /// [`BOT_ANALYZER_RUNS_PER_LOCALE`], and answer how many went. Called by the start that
    /// records a run, so the records a caller can make this store hold are capped however many
    /// analyses it asks for.
    pub fn fit_bot_analyzer_runs(
        &mut self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
    ) -> usize {
        let mut by_age: Vec<(SystemTime, BotAnalyzerRunKey)> = self
            .bot_analyzer_runs
            .iter()
            .filter(|(_, run)| {
                run.bot_id == bot_id && run.bot_version == bot_version && run.locale_id == locale_id
            })
            .map(|(key, run)| (run.creation_date_time, key.clone()))
            .collect();
        if by_age.len() < BOT_ANALYZER_RUNS_PER_LOCALE {
            return 0;
        }
        by_age.sort();
        let over = by_age.len() - BOT_ANALYZER_RUNS_PER_LOCALE + 1;
        by_age
            .into_iter()
            .take(over)
            .filter(|(_, key)| self.bot_analyzer_runs.remove(key).is_some())
            .count()
    }

    /// What an analysis of one locale of one bot version finds in its stored configuration:
    /// one recommendation per issue, in a stable order — the locale's own first, then one
    /// intent after another in the order the locale acquired them, each followed by its slots.
    ///
    /// Every finding is examined off the records this store holds for that locale, so a locale
    /// nothing is wrong with is analysed into no recommendations at all. The rules are the
    /// configuration faults the control plane can see:
    ///
    /// * a locale that defines no custom intent cannot answer a user at all, which is the same
    ///   condition a build of it is refused for ([`no_utterances_failure_reason`]);
    /// * a custom intent carrying no valid sample utterance cannot be recognised from what a
    ///   user says ([`Intent::has_valid_utterance`]);
    /// * a REQUIRED slot with no prompt leaves Amazon Lex nothing to elicit it with;
    /// * a slot no entry of its intent's `slotPriorities` orders has no place in the
    ///   elicitation order ([`Self::unprioritised_slots`]);
    /// * an intent that neither closes nor hands off to a fulfillment code hook ends its turn
    ///   without telling the user anything.
    #[must_use]
    pub fn bot_locale_recommendations(
        &self,
        bot_id: &str,
        bot_version: &str,
        locale_id: &str,
    ) -> Vec<BotAnalyzerRecommendation> {
        let mut intents: Vec<&Intent> = self
            .intents_in_locale(bot_id, bot_version, locale_id)
            .collect();
        intents.sort_by(|left, right| {
            left.creation_date_time
                .cmp(&right.creation_date_time)
                .then_with(|| left.intent_name.cmp(&right.intent_name))
        });

        let mut found: Vec<BotAnalyzerRecommendation> = Vec::new();
        if !intents.iter().any(|intent| intent.is_custom()) {
            found.push(finding(
                locale_id,
                None,
                None,
                PRIORITY_HIGH,
                NO_CUSTOM_INTENT_ISSUE.to_string(),
                NO_CUSTOM_INTENT_FIX.to_string(),
            ));
        }
        for intent in intents {
            // The examination stops once it holds as many findings as one analysis records, so
            // what it holds stays bounded however many intents and slots the locale has.
            if found.len() >= BOT_ANALYZER_RECOMMENDATIONS_PER_ANALYSIS {
                break;
            }
            if !intent.is_custom() {
                // An intent built on one Amazon Lex supplies carries that intent's own
                // utterances and responses, which this bot's configuration says nothing about,
                // so the rules below are not about it.
                continue;
            }
            if !intent.has_valid_utterance() {
                found.push(finding(
                    locale_id,
                    Some(&intent.intent_id),
                    None,
                    PRIORITY_HIGH,
                    no_utterance_issue(&intent.intent_name),
                    no_utterance_fix(&intent.intent_name),
                ));
            }
            if intent.intent_closing_setting.is_none() && intent.fulfillment_code_hook.is_none() {
                found.push(finding(
                    locale_id,
                    Some(&intent.intent_id),
                    None,
                    PRIORITY_LOW,
                    silent_fulfillment_issue(&intent.intent_name),
                    silent_fulfillment_fix(&intent.intent_name),
                ));
            }
            let mut slots: Vec<&Slot> = self
                .slots_in_intent(bot_id, bot_version, locale_id, &intent.intent_id)
                .collect();
            slots.sort_by(|left, right| {
                left.creation_date_time
                    .cmp(&right.creation_date_time)
                    .then_with(|| left.slot_name.cmp(&right.slot_name))
            });
            for slot in slots {
                let elicitation = &slot.value_elicitation_setting;
                if elicitation.slot_constraint == SLOT_CONSTRAINT_REQUIRED
                    && elicitation.prompt_specification.is_none()
                {
                    found.push(finding(
                        locale_id,
                        Some(&intent.intent_id),
                        Some(&slot.slot_id),
                        PRIORITY_HIGH,
                        unpromptable_slot_issue(&slot.slot_name, &intent.intent_name),
                        unpromptable_slot_fix(&slot.slot_name),
                    ));
                }
                if !intent.orders_slot(&slot.slot_id) {
                    found.push(finding(
                        locale_id,
                        Some(&intent.intent_id),
                        Some(&slot.slot_id),
                        PRIORITY_MEDIUM,
                        unordered_slot_issue(&slot.slot_name, &intent.intent_name),
                        unordered_slot_fix(&slot.slot_name, &intent.intent_name),
                    ));
                }
            }
        }
        found.truncate(BOT_ANALYZER_RECOMMENDATIONS_PER_ANALYSIS);
        found
    }
}

/// One recommendation, located at the locale that was analysed and at the intent and the slot
/// the issue was found in where it is about one. ONE place builds the modelled shape, so every
/// finding reports its location the same way.
fn finding(
    locale_id: &str,
    intent_id: Option<&str>,
    slot_id: Option<&str>,
    priority: &str,
    issue_description: String,
    proposed_fix: String,
) -> BotAnalyzerRecommendation {
    BotAnalyzerRecommendation {
        issue_location: IssueLocation {
            bot_locale: Some(locale_id.to_string()),
            intent_id: intent_id.map(str::to_string),
            slot_id: slot_id.map(str::to_string),
        },
        priority: priority.to_string(),
        issue_description,
        proposed_fix,
    }
}

/// The issue a locale defining no custom intent is reported with, and the fix for it. The
/// locale is the finding's own location, so neither sentence carries an identifier.
const NO_CUSTOM_INTENT_ISSUE: &str = "The bot locale defines no custom intent, so Amazon Lex \
                                      has nothing to recognize in it and every utterance falls \
                                      back.";
/// See [`NO_CUSTOM_INTENT_ISSUE`].
const NO_CUSTOM_INTENT_FIX: &str = "Add an intent for each request the bot is to handle, with \
                                    the sample utterances a user would say to make it.";

/// The issue a custom intent carrying no valid sample utterance is reported with: the intent's
/// name is the only variable part.
fn no_utterance_issue(intent_name: &str) -> String {
    format!(
        "Intent {intent_name} has no sample utterance, so Amazon Lex cannot recognize it from \
         what a user says."
    )
}

/// See [`no_utterance_issue`].
fn no_utterance_fix(intent_name: &str) -> String {
    format!("Add sample utterances to intent {intent_name} that a user would say to make it.")
}

/// The issue a required slot with no prompt is reported with: the slot's name and the name of
/// the intent holding it are the variable parts.
fn unpromptable_slot_issue(slot_name: &str, intent_name: &str) -> String {
    format!(
        "Slot {slot_name} of intent {intent_name} must be filled and carries no prompt, so \
         Amazon Lex has nothing to ask the user for it."
    )
}

/// See [`unpromptable_slot_issue`].
fn unpromptable_slot_fix(slot_name: &str) -> String {
    format!("Add a prompt to the value elicitation setting of slot {slot_name}.")
}

/// The issue a slot its intent does not order is reported with. It is the same condition a
/// build of the locale is refused for ([`unprioritised_slots_failure_reason`]), stated per
/// slot because the finding is located at that slot.
fn unordered_slot_issue(slot_name: &str, intent_name: &str) -> String {
    format!(
        "Slot {slot_name} has no priority in intent {intent_name}, so the order it is elicited \
         in is undefined."
    )
}

/// See [`unordered_slot_issue`].
fn unordered_slot_fix(slot_name: &str, intent_name: &str) -> String {
    format!("Give slot {slot_name} a priority in the slot priorities of intent {intent_name}.")
}

/// The issue an intent that neither closes nor fulfills is reported with.
fn silent_fulfillment_issue(intent_name: &str) -> String {
    format!(
        "Intent {intent_name} has neither a closing response nor a fulfillment code hook, so a \
         user who completes it is told nothing."
    )
}

/// See [`silent_fulfillment_issue`].
fn silent_fulfillment_fix(intent_name: &str) -> String {
    format!(
        "Add a closing response to intent {intent_name}, or a fulfillment code hook that \
         answers the user."
    )
}
