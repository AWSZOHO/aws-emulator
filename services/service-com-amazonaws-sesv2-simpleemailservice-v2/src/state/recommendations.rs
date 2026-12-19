// SPDX-License-Identifier: CC0-1.0

//! The recommendations the account's own records yield: how one is IDENTIFIED, what it
//! says, the change Amazon SES proposes for it, the history it carries, and the account
//! health the whole set adds up to.
//!
//! No operation creates a recommendation: Amazon SES raises one for a resource whose mail
//! configuration it finds wanting, so the set is DERIVED from the resource records on every
//! read ([`EmailIdentityRecord::derived_recommendations`]) rather than kept beside them.
//! What a caller may do to one — read it, read its history, record a decision on it — is
//! addressed by `RecommendationId`, "the only identifier these operations accept", so the id
//! is derived from the same pair that identifies the finding and every operation resolves it
//! the same way.
//!
//! Split out of the state module root so this one concern lives in its own file; every item
//! is re-exported from [`crate::state`], so a caller still reaches it as `crate::state::…`.

use super::*;

/// How many hexadecimal characters a derived `RecommendationId` carries.
///
/// The model bounds the id at 1 to 64 characters and binds no pattern, and Amazon SES hands
/// one back as an opaque token; 32 is the width of the other opaque hexadecimal identifier
/// this service renders (a tenant's `TenantId`) and is well inside the bound.
const RECOMMENDATION_ID_HEX_DIGITS: usize = 32;
/// `HealthVitalName$READINESS`: "covers your sending setup".
pub const HEALTH_VITAL_READINESS: &str = "READINESS";

/// `HealthVitalName$DELIVERY`: "covers whether messages reach recipients' mail servers".
pub const HEALTH_VITAL_DELIVERY: &str = "DELIVERY";

/// `HealthVitalName$ENGAGEMENT`: "covers how recipients respond to your messages".
pub const HEALTH_VITAL_ENGAGEMENT: &str = "ENGAGEMENT";

/// `HealthStatus$HEALTHY`: "there is nothing to fix".
pub const HEALTH_STATUS_HEALTHY: &str = "HEALTHY";

/// `HealthStatus$INFO`: "there are some opportunities to improve".
pub const HEALTH_STATUS_INFO: &str = "INFO";

/// `HealthStatus$WARNING`: "the account needs attention".
pub const HEALTH_STATUS_WARNING: &str = "WARNING";

/// `HealthStatus$INSUFFICIENT_DATA`: "Amazon SES has insufficient information to assess
/// health".
pub const HEALTH_STATUS_INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// `HealthStatusReason$NOT_APPLICABLE`: "no recommendation type applies to the account for
/// the vital".
pub const HEALTH_REASON_NOT_APPLICABLE: &str = "NOT_APPLICABLE";

/// `RecommendationStatus$ACCEPTED` / `$REJECTED` / `$MONITORING`, the statuses a recorded
/// decision puts a finding in.
pub const RECOMMENDATION_STATUS_REJECTED: &str = "REJECTED";

/// `RecommendationStatus$MONITORING`: "Amazon SES is checking whether the change resolves
/// the issue", which is where an ACCEPTED finding stands until its success condition is met.
pub const RECOMMENDATION_STATUS_MONITORING: &str = "MONITORING";

/// `RecommendationDecision$ACCEPTED`: "lets Amazon SES make the change that the
/// recommendation's action describes".
pub const RECOMMENDATION_DECISION_ACCEPTED: &str = "ACCEPTED";

/// `RecommendationDecision$REJECTED`: "declines the change".
pub const RECOMMENDATION_DECISION_REJECTED: &str = "REJECTED";

/// `RecommendationDecision$REVERTED`, which the member documents as reserved: "sending it
/// for an existing action returns `ConflictException`".
pub const RECOMMENDATION_DECISION_REVERTED: &str = "REVERTED";

