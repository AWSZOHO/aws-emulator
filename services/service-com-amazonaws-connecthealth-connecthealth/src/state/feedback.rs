// SPDX-License-Identifier: CC0-1.0

//! The feedback a `SubmitFeedback` records against one artifact this service generated.
//!
//! The operation answers an EMPTY body (`SubmitFeedbackResponse` declares no members) with
//! HTTP 202, and this model carries no operation that reads feedback back — so what the
//! call establishes is a RECORD, held under the `Domain` the feedback was submitted in and
//! gone with it. It is kept rather than dropped because an accepted submission that stored
//! nothing would make the 202 an empty success: the record is what the acceptance means.
//!
//! Two things are decided here beside the record itself:
//!
//! * WHAT the feedback is about. `artifactSourceId` names an artifact this service
//!   generated — "For a clinical document, this is the session ID. For a set of medical
//!   codes, this is the medical coding job ID"
//!   (`smithy_query(query="operation",operation="SubmitFeedback",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`)
//!   — and those artifacts are held UNDER the domain they were generated in, so an id is
//!   resolved inside the domain the submission names ([`FeedbackArtifactSource`]).
//! * WHETHER a repeat is a retry. `clientToken` is `@idempotencyToken`, which the operation
//!   documents as making a request that "matches a previous request" a no-op — so the
//!   recorded PARAMETERS are what tell a retry of one submission from a second, different
//!   submission carrying the same token ([`FeedbackSubmission`]).

use std::time::SystemTime;

use super::ComAmazonawsConnecthealthConnecthealthState;

/// The most feedback submissions ONE `Domain` holds.
///
/// The EMULATOR's bound on this store's growth rather than a published quota:
/// `SubmitFeedback` is the one write that adds a submission, and a caller looping it would
/// otherwise grow the shared store without limit. Past this count a submission is refused
/// with the `ValidationException` the operation models, naming the count it enforced.
pub const MAX_FEEDBACK_PER_DOMAIN: usize = 100;

/// One recorded feedback submission: the artifact it is about, who it concerns and what the
/// caller said, exactly as the request stated it.
#[derive(Debug, Clone)]
pub struct Feedback {
    /// The id this service minted for the submission, which is the key it is held under.
    pub feedback_id: String,
    pub domain_id: String,
    /// The artifact the feedback is about — `artifactSourceId`, which the model declares as
    /// the id of the source the artifact came from.
    pub artifact_source_id: String,
    /// The subscription the feedback was submitted under, when the request named one.
    pub subscription_id: Option<String>,
    /// The modelled `FeedbackArtifactType` the request named (`CLINICAL_DOC` or
    /// `MEDICAL_CODES`).
    pub artifact_type: String,
    pub signed_artifact_s3_uri: String,
    pub generated_artifact_s3_uri: Option<String>,
    /// The caller's comments. `@sensitive`, and reported by no operation of this model.
    pub comments: Option<String>,
    /// The `clientToken` the submission carried, which is what tells a RETRY of one
    /// submission from a second submission about the same artifact.
    pub client_token: Option<String>,
    pub submitted_at: SystemTime,
}

impl Feedback {
    /// The parameters of this record, for comparison with a request presenting the same
    /// `clientToken`.
    #[must_use]
    pub fn submission(&self) -> FeedbackSubmission<'_> {
        FeedbackSubmission {
            artifact_source_id: &self.artifact_source_id,
            subscription_id: self.subscription_id.as_deref(),
            artifact_type: &self.artifact_type,
            signed_artifact_s3_uri: &self.signed_artifact_s3_uri,
            generated_artifact_s3_uri: self.generated_artifact_s3_uri.as_deref(),
            comments: self.comments.as_deref(),
        }
    }
}

/// WHAT one submission submits: every parameter of a `SubmitFeedback` request that becomes
/// part of the record, with the domain it is scoped by and the token identifying the request
/// left out.
///
/// Two submissions are the SAME submission exactly when these agree. A repeat presenting a
/// token this domain already holds a submission under is therefore a retry of that
/// submission only when it submits the same thing; one that changes any of these is a
/// different submission, which an idempotency token cannot stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackSubmission<'a> {
    pub artifact_source_id: &'a str,
    pub subscription_id: Option<&'a str>,
    pub artifact_type: &'a str,
    pub signed_artifact_s3_uri: &'a str,
    pub generated_artifact_s3_uri: Option<&'a str>,
    pub comments: Option<&'a str>,
}

/// The KIND of artifact one `FeedbackArtifactType` names, which is the kind of record an
/// `artifactSourceId` has to resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackArtifactSource {
    /// `MEDICAL_CODES`: "the set of medical codes generated by a medical coding job", so the
    /// id is a medical coding job's.
    MedicalCodingJob,
    /// `CLINICAL_DOC`: "the clinical document generated for an ambient documentation
    /// session", so the id is a listening session's.
    ListeningSession,
}

impl FeedbackArtifactSource {
    /// The artifact source `artifact_type` names, or `None` for a value this service knows
    /// no artifact of — which the request boundary already refuses for every value the
    /// model declares today, so it is a value the model grew rather than one a client sent.
    #[must_use]
    pub fn of(artifact_type: &str) -> Option<Self> {
        match artifact_type {
            "MEDICAL_CODES" => Some(Self::MedicalCodingJob),
            "CLINICAL_DOC" => Some(Self::ListeningSession),
            _ => None,
        }
    }
}

impl ComAmazonawsConnecthealthConnecthealthState {
    /// Whether the artifact `artifact_source_id` names is one THIS domain holds, for the
    /// kind of artifact `source` is.
    ///
    /// The same scoped chain each artifact's own reader resolves it through
    /// ([`Self::medical_coding_job`], [`Self::live_scribe_session`]), so an id a submission
    /// names resolves exactly where a read of that artifact resolves — and an artifact
    /// generated in one domain is not reachable through another. A session is looked for
    /// under the subscription the request named when it named one, and otherwise under
    /// every live subscription of the domain, because the model leaves `subscriptionId`
    /// optional while a session is always held under one.
    #[must_use]
    pub fn holds_feedback_artifact(
        &self,
        region: &str,
        domain_id: &str,
        source: FeedbackArtifactSource,
        subscription_id: Option<&str>,
        artifact_source_id: &str,
    ) -> bool {
        match source {
            FeedbackArtifactSource::MedicalCodingJob => self
                .medical_coding_job(region, domain_id, artifact_source_id)
                .is_some(),
            FeedbackArtifactSource::ListeningSession => match subscription_id {
                Some(subscription_id) => self
                    .live_scribe_session(region, domain_id, subscription_id, artifact_source_id)
                    .is_some(),
                None => self
                    .live_domain(region, domain_id)
                    .is_some_and(|domain| {
                        domain
                            .subscriptions
                            .values()
                            .filter(|subscription| subscription.is_live())
                            .any(|subscription| {
                                subscription.scribe_sessions.contains_key(artifact_source_id)
                            })
                    }),
            },
        }
    }
}
