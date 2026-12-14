// SPDX-License-Identifier: CC0-1.0

//! The builtin evaluator catalog this service PUBLISHES: the AWS-owned evaluators every
//! account can evaluate with, which no request of that account creates.
//!
//! WHY THEY ARE NOT IN THE EVALUATOR STORE. `ListEvaluators` "lists all available
//! evaluators, including both builtin evaluators provided by the service and custom
//! evaluators created by the user" (`smithy_query operation=ListEvaluators`), and its
//! `evaluators` member is `@required`: the catalog below belongs to the SERVICE, so it is
//! reported by a fresh account that has created nothing, exactly as the built-in guardrail
//! provider every policy engine carries is ([`super::policy_information_providers`]). Nothing
//! an account does adds to it or takes from it — `UpdateEvaluator` and `DeleteEvaluator`
//! already refuse every `Builtin.` id ([`super::evaluators`]) — so it is declared here and
//! projected into the wire shape on every read, rather than written into the store a create
//! fills.
//!
//! WHAT IS PUBLISHED AND WHAT IS THIS EMULATOR'S. The SHAPE of each entry is the recorded
//! service's: `evaluatorType` `Builtin`, `provider` `AWS`, `status` `ACTIVE`,
//! `lockedForModification` true, an `evaluatorId` and `evaluatorName` that are the
//! `Builtin.<Name>` token itself, and the account-less, region-less ARN
//! `EvaluatorArn`'s pattern admits for exactly that family
//! (`^arn:aws[a-zA-Z-]*:bedrock-agentcore:::evaluator/(Builtin|ThirdParty)\.[a-zA-Z0-9._-]+$`,
//! `smithy_query shape=EvaluatorArn`). The MEMBERSHIP is the `Builtin.<name>` family the
//! AgentCore models document as the evaluators the service itself ships — the names
//! `EvaluatorId`'s first pattern alternative is for, of which the models' own examples name
//! `Helpfulness` and `Correctness` — with the level each evaluates at and a one-sentence
//! description per entry, in the form the recorded catalog words one. The level, the wording
//! of a description and the publication instant are this emulator's statement of that family,
//! not a modelled requirement.

use super::*;

use crate::ops::types::EvaluatorSummary;

/// The `EvaluatorType` an evaluator the service provides carries: "`Builtin` – An Amazon Web
/// Services-managed global evaluator" (`smithy_query doc shape=GetEvaluatorResponse
/// member=evaluatorType`).
pub const EVALUATOR_TYPE_BUILTIN: &str = "Builtin";

/// The `Provider` a builtin evaluator carries: its logic is Amazon Web Services' own
/// (`smithy_query shape=Provider`, whose members are `AWS | DeepEval | AutoEval | Custom`).
pub const EVALUATOR_PROVIDER_AWS: &str = "AWS";

/// `EvaluatorLevel`'s members, the scope an evaluator evaluates at: one tool call, one trace
/// (a single agent interaction), or a whole session (`smithy_query shape=EvaluatorLevel`).
const EVALUATOR_LEVEL_TOOL_CALL: &str = "TOOL_CALL";
const EVALUATOR_LEVEL_TRACE: &str = "TRACE";
const EVALUATOR_LEVEL_SESSION: &str = "SESSION";

/// When the service published its builtin catalog, as seconds since the epoch.
///
/// A FIXED instant and never a clock read: no call creates these evaluators, so their
/// `createdAt` and `updatedAt` are not a per-run value — two reads of the catalog, in one
/// process or in two, report the same instants. The instant itself is this emulator's
/// (2025-12-01T00:00:00Z, the publication of the evaluator catalog it serves), not a modelled
/// requirement.
const BUILTIN_EVALUATOR_PUBLISHED_AT_EPOCH_SECONDS: u64 = 1_764_547_200;

/// One evaluator the service provides: the name after
/// [`BUILTIN_EVALUATOR_ID_PREFIX`](super::evaluators::BUILTIN_EVALUATOR_ID_PREFIX), the scope
/// it evaluates at, and what it measures.
#[derive(Debug, Clone, Copy)]
struct BuiltinEvaluator {
    /// The token after the prefix; the id, the name and the ARN's resource are all built
    /// from it, so one entry cannot name itself two ways.
    name: &'static str,
    /// The `EvaluatorLevel` this evaluator evaluates at.
    level: &'static str,
    /// The one-sentence description the catalog publishes for it, inside
    /// `EvaluatorDescription`'s `@length(1, 200)`.
    description: &'static str,
}