/// `RecommendationActionStatus$PENDING`: the proposed change has not been executed.
pub const RECOMMENDATION_ACTION_STATUS_PENDING: &str = "PENDING";

/// `RecommendationActionStatus$SUCCESS`: "the action completed".
pub const RECOMMENDATION_ACTION_STATUS_SUCCESS: &str = "SUCCESS";

/// `RecommendationActionType$SES_MANAGED`: Amazon SES "returns `SES_MANAGED` for changes it
/// can make".
pub const RECOMMENDATION_ACTION_TYPE_SES_MANAGED: &str = "SES_MANAGED";

/// `RecommendationActionReversibility$NOT_REVERSIBLE`: the member documents that "undo
/// through `UpdateRecommendation` is unavailable", and nothing here undoes a change this
/// service applied, so a proposed change is reported as what it is.
pub const RECOMMENDATION_ACTION_NOT_REVERSIBLE: &str = "NOT_REVERSIBLE";

/// `RecommendationEventType$EVIDENCE`: "records what Amazon SES observed".
pub const RECOMMENDATION_EVENT_EVIDENCE: &str = "EVIDENCE";

/// `RecommendationEventType$ACTION`: "records a decision or a change".
pub const RECOMMENDATION_EVENT_ACTION: &str = "ACTION";

/// `RecommendationEventType$OUTCOME`: "records what Amazon SES observed after a change".
pub const RECOMMENDATION_EVENT_OUTCOME: &str = "OUTCOME";

/// `SortOrder$ASCENDING`, which a history reads in when the request asks for it: the events
/// of a recommendation are its history, and `ListRecommendationEvents` documents the default
/// as `DESCENDING`, "which lists the newest event first".
pub const SORT_ORDER_ASCENDING: &str = "ASCENDING";

/// `SortOrder$DESCENDING`.
pub const SORT_ORDER_DESCENDING: &str = "DESCENDING";

/// The `Recommendation$Title` of the DKIM finding: "a one-line summary of the
/// recommendation", within the 128 characters the member admits.
pub const DKIM_RECOMMENDATION_TITLE: &str = "Publish the DKIM records for this domain";

/// The `Recommendation$Title` of the SPF finding; see [`DKIM_RECOMMENDATION_TITLE`].
pub const SPF_RECOMMENDATION_TITLE: &str = "Set up a custom MAIL FROM domain for this domain";

/// The `RecommendationDetails$SuccessCondition` of the DKIM finding: "the condition that
/// must be met for Amazon SES to mark the recommendation `FIXED`", which for this finding is
/// the state the identity's own record reports once the search for those records succeeds.
pub const DKIM_SUCCESS_CONDITION: &str =
    "Amazon SES finds the DKIM records it published for this domain in the domain's DNS \
     configuration.";

/// The `RecommendationDetails$SuccessCondition` of the SPF finding; see
/// [`DKIM_SUCCESS_CONDITION`].
pub const SPF_SUCCESS_CONDITION: &str =
    "Amazon SES finds the MX record of the identity's custom MAIL FROM domain in that \
     domain's DNS configuration.";

/// The subdomain of the identity's own domain Amazon SES configures as its custom MAIL FROM
/// domain when the account accepts the SPF finding's proposed change.
///
/// Amazon SES documents that a custom MAIL FROM domain is "a subdomain of a domain you own",
/// and `mail` is the label its own documentation uses for one, so that is the label an
/// Amazon-SES-managed change takes. The subdomain is part of what the proposed change
/// DESCRIBES ([`recommendation_action`]), so a caller reads which domain it will configure
/// before it accepts.
pub const MANAGED_MAIL_FROM_LABEL: &str = "mail";

/// The decision a caller recorded on one recommendation.
#[derive(Debug, Clone)]
pub struct RecommendationDecisionRecord {
    /// The `RecommendationDecision` the caller recorded.
    pub decision: String,
    /// When `UpdateRecommendation` recorded it.
    pub decided_at: SystemTime,
}

/// One recommendation as this service derives it, before it is reported as any of the three
/// shapes that report one.
///
/// `raised_at` is when the shortcoming the finding reports was first there and `fixed_at`
/// when the configuration it asks for was in place, or `None` while it is not: that pair and
/// the caller's own `decision` decide both the status and the instant the finding was last
/// updated, so no two reports of one finding can disagree.
#[derive(Debug, Clone)]
pub struct DerivedRecommendation {
    /// `Recommendation$ResourceArn`: the resource the finding is about.
    pub resource_arn: String,
    /// `Recommendation$Type`: one `RecommendationType`.
    pub r#type: String,
    /// `Recommendation$Description`.
    pub description: String,
    /// When the finding was raised.
    pub raised_at: SystemTime,
    /// When the configuration the finding asks for was in place, while it is.
    pub fixed_at: Option<SystemTime>,
    /// The decision the account recorded on the finding, once it has recorded one.
    pub decision: Option<RecommendationDecisionRecord>,
    /// The domain an Amazon-SES-managed change would configure, for a finding whose fix is
    /// a change to Amazon SES's own configuration of the resource; `None` for one whose fix
    /// is a change the account makes in its DNS zone.
    pub action_target: Option<String>,
}

impl DerivedRecommendation {
    /// The `RecommendationId` of this finding.
    ///
    /// A finding is identified by the resource it is about and the type of finding it
    /// reports — a resource carries at most one finding of each type — so the id is derived
    /// from exactly that pair. Nothing stores it: it is the same value on every read for as
    /// long as the finding stands, and no two findings of the account can share one.
    pub fn id(&self) -> String {
        derived_recommendation_id(&self.resource_arn, &self.r#type)
    }

    /// `Recommendation$Status`: where the finding stands.
    ///
    /// The configuration the finding asked for being in place settles it whatever the
    /// account decided, because the shortcoming is gone. Short of that, a recorded decision
    /// is what the status reports: a declined change leaves the finding `REJECTED`, and an
    /// accepted one leaves it `MONITORING` — the change is applied within the call that
    /// records the acceptance, so what remains is Amazon SES "checking whether the change
    /// resolves the issue". A finding nobody has decided on is `OPEN`.
    pub fn status(&self) -> &'static str {
        if self.fixed_at.is_some() {
            return RECOMMENDATION_STATUS_FIXED;
        }
        match self.decision.as_ref().map(|record| record.decision.as_str()) {
            Some(RECOMMENDATION_DECISION_REJECTED) => RECOMMENDATION_STATUS_REJECTED,
            Some(RECOMMENDATION_DECISION_ACCEPTED) => RECOMMENDATION_STATUS_MONITORING,
            _ => RECOMMENDATION_STATUS_OPEN,
        }
    }

    /// `Recommendation$LastUpdatedTimestamp`: the latest instant anything about the finding
    /// changed — it cannot be earlier than the instant the finding was raised.
    pub fn last_updated_at(&self) -> SystemTime {
        let decided_at = self.decision.as_ref().map(|record| record.decided_at);
        [self.fixed_at, decided_at]
            .into_iter()
            .flatten()
            .fold(self.raised_at, |latest, at| latest.max(at))
    }