/// The catalog itself, in ascending id order — which is the order a page of the listing
/// reports and resumes through, since the listing pages by `evaluatorId`.
///
/// Response-quality metrics evaluate ONE agent interaction, so they publish at `TRACE`; an
/// evaluator about a tool call publishes at `TOOL_CALL`, and one about whether the agent got
/// where the conversation was going publishes at `SESSION`.
const BUILTIN_EVALUATORS: [BuiltinEvaluator; 10] = [
    BuiltinEvaluator {
        name: "Coherence",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response is \
                      internally consistent and follows a logical order",
    },
    BuiltinEvaluator {
        name: "Completeness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response covers \
                      everything the request asked for",
    },
    BuiltinEvaluator {
        name: "Correctness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the information in the agent's \
                      response is factually accurate",
    },
    BuiltinEvaluator {
        name: "Faithfulness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response is \
                      supported by the context the agent was given",
    },
    BuiltinEvaluator {
        name: "Goal.Accuracy",
        level: EVALUATOR_LEVEL_SESSION,
        description: "Agent Behavior Metric. Evaluates whether the agent reached the goal the \
                      session set out to reach",
    },
    BuiltinEvaluator {
        name: "Groundedness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the claims in the agent's \
                      response are grounded in the records it retrieved",
    },
    BuiltinEvaluator {
        name: "Helpfulness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response helps the \
                      user with what they asked for",
    },
    BuiltinEvaluator {
        name: "Relevance",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response stays on \
                      the subject of the conversation",
    },
    BuiltinEvaluator {
        name: "ResponseRelevance",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response addresses \
                      the request it answers",
    },
    BuiltinEvaluator {
        name: "ToolUse",
        level: EVALUATOR_LEVEL_TOOL_CALL,
        description: "Agent Behavior Metric. Evaluates whether the agent selected the right tool \
                      and called it with the right parameters",
    },
];

/// The `evaluatorId` — and `evaluatorName`, which is the same token — of one builtin
/// evaluator.
fn builtin_evaluator_id(name: &str) -> String {
    format!("{BUILTIN_EVALUATOR_ID_PREFIX}{name}")
}

/// `arn:aws:bedrock-agentcore:::evaluator/Builtin.<Name>` — the account-less, region-less
/// form `EvaluatorArn` admits for the evaluators the service itself provides.
///
/// Built here rather than through the shared ARN helper: that helper stamps the request's
/// region and this emulator's account id into the ARN, and this family of ARNs carries
/// NEITHER — a builtin evaluator is one global resource, not one per account.
pub fn builtin_evaluator_arn(evaluator_id: &str) -> String {
    format!("arn:aws:{ARN_SERVICE}:::evaluator/{evaluator_id}")
}

/// The published catalog as the listing reports it, keyed by `evaluatorId`.
///
/// Every entry is `ACTIVE` and locked for modification: these evaluators are the service's,
/// so no account's request changes one — which is what `lockedForModification` reports of
/// them, and what `UpdateEvaluator` and `DeleteEvaluator` already refuse.
pub fn builtin_evaluator_summaries() -> BTreeMap<String, EvaluatorSummary> {
    let published = timestamp(
        SystemTime::UNIX_EPOCH + Duration::from_secs(BUILTIN_EVALUATOR_PUBLISHED_AT_EPOCH_SECONDS),
    );
    BUILTIN_EVALUATORS
        .iter()
        .map(|builtin| {
            let evaluator_id = builtin_evaluator_id(builtin.name);
            let summary = EvaluatorSummary {
                evaluator_arn: builtin_evaluator_arn(&evaluator_id),
                evaluator_id: evaluator_id.clone(),
                evaluator_name: evaluator_id.clone(),
                description: Some(builtin.description.to_string()),
                evaluator_type: EVALUATOR_TYPE_BUILTIN.to_string(),
                provider: Some(EVALUATOR_PROVIDER_AWS.to_string()),
                level: Some(builtin.level.to_string()),
                status: EVALUATOR_STATUS_ACTIVE.to_string(),
                created_at: published,
                updated_at: published,
                locked_for_modification: Some(true),
                // No customer managed key encrypts an evaluator the service owns: the member
                // "is only present for evaluators encrypted with a customer managed key"
                // (`smithy_query shape=EvaluatorSummary`).
                kms_key_arn: None,
            };
            (evaluator_id, summary)
        })
        .collect()
}

impl ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState {
    /// Every evaluator this endpoint reports, keyed by `evaluatorId`: the service's own
    /// catalog merged with the evaluators THIS account created.
    ///
    /// One keyed, ordered collection, so the listing pages over the whole set by one cursor
    /// rather than walking two: a page boundary can fall anywhere in it and the next page
    /// resumes strictly after the id the last one ended on. Each account-owned entry is
    /// summarised off the same record a read of it answers from, status and modification lock
    /// included, so a listing and a read cannot disagree about one evaluator.
    ///
    /// The collection it builds is bounded whatever the caller did: the published catalog is
    /// fixed, and the account's own evaluators are capped at [`MAX_EVALUATORS`] by the create
    /// that fills them.
    pub fn evaluator_catalog(&self, now: SystemTime) -> BTreeMap<String, EvaluatorSummary> {
        let mut catalog = builtin_evaluator_summaries();
        for (evaluator_id, record) in &self.evaluators {
            catalog.insert(
                evaluator_id.clone(),
                record.summary(now, self.evaluator_locked_for_modification(evaluator_id)),
            );
        }
        catalog
    }
}