    /// The change Amazon SES proposes to fix the finding, where it proposes one.
    pub fn action(&self) -> Option<crate::ops::types::RecommendationAction> {
        let target = self.action_target.as_deref()?;
        Some(crate::ops::types::RecommendationAction {
            description: recommendation_action_description(&self.r#type, target),
            action_type: RECOMMENDATION_ACTION_TYPE_SES_MANAGED.to_string(),
            // "The execution status of the action … `SUCCESS` means the action
            // completed": the change is applied by the call that records the acceptance,
            // so it has completed exactly when an acceptance stands on the finding and
            // has not been executed at all otherwise.
            status: match self.decision.as_ref().map(|record| record.decision.as_str()) {
                Some(RECOMMENDATION_DECISION_ACCEPTED) => RECOMMENDATION_ACTION_STATUS_SUCCESS,
                _ => RECOMMENDATION_ACTION_STATUS_PENDING,
            }
            .to_string(),
            reversibility: Some(RECOMMENDATION_ACTION_NOT_REVERSIBLE.to_string()),
        })
    }

    /// The modelled `Recommendation` view of this finding, as `ListRecommendations` reports
    /// it.
    pub fn view(&self) -> crate::ops::types::Recommendation {
        crate::ops::types::Recommendation {
            resource_arn: Some(self.resource_arn.clone()),
            r#type: Some(self.r#type.clone()),
            description: Some(self.description.clone()),
            status: Some(self.status().to_string()),
            created_timestamp: Some(::aws_smithy_types::DateTime::from(self.raised_at)),
            last_updated_timestamp: Some(::aws_smithy_types::DateTime::from(
                self.last_updated_at(),
            )),
            impact: Some(RECOMMENDATION_IMPACT_HIGH.to_string()),
            recommendation_id: Some(self.id()),
            title: Some(recommendation_title(&self.r#type).to_string()),
            vital: Some(recommendation_vital(&self.r#type).to_string()),
        }
    }

    /// The modelled `RecommendationDetails` view of this finding, as `GetRecommendation`
    /// reports it: the same members the listing reports, plus what Amazon SES proposes to
    /// do about the finding and the condition that settles it.
    pub fn details(&self) -> crate::ops::types::RecommendationDetails {
        crate::ops::types::RecommendationDetails {
            recommendation_id: self.id(),
            title: Some(recommendation_title(&self.r#type).to_string()),
            resource_arn: Some(self.resource_arn.clone()),
            r#type: Some(self.r#type.clone()),
            description: Some(self.description.clone()),
            status: self.status().to_string(),
            impact: Some(RECOMMENDATION_IMPACT_HIGH.to_string()),
            vital: Some(recommendation_vital(&self.r#type).to_string()),
            success_condition: Some(recommendation_success_condition(&self.r#type).to_string()),
            created_timestamp: Some(::aws_smithy_types::DateTime::from(self.raised_at)),
            last_updated_timestamp: Some(::aws_smithy_types::DateTime::from(
                self.last_updated_at(),
            )),
            action: self.action(),
        }
    }

    /// The history of this finding, oldest first, as `ListRecommendationEvents` reports it.
    ///
    /// Every entry is something that HAPPENED to the finding and is derived from the record
    /// it happened to: Amazon SES observing the shortcoming when the finding was raised
    /// (`EVIDENCE`), the account recording a decision on it (`ACTION`), and Amazon SES
    /// finding the configuration in place afterwards (`OUTCOME`). A finding none of the
    /// later two happened to carries just the first.
    pub fn events(&self) -> Vec<crate::ops::types::RecommendationEvent> {
        let id = self.id();
        let mut happened: Vec<(SystemTime, &'static str, String)> = vec![(
            self.raised_at,
            RECOMMENDATION_EVENT_EVIDENCE,
            recommendation_evidence(&self.r#type),
        )];
        if let Some(decision) = self.decision.as_ref() {
            happened.push((
                decision.decided_at,
                RECOMMENDATION_EVENT_ACTION,
                recommendation_decision_event(&decision.decision),
            ));
        }
        if let Some(fixed_at) = self.fixed_at {
            happened.push((
                fixed_at.max(self.raised_at),
                RECOMMENDATION_EVENT_OUTCOME,
                recommendation_outcome(&self.r#type),
            ));
        }
        // Oldest first, and a kind of event that happened in the same instant as another
        // reads in the order the history unfolds them, which is the order they are listed
        // in above.
        happened.sort_by_key(|(at, _, _)| *at);
        happened
            .into_iter()
            .map(|(at, event_type, description)| self.event(&id, event_type, at, description))
            .collect()
    }

    /// One event of this finding's history.
    ///
    /// The `EventId` is derived from the finding and the kind of event, which identifies it:
    /// each kind happens at most once to one finding. It is stable for as long as the event
    /// stands and shared by no other event, exactly as the finding's own id is.
    fn event(
        &self,
        id: &str,
        event_type: &str,
        at: SystemTime,
        description: String,
    ) -> crate::ops::types::RecommendationEvent {
        crate::ops::types::RecommendationEvent {
            event_id: derived_hex(&[id, event_type]),
            r#type: event_type.to_string(),
            timestamp: ::aws_smithy_types::DateTime::from(at),
            description,
            // "Data about the event that depends on the recommendation type": the resource
            // the finding is about is what this service observed it on, which is the datum
            // every one of these events carries.
            metadata: Some(::std::collections::HashMap::from([(
                RECOMMENDATION_EVENT_RESOURCE.to_string(),
                vec![self.resource_arn.clone()],
            )])),
        }
    }
}

/// The `RecommendationEventMetadata` key naming the resource an event was observed on.
pub const RECOMMENDATION_EVENT_RESOURCE: &str = "ResourceArn";

/// How this service words `NotFoundException` for a recommendation id the account holds no
/// finding under.
///
/// One wording for every operation that takes a `RecommendationId` — the read, the history
/// and the decision — so a client sees the same sentence whichever call first tells it the
/// finding is not there. Worded as this service words every resource it does not hold
/// ([`contact_list_not_found`]): the kind of resource, the identifier the request supplied,
/// and nothing else.
pub fn recommendation_not_found(recommendation_id: &str) -> String {
    format!("Recommendation with id: {recommendation_id} doesn't exist.")
}

/// How this service words `NotFoundException` for a finding Amazon SES proposes no change
/// for, which is what `UpdateRecommendation` has nothing to record a decision about:
/// "`NotFoundException` indicates that the recommendation or action is unavailable".
pub fn recommendation_action_not_found(recommendation_id: &str) -> String {
    format!("Recommendation with id: {recommendation_id} has no action to decide on.")
}

/// How this service words `ConflictException` for a decision that "conflicts with the
/// recommendation's current state": another decision already stands on the finding, or the
/// finding is settled and there is nothing left to decide.
pub fn recommendation_decision_conflicts(recommendation_id: &str, status: &str) -> String {
    format!("Recommendation with id: {recommendation_id} is in status {status}.")
}

/// The `RecommendationId` of the finding of type `recommendation_type` about the resource
/// `resource_arn` names; see [`DerivedRecommendation::id`].
pub fn derived_recommendation_id(resource_arn: &str, recommendation_type: &str) -> String {
    derived_hex(&[resource_arn, recommendation_type])
}

/// [`RECOMMENDATION_ID_HEX_DIGITS`] lowercase hexadecimal characters derived from `parts`.
///
/// Unlike the identifiers this store MINTS ([`minted_hex`]), this one is derived from WHAT
/// it identifies and from nothing else: a derived finding is not stored, so its id has to be
/// the same value every read computes, and two findings differ exactly where the parts that
/// identify them do. The mixing is the tree's one derived-id mixer
/// ([`::service_common::stable_hex_id`]), so nothing is hand-rolled here and the id is the
/// same in every build as well as on every read.
///
/// Two mixings, because one carries 8 bytes and so renders 16 characters: the second is
/// domain-separated from the first by its extra part, so the halves of an id are not the
/// same 8 bytes twice.
fn derived_hex(parts: &[&str]) -> String {
    let mut wider: Vec<&str> = parts.to_vec();
    wider.push(RECOMMENDATION_ID_MIX_DOMAIN);
    let mut hex = format!(
        "{}{}",
        ::service_common::stable_hex_id(parts),
        ::service_common::stable_hex_id(&wider),
    );
    hex.truncate(RECOMMENDATION_ID_HEX_DIGITS);
    hex
}

/// What domain-separates the second mixing of [`derived_hex`] from the first.
const RECOMMENDATION_ID_MIX_DOMAIN: &str = "sesv2:recommendation";

/// The `Recommendation$Title` of a finding of type `recommendation_type`.
///
/// Only the two types this service derives a finding of carry a title of their own; the
/// others cannot be reported at all, so the type's own name is the one-line summary of a
/// finding this service never raises.
pub fn recommendation_title(recommendation_type: &str) -> &str {
    match recommendation_type {
        RECOMMENDATION_TYPE_DKIM => DKIM_RECOMMENDATION_TITLE,
        RECOMMENDATION_TYPE_SPF => SPF_RECOMMENDATION_TITLE,
        other => other,
    }
}

/// The `RecommendationDetails$SuccessCondition` of a finding of type
/// `recommendation_type`; see [`recommendation_title`] for the other types.
pub fn recommendation_success_condition(recommendation_type: &str) -> &str {
    match recommendation_type {
        RECOMMENDATION_TYPE_DKIM => DKIM_SUCCESS_CONDITION,
        RECOMMENDATION_TYPE_SPF => SPF_SUCCESS_CONDITION,
        other => other,
    }
}

/// The `HealthVitalName` a finding of type `recommendation_type` concerns.
///
/// `HealthVital` states what each vital covers: `READINESS` "covers your sending setup",
/// `DELIVERY` "covers whether messages reach recipients' mail servers" and `ENGAGEMENT`
/// "covers how recipients respond to your messages". Every `RecommendationType` the model
/// binds is placed by that: the mail-authentication mechanisms a sender SETS UP are
/// readiness, what stops a message reaching a mail server is delivery, and what a recipient
/// does with a delivered message is engagement.
pub fn recommendation_vital(recommendation_type: &str) -> &'static str {
    match recommendation_type {
        // The authentication a sender publishes for its domain, which is its setup.
        "DKIM" | "SPF" | "DMARC" | "BIMI" => HEALTH_VITAL_READINESS,
        // A message a receiving mail server refused, and a listing that makes it refuse
        // one.
        "BOUNCE" | "IP_LISTING" => HEALTH_VITAL_DELIVERY,
        // What the recipients of delivered mail did with it, reported by them or by a third
        // party watching them.
        "COMPLAINT" | "FEEDBACK_3P" => HEALTH_VITAL_ENGAGEMENT,
        // A type the model adds without this service placing it: the account's setup is
        // what this service's own records say something about, so an unplaced type is
        // reported against it rather than against an aspect nothing here observes.
        _ => HEALTH_VITAL_READINESS,
    }
}

/// What `RecommendationAction$Description` says about the change Amazon SES proposes for a
/// finding of type `recommendation_type` on the resource whose `target` the change would
/// configure.
fn recommendation_action_description(recommendation_type: &str, target: &str) -> String {
    match recommendation_type {
        RECOMMENDATION_TYPE_SPF => format!(
            "Amazon SES configures {target} as the custom MAIL FROM domain of this identity. \
             Publish the MX record that Amazon SES asks for at {target} so that its SPF record \
             authorizes Amazon SES to send for it."
        ),
        // Every other finding this service derives is fixed in the account's own DNS zone,
        // so Amazon SES proposes no change for it and this is never reached for one.
        other => other.to_string(),
    }
}

/// What a finding of type `recommendation_type` reports Amazon SES as having OBSERVED, which
/// is the evidence its history opens with.
fn recommendation_evidence(recommendation_type: &str) -> String {
    match recommendation_type {
        RECOMMENDATION_TYPE_DKIM => {
            "Amazon SES did not find the DKIM records it published for this domain in the \
             domain's DNS configuration."
                .to_string()
        }
        RECOMMENDATION_TYPE_SPF => {
            "Amazon SES did not find a custom MAIL FROM domain whose MX record authorizes it to \
             send for this domain."
                .to_string()
        }
        other => other.to_string(),
    }
}

/// What a finding of type `recommendation_type` reports Amazon SES as having observed AFTER
/// the configuration it asked for was in place, which is the outcome its history closes with.
fn recommendation_outcome(recommendation_type: &str) -> String {
    match recommendation_type {
        RECOMMENDATION_TYPE_DKIM => {
            "Amazon SES found the DKIM records for this domain, so messages signed for it can be \
             verified."
                .to_string()
        }
        RECOMMENDATION_TYPE_SPF => {
            "Amazon SES found the MX record of this identity's custom MAIL FROM domain.".to_string()
        }
        other => other.to_string(),
    }
}

/// What the `ACTION` event of a finding's history says about the decision `decision`.
fn recommendation_decision_event(decision: &str) -> String {
    match decision {
        RECOMMENDATION_DECISION_ACCEPTED => {
            "You accepted the change that Amazon SES proposed, and Amazon SES applied it."
                .to_string()
        }
        RECOMMENDATION_DECISION_REJECTED => {
            "You declined the change that Amazon SES proposed.".to_string()
        }
        other => other.to_string(),
    }
}

/// The assessment of one `HealthVital` of the account.
#[derive(Debug, Clone)]
pub struct VitalAssessment {
    /// `HealthVital$VitalName`.
    pub name: &'static str,
    /// The findings of this vital that are still asking for something, which are the
    /// problems that lower it.
    pub issues: Vec<crate::ops::types::HealthIssue>,
    /// Whether Amazon SES has anything to assess for the vital at all: a vital no
    /// recommendation type applies to the account for is reported as
    /// `INSUFFICIENT_DATA`, with that as the reason, and carries no score.
    pub assessed: bool,
}

/// The largest score a vital, and the account, can hold: `GetHealth$Score` is "the health
/// score, out of 100 … the sum of the vitals' scores, and the vitals' `MaxScore` values add
/// up to 100 when fully scored", so the whole 100 is apportioned over the vitals Amazon SES
/// has something to assess, and a vital that is the only assessed one holds all of it.
pub const MAX_HEALTH_SCORE: i32 = 100;

/// How many points one problem deducts from its vital's score, by the impact of the findings
/// that make it up.
///
/// Amazon SES publishes no table of deductions, so the weights are CHOSEN: what they fix is
/// that `MaxScore` minus `Score` is "the total points deducted by its issues" and that a
/// heavier problem costs more than a lighter one, ordered as `RecommendationImpact` orders
/// its values. The deduction is counted once per PROBLEM, which is what `HealthIssue`
/// reports one of.
pub fn health_points_for_impact(impact: &str) -> i32 {
    match impact {
        "CRITICAL" => 50,
        "HIGH" => 25,
        "MEDIUM" => 10,
        "LOW" => 5,
        _ => 0,
    }
}

/// The largest number of recommendation ids one problem reports: "up to 100 IDs of the
/// recommendations that address this problem, one for each affected resource", which the
/// model also binds as the length of `HealthIssue$RecommendationIds`.
pub const MAX_ISSUE_RECOMMENDATION_IDS: usize = 100;

impl VitalAssessment {
    /// The `MaxScore` this vital holds, for an account with `assessed` assessed vitals: the
    /// whole of [`MAX_HEALTH_SCORE`] shared equally between them.
    fn max_score(&self, assessed: usize) -> i32 {
        match assessed {
            0 => 0,
            assessed => MAX_HEALTH_SCORE / i32::try_from(assessed).unwrap_or(1),
        }
    }

    /// The points this vital's problems deduct, never more than the vital can hold.
    fn deducted(&self, assessed: usize) -> i32 {
        let deducted: i32 = self.issues.iter().map(|issue| issue.points).sum();
        deducted.clamp(0, self.max_score(assessed))
    }

    /// `HealthVital$Status`: `HEALTHY` while there is nothing to fix, `WARNING` while a
    /// problem of the heavier impacts stands — the account "needs attention" — and `INFO`
    /// while the problems that stand are only "opportunities to improve".
    fn status(&self) -> &'static str {
        if !self.assessed {
            return HEALTH_STATUS_INSUFFICIENT_DATA;
        }
        if self.issues.is_empty() {
            return HEALTH_STATUS_HEALTHY;
        }
        match self
            .issues
            .iter()
            .any(|issue| issue.points >= health_points_for_impact(RECOMMENDATION_IMPACT_HIGH))
        {
            true => HEALTH_STATUS_WARNING,
            false => HEALTH_STATUS_INFO,
        }
    }

    /// The modelled `HealthVital` view of this assessment, for an account with `assessed`
    /// assessed vitals.
    pub fn view(&self, assessed: usize) -> crate::ops::types::HealthVital {
        let max_score = self.max_score(assessed);
        crate::ops::types::HealthVital {
            vital_name: self.name.to_string(),
            status: self.status().to_string(),
            // "When present, explains why the vital has the status `INSUFFICIENT_DATA`":
            // nothing this service records says anything about the vital, which is the
            // reason the enum names for it.
            reason: (!self.assessed).then(|| HEALTH_REASON_NOT_APPLICABLE.to_string()),
            // "Absent when `Status` is `INSUFFICIENT_DATA`": a vital with nothing to
            // assess carries neither score.
            score: self.assessed.then(|| max_score - self.deducted(assessed)),
            max_score: self.assessed.then_some(max_score),
            issues: self.issues.clone(),
        }
    }
}

/// The account's health as its own findings add up to it, at `now`.
///
/// Every finding this service derives is of the resource setup the `READINESS` vital covers,
/// and nothing here observes a bounce, a complaint, a third party's feedback or a blocklist
/// listing — so those are the vitals "no recommendation type applies to the account for",
/// which is exactly the reason `HealthStatusReason$NOT_APPLICABLE` names. The problems of an
/// assessed vital are its findings that are still asking for something, grouped by the
/// shortcoming they report: one `HealthIssue` per type, naming the findings of every
/// resource it affects.
pub fn account_health(findings: &[DerivedRecommendation], assessable: bool) -> Vec<VitalAssessment> {
    [
        HEALTH_VITAL_READINESS,
        HEALTH_VITAL_DELIVERY,
        HEALTH_VITAL_ENGAGEMENT,
    ]
    .into_iter()
    .map(|name| {
        let mut by_problem: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for finding in findings {
            if recommendation_vital(&finding.r#type) != name {
                continue;
            }
            // A finding whose configuration is in place asks for nothing, so it lowers
            // nothing: "the issues that lower the vital, one entry for each problem".
            if finding.status() == RECOMMENDATION_STATUS_FIXED {
                continue;
            }
            by_problem
                .entry(recommendation_title(&finding.r#type))
                .or_default()
                .push(finding.id());
        }
        VitalAssessment {
            name,
            issues: by_problem
                .into_iter()
                .map(|(title, mut ids)| {
                    ids.truncate(MAX_ISSUE_RECOMMENDATION_IDS);
                    crate::ops::types::HealthIssue {
                        title: title.to_string(),
                        points: health_points_for_impact(RECOMMENDATION_IMPACT_HIGH),
                        recommendation_ids: ids,
                    }
                })
                .collect(),
            // Only the vital this service's own records say something about is assessed,
            // and only for an account that holds a resource those records are kept for.
            assessed: name == HEALTH_VITAL_READINESS && assessable,
        }
    })
    .collect()
}
