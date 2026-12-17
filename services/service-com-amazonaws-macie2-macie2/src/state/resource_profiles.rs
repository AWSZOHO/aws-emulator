// SPDX-License-Identifier: CC0-1.0

//! The resource-profile plane of this service's state: what Macie reports
//! about ONE S3 bucket it has analysed — the sensitive data discovery
//! statistics for the bucket, the sensitivity score that follows from them,
//! and the score a request assigned the bucket by hand.
//!
//! `GetResourceProfile` projects a profile, `ListResourceProfileArtifacts`
//! reports the objects behind it one by one, and `UpdateResourceProfile` writes
//! the one part of it a caller owns, the manually assigned score.
//!
//! Only that manual score is STORED. The statistics are DERIVED at read time
//! from the analysis results Macie already holds for the bucket — its
//! classification findings — because they are the same fact read two ways:
//! `ResourceStatistics` documents them as "the results of automated sensitive
//! data discovery activities that Macie has performed for the bucket", and a
//! classification finding IS one such result, carrying the object analysed,
//! the bytes of it that were, the occurrences of sensitive data found in it and
//! whether Macie could analyse it at all. Deriving them means a profile can
//! never disagree with the findings a client reads beside it, and that nothing
//! a read reports is invented. A read writes nothing: the same request repeated
//! reports the same profile.
//!
//! A bucket therefore HAS a profile exactly when Macie holds something about it
//! in the region — a finding naming it, or a score written for it — and no
//! profile at all otherwise, which is the resource a call answers
//! `ResourceNotFoundException` for.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{Detection, Finding, ResourceProfileArtifact, ResourceStatistics};

use super::findings::{finding_property, PropertyValue};
use super::ComAmazonawsMacie2Macie2State;

/// The ARN vendor field of an Amazon S3 resource, which the ARN of the bucket
/// a resource-profile request addresses carries.
const S3_ARN_VENDOR: &str = "s3";

/// The only score a request may assign a bucket by hand:
/// `UpdateResourceProfileRequest$sensitivityScoreOverride` documents "Valid
/// values are: 100, assign the maximum score and apply the Sensitive label to
/// the bucket; and, null (empty), assign a score that Amazon Macie calculates
/// automatically after you submit the request." It is also the top of the
/// documented score range, "100 (sensitive)".
pub const MANUAL_SENSITIVITY_SCORE: i32 = 100;

/// The score of a bucket Macie was stopped on every object of:
/// `GetResourceProfileResponse$sensitivityScore` documents the range as "from
/// -1 (classification error) to 100 (sensitive)", and that lower bound IS the
/// classification error.
pub const CLASSIFICATION_ERROR_SCORE: i32 = -1;

/// The `ClassificationResultStatus$code` of an object Macie could not analyse:
/// its doc states "SKIPPED - Macie wasn't able to analyze the S3 object that
/// the finding applies to." The other two codes that member declares (COMPLETE
/// and PARTIAL) each report an object Macie DID analyse, in whole or in part,
/// so this is the one code that takes an object out of the analysed count.
pub const CLASSIFICATION_SKIPPED_CODE: &str = "SKIPPED";

/// The `ClassificationResultStatus$code` of an object Macie analysed in full:
/// its doc states "COMPLETE - Amazon Macie successfully completed its analysis
/// of the S3 object that the finding applies to." An analysis result that
/// records no code at all reports neither a subset analysed (PARTIAL) nor an
/// object Macie was stopped on (SKIPPED), so this is the status such a result
/// carries where one is required.
pub const CLASSIFICATION_COMPLETE_CODE: &str = "COMPLETE";

/// The `ClassificationDetails$originType` of a result automated sensitive data
/// discovery produced, as that member's doc spells it: "Possible values are:
/// SENSITIVE_DATA_DISCOVERY_JOB, for a classification job; and,
/// AUTOMATED_SENSITIVE_DATA_DISCOVERY". An artifact reports an object Macie
/// "selected for analysis while performing automated sensitive data discovery",
/// so only a result of this origin names one.
pub const AUTOMATED_DISCOVERY_ORIGIN: &str = "AUTOMATED_SENSITIVE_DATA_DISCOVERY";

/// The most objects one `ListResourceProfileArtifacts` response reports:
/// `ListResourceProfileArtifactsResponse$artifacts` documents "An array of
/// objects, one for each of 1-100 S3 objects that Amazon Macie selected for
/// analysis."
pub const MAX_RESOURCE_PROFILE_ARTIFACTS: usize = 100;

/// The most types of sensitive data one `ListResourceProfileDetections`
/// response reports: the top of the range its `maxResults` declares
/// (`smithy_query(query="operation",operation="ListResourceProfileDetections")`
/// reports `range 1..25` for the member documented as "The maximum number of
/// items to include in each page of a paginated response"), so it is both the
/// largest page that read can be asked for and the page a request naming no
/// size takes.
pub const MAX_RESOURCE_PROFILE_DETECTION_PAGE_SIZE: usize = 25;

/// The `DataIdentifierType` of a detection a CUSTOM data identifier produced,
/// as that enum spells it: "Possible values are: CUSTOM, for a custom data
/// identifier; and, MANAGED, for a managed data identifier."
pub const DATA_IDENTIFIER_TYPE_CUSTOM: &str = "CUSTOM";

/// The `DataIdentifierType` of a detection a MANAGED data identifier produced —
/// the other value of that sentence.
pub const DATA_IDENTIFIER_TYPE_MANAGED: &str = "MANAGED";

/// What separates the two parts of the cursor a page of a bucket's detections
/// resumes after ([`ProfileDetection::page_cursor`]): the type of the data
/// identifier that detected the data, and the identifier itself. Neither type
/// is a prefix of the other, so comparing two cursors as text compares them by
/// type and then by identifier — exactly the order the detections are reported
/// in.
const DETECTION_CURSOR_SEPARATOR: char = '/';

/// Where an object Macie found sensitive data in sits in the order a read
/// reports a bucket's selection in: `artifacts` documents that Macie "populates
/// the array based on the value for the ResourceProfileArtifact.sensitive field
/// for an object: true (sensitive), followed by false (not sensitive)".
const SENSITIVE_SELECTION_RANK: u8 = 0;

/// Where an object Macie analysed and found no sensitive data in sits in it —
/// the "false (not sensitive)" of that sentence.
const ANALYSED_SELECTION_RANK: u8 = 1;

/// Where an object Macie was stopped on sits in it: "Macie then populates any
/// remaining items in the array with information about objects where the value
/// for the ResourceProfileArtifact.classificationResultStatus field is
/// SKIPPED."
const SKIPPED_SELECTION_RANK: u8 = 2;

/// What separates the two parts of the cursor a page of the selection resumes
/// after ([`SelectedObject::page_cursor`]): a single digit rank and the object's
/// key. A digit sorts before every character an S3 object key may carry, so
/// comparing two cursors as text compares them by rank and then by key, which is
/// exactly the order the selection is reported in.
const SELECTION_CURSOR_SEPARATOR: char = '/';

/// The `Finding` property that names the bucket a finding applies to, as
/// [`finding_property`] spells the path to it.
const BUCKET_NAME_PROPERTY: &str = "resourcesAffected.s3Bucket.name";

/// The one that names the object a sensitive data finding applies to.
const OBJECT_KEY_PROPERTY: &str = "resourcesAffected.s3Object.key";

/// How a resource-profile call refuses a `resourceArn` it cannot read as the
/// ARN of an S3 bucket — a value that is no ARN at all, or one naming anything
/// other than a single bucket.
///
/// The sentence is the service's own fixed text and its only variable part is
/// the value the request carried, in brackets, exactly as the request spelled
/// it. A request that carries no such parameter at all is a different refusal:
/// the REST front door names the parameter it is missing
/// ([`super::missing_parameter_message`]) before any operation is named.
pub fn invalid_resource_arn_message(resource_arn: &str) -> String {
    format!("Invalid resource arn [{resource_arn}]")
}

/// How `ListResourceProfileArtifacts` refuses the same value. The service words
/// this refusal per operation: the two calls that address a bucket's profile
/// itself word it as [`invalid_resource_arn_message`], and the read of the
/// objects behind that profile names the kind of ARN it wanted. The form is the
/// same — fixed text, and the value the request carried in brackets, exactly as
/// the request spelled it.
pub fn invalid_s3_resource_arn_message(resource_arn: &str) -> String {
    format!("Invalid S3 resource ARN [{resource_arn}]")
}

/// How `UpdateResourceProfile` refuses a score outside the one value its
/// `sensitivityScoreOverride` member admits, in the same form: the fixed
/// sentence for the member, and the value the request carried, in brackets.
pub fn invalid_sensitivity_score_message(score: i32) -> String {
    format!("Invalid sensitivity score override [{score}]")
}

/// How a resource-profile call refuses a bucket Macie holds no profile for —
/// one it has neither analysed nor been given a score for in the region the
/// request addressed, so there is no profile to report or to change.
///
/// The sentence follows the one this service answers for an S3 address it holds
/// nothing at ([`super::allow_lists::s3_object_absent_message`]), with the
/// resource the request named in its place; the only variable part is that
/// bucket's name, taken from the request's own ARN.
pub fn bucket_profile_absent_message(bucket_name: &str) -> String {
    format!("The S3 bucket doesn't exist: {bucket_name}")
}

/// The bucket the S3 bucket ARN `resource_arn` names, or `None` when the value
/// is not the ARN of an S3 bucket at all.
///
/// An S3 bucket ARN is `arn:<partition>:s3:::<name>`: the vendor field is
/// Amazon S3's, the Region and account fields are empty — a bucket name is
/// global, so neither is written — and the resource field is the bucket's name
/// alone. A value carrying a further resource segment names an OBJECT in a
/// bucket rather than the bucket ([`::service_common::arn::S3_OBJECT`]), and a
/// value that is no ARN names nothing. The ARN itself is read by the tree's one
/// ARN parse ([`::service_common::arn::parse_of`]), so this service and every
/// other agree on what an ARN is; what this adds is which ARNs name a bucket a
/// profile can be about.
pub fn profiled_bucket_name(resource_arn: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse_of(resource_arn.trim(), S3_ARN_VENDOR)?;
    let names_one_bucket = arn.region.is_empty()
        && arn.account.is_empty()
        && !arn.resource.contains('/')
        && !arn.resource.contains(':');
    names_one_bucket.then_some(arn.resource)
}

/// The sensitivity scoring settings a request wrote for ONE bucket, which is
/// the only part of a profile that is stored rather than derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceProfileSettings {
    /// The score a request assigned the bucket by hand, or `None` once a
    /// request asked Macie to calculate it again — the two values
    /// `sensitivityScoreOverride` admits.
    pub sensitivity_score_override: Option<i32>,
    /// When these settings were last written, which is one of the instants
    /// `profileUpdatedAt` reports: "when Amazon Macie most recently
    /// recalculated sensitive data discovery statistics and details for the
    /// bucket. If the bucket's sensitivity score is calculated automatically,
    /// this includes the score."
    pub updated_at: SystemTime,
}

/// The sensitive data discovery statistics of one bucket, as a profile reports
/// them.
///
/// Every member of the modelled `ResourceStatistics` is a field here, so the
/// response carries nothing this plane does not compute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResourceProfileStatistics {
    /// "The total amount of data, in bytes, that Amazon Macie has analyzed in
    /// the bucket."
    pub total_bytes_classified: i64,
    /// "The total number of occurrences of sensitive data that Amazon Macie has
    /// found in the bucket's objects."
    pub total_detections: i64,
    /// "The total number of occurrences of sensitive data that are currently
    /// suppressed by the sensitivity scoring settings for the bucket."
    pub total_detections_suppressed: i64,
    /// "The total number of objects that Amazon Macie has analyzed in the
    /// bucket."
    pub total_items_classified: i64,
    /// "The total number of the bucket's objects that Amazon Macie has found
    /// sensitive data in."
    pub total_items_sensitive: i64,
    /// "The total number of objects that Amazon Macie wasn't able to analyze in
    /// the bucket due to an object-level issue or error."
    pub total_items_skipped: i64,
    /// The objects of [`Self::total_items_skipped`] that were skipped because
    /// "the objects are encrypted with a key that Macie can't access".
    pub total_items_skipped_invalid_encryption: i64,
    /// The ones skipped because "the objects are encrypted with KMS keys that
    /// were disabled, are scheduled for deletion, or were deleted".
    pub total_items_skipped_invalid_kms: i64,
    /// The ones skipped "due to the permissions settings for the objects or the
    /// permissions settings for the keys that were used to encrypt" them.
    pub total_items_skipped_permission_denied: i64,
}

impl ResourceProfileStatistics {
    /// These statistics as a read reports them.
    pub fn to_modeled(self) -> ResourceStatistics {
        ResourceStatistics {
            total_bytes_classified: Some(self.total_bytes_classified),
            total_detections: Some(self.total_detections),
            total_detections_suppressed: Some(self.total_detections_suppressed),
            total_items_classified: Some(self.total_items_classified),
            total_items_sensitive: Some(self.total_items_sensitive),
            total_items_skipped: Some(self.total_items_skipped),
            total_items_skipped_invalid_encryption: Some(
                self.total_items_skipped_invalid_encryption,
            ),
            total_items_skipped_invalid_kms: Some(self.total_items_skipped_invalid_kms),
            total_items_skipped_permission_denied: Some(self.total_items_skipped_permission_denied),
        }
    }
}

/// The profile of one bucket, as a read reports it: every member of
/// `GetResourceProfileResponse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceProfile {
    /// The statistics derived from the analysis results Macie holds for the
    /// bucket.
    pub statistics: ResourceProfileStatistics,
    /// The bucket's current score: the one a request assigned by hand, or the
    /// one [`automatic_sensitivity_score`] calculates from those statistics.
    pub sensitivity_score: i32,
    /// Whether that score was assigned by hand, which is what
    /// `sensitivityScoreOverridden` reports: "If this value is true, the score
    /// was manually changed to 100. If this value is false, the score was
    /// calculated automatically by Amazon Macie."
    pub sensitivity_score_overridden: bool,
    /// The most recent instant anything the profile reports was settled at:
    /// the latest analysis result it rests on, or the write that assigned the
    /// score, whichever is later.
    pub profile_updated_at: SystemTime,
}

/// What Macie's latest analysis result for ONE object of a bucket says, which
/// is what the bucket's statistics are summed from and what its artifacts
/// report object by object.
#[derive(Debug, Clone)]
struct ObjectAnalysis {
    /// When the result was produced. An object analysed more than once counts
    /// once, as the LATEST result for it says — the earlier result has been
    /// superseded, so counting both would report one object twice.
    at: SystemTime,
    /// The object the result applies to, as the result names it, or `None` when
    /// it names no object at all.
    object_key: Option<String>,
    /// The bytes of the object Macie analysed, from the result's
    /// `sizeClassified`: "The total size, in bytes, of the data that the
    /// finding applies to."
    bytes_classified: i64,
    /// The occurrences of sensitive data the result reports in the object: the
    /// `totalCount` of each category of sensitive data it found, and of the
    /// custom data identifiers that detected any.
    detections: i64,
    /// The same occurrences broken down by the data identifier that detected
    /// them, which is what a bucket's detections are summed from: one entry per
    /// type of sensitive data the result names in the object.
    detected: Vec<DetectedSensitiveData>,
    /// The `ClassificationResultStatus$code` the result records, or `None` when
    /// it records none.
    status_code: Option<String>,
    /// Whether automated sensitive data discovery produced the result
    /// ([`AUTOMATED_DISCOVERY_ORIGIN`]) rather than a classification job.
    automated: bool,
}

impl ObjectAnalysis {
    /// Whether Macie was stopped before it could analyse the object
    /// ([`CLASSIFICATION_SKIPPED_CODE`]).
    fn skipped(&self) -> bool {
        self.status_code.as_deref() == Some(CLASSIFICATION_SKIPPED_CODE)
    }
}

/// ONE type of sensitive data an analysis result reports in ONE object: the
/// data identifier that detected it, as the result names that identifier, and
/// the occurrences it counted.
///
/// A managed data identifier is named by the type of sensitive data it detects
/// (`DefaultDetection$type` — "For example, AWS_CREDENTIALS, PHONE_NUMBER, or
/// ADDRESS"); a custom one by the ARN and the name the result recorded for it
/// (`CustomDetection$arn`, `$name`).
#[derive(Debug, Clone)]
struct DetectedSensitiveData {
    /// Whether a custom or a managed data identifier detected the data.
    identifier_type: &'static str,
    /// The ARN the result recorded for the identifier, which only a custom one
    /// has.
    arn: Option<String>,
    /// How the result names the identifier.
    name: Option<String>,
    /// The occurrences of that type the result counted in the object.
    count: i64,
}

/// ONE type of sensitive data a bucket's profile reports, as `Detection`
/// reports it: the data identifier that detected the data, and the occurrences
/// of it Macie found across the bucket's objects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileDetection {
    /// "The unique identifier for the custom data identifier or managed data
    /// identifier that detected the sensitive data", or `None` when the store
    /// holds no identifier the analysis result names.
    pub id: Option<String>,
    /// "The name of the custom data identifier or managed data identifier that
    /// detected the sensitive data. For a managed data identifier, this value
    /// is the same as the unique identifier (id)."
    pub name: Option<String>,
    /// "If the sensitive data was detected by a custom data identifier, the
    /// Amazon Resource Name (ARN) of the custom data identifier that detected
    /// the data. Otherwise, this value is null."
    pub arn: Option<String>,
    /// "The type of data identifier that detected the sensitive data":
    /// [`DATA_IDENTIFIER_TYPE_CUSTOM`] or [`DATA_IDENTIFIER_TYPE_MANAGED`].
    pub identifier_type: &'static str,
    /// "The total number of occurrences of the sensitive data."
    pub count: i64,
    /// Whether occurrences of this type "are excluded (true) or included
    /// (false) in the bucket's sensitivity score, if the score is calculated
    /// by Amazon Macie".
    pub suppressed: bool,
}

impl ProfileDetection {
    /// Which identifier this detection is OF, as one value: the id the store
    /// holds for it, and otherwise the only other thing the analysis result
    /// named it by. Two detections of one bucket carrying the same type and
    /// the same key are the same type of sensitive data found twice, so their
    /// occurrences are summed rather than reported twice.
    pub fn grouping_key(&self) -> String {
        self.id
            .clone()
            .or_else(|| self.arn.clone())
            .or_else(|| self.name.clone())
            .unwrap_or_default()
    }

    /// This detection's place in the order a read reports a bucket's detections
    /// in, as one comparable value — which is what a page of them resumes
    /// after. Two of these compare as the detections are ordered, so a read
    /// resumes exactly after the detection the previous page ended on.
    pub fn page_cursor(&self) -> String {
        format!(
            "{}{DETECTION_CURSOR_SEPARATOR}{}",
            self.identifier_type,
            self.grouping_key()
        )
    }

    /// This detection as a read reports it.
    pub fn to_modeled(&self) -> Detection {
        Detection {
            arn: self.arn.clone(),
            count: Some(self.count),
            id: self.id.clone(),
            name: self.name.clone(),
            suppressed: Some(self.suppressed),
            r#type: Some(self.identifier_type.to_string()),
        }
    }
}

/// One S3 object Macie selected from a bucket for automated sensitive data
/// discovery, as `ResourceProfileArtifact` reports it: "an S3 object that Amazon
/// Macie selected for analysis while performing automated sensitive data
/// discovery", with "the status and results of the analysis".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedObject {
    /// The key of the object inside the bucket, which is what the artifact's
    /// required `arn` is minted from.
    pub object_key: String,
    /// The status of the analysis, as the result records it.
    pub classification_result_status: String,
    /// "Specifies whether Amazon Macie found sensitive data in the object."
    pub sensitive: bool,
}

impl SelectedObject {
    /// Where this object sits in the order a read reports a bucket's selection
    /// in: sensitive, then analysed without sensitive data, then skipped.
    fn selection_rank(&self) -> u8 {
        if self.classification_result_status == CLASSIFICATION_SKIPPED_CODE {
            SKIPPED_SELECTION_RANK
        } else if self.sensitive {
            SENSITIVE_SELECTION_RANK
        } else {
            ANALYSED_SELECTION_RANK
        }
    }

    /// This object's place in that order as one comparable value, which is what
    /// a page of the selection resumes after. Two of these compare as the
    /// selection is ordered, so a read resumes exactly after the object the
    /// previous page ended on however the keys around it sort.
    pub fn page_cursor(&self) -> String {
        format!(
            "{}{SELECTION_CURSOR_SEPARATOR}{}",
            self.selection_rank(),
            self.object_key
        )
    }

    /// This object as an artifact of the bucket `bucket_name` reports it. The
    /// ARN is the object's own, minted from the bucket the request addressed and
    /// the key the analysis result named.
    pub fn to_modeled(&self, bucket_name: &str) -> ResourceProfileArtifact {
        ResourceProfileArtifact {
            arn: super::s3_object_arn(bucket_name, &self.object_key),
            classification_result_status: self.classification_result_status.clone(),
            sensitive: Some(self.sensitive),
        }
    }
}

/// What Macie holds about ONE bucket in one region: its latest analysis result
/// per object, and the latest instant it reported anything about the bucket at
/// all.
///
/// Both reads of the plane rest on this one walk of the region's findings, so a
/// bucket's statistics and its artifacts can never disagree about which objects
/// Macie analysed.
#[derive(Debug, Default)]
struct BucketAnalysis {
    /// One entry per object Macie holds an analysis result for, keyed by the
    /// object, so an object analysed twice counts once and the entries are in a
    /// stable total order.
    objects: BTreeMap<String, ObjectAnalysis>,
    /// The latest instant Macie reported anything about the bucket, including a
    /// report that analysed no object.
    reported_at: Option<SystemTime>,
}

/// The score Macie calculates for a bucket itself, from `statistics`.
///
/// `sensitivityScore` documents it as "calculated automatically based on the
/// amount of data that Amazon Macie has analyzed in the bucket and the amount
/// of sensitive data that Macie has found in the bucket", over the range "-1
/// (classification error) to 100 (sensitive)". Those two amounts are the only
/// inputs here: the score is the share of the objects Macie analysed that it
/// found sensitive data in, taken over that range, so a bucket Macie found no
/// sensitive data in scores the bottom of it, one where every analysed object
/// carries sensitive data scores the top, and one Macie was stopped on every
/// object of carries the classification error the range's lower bound states.
///
/// The MAPPING from those amounts to a number is this emulator's: the service
/// publishes the inputs and the range, not the arithmetic. It is monotone in
/// each input, which is what a client comparing two buckets' scores depends on.
pub fn automatic_sensitivity_score(statistics: &ResourceProfileStatistics) -> i32 {
    if statistics.total_items_classified <= 0 {
        // Nothing was analysed: either there was nothing to analyse, or every
        // object Macie tried was skipped — which is the classification error.
        if statistics.total_items_skipped > 0 {
            return CLASSIFICATION_ERROR_SCORE;
        }
        return 0;
    }
    let scaled = statistics
        .total_items_sensitive
        .saturating_mul(i64::from(MANUAL_SENSITIVITY_SCORE));
    // Rounded to the nearest point of the range rather than truncated, so a
    // bucket just over half sensitive does not read as exactly half.
    let rounded = scaled
        .saturating_add(statistics.total_items_classified / 2)
        .saturating_div(statistics.total_items_classified);
    i32::try_from(rounded)
        .unwrap_or(MANUAL_SENSITIVITY_SCORE)
        .clamp(0, MANUAL_SENSITIVITY_SCORE)
}

/// The bucket `finding` applies to, read through the one property extraction
/// this service's findings plane has.
fn finding_bucket(finding: &Finding) -> Option<String> {
    match finding_property(finding, BUCKET_NAME_PROPERTY)? {
        PropertyValue::Text(name) => Some(name),
        PropertyValue::Number(_) | PropertyValue::Flag(_) => None,
    }
}

/// The object a sensitive data `finding` applies to, read the same way.
fn finding_object_key(finding: &Finding) -> Option<String> {
    match finding_property(finding, OBJECT_KEY_PROPERTY)? {
        PropertyValue::Text(key) => Some(key),
        PropertyValue::Number(_) | PropertyValue::Flag(_) => None,
    }
}

/// Macie's analysis result for the object `finding` reports, or `None` when the
/// finding is not an analysis result at all — `Finding$classificationDetails`
/// documents "This value is null for a policy finding", and a policy finding
/// reports a change to the bucket rather than an analysis of an object in it.
fn object_analysis(finding: &Finding, at: SystemTime) -> Option<ObjectAnalysis> {
    let details = finding.classification_details.as_ref()?;
    let result = details.result.as_ref()?;
    let found: i64 = result
        .sensitive_data
        .iter()
        .flatten()
        .filter_map(|item| item.total_count)
        .sum();
    let custom: i64 = result
        .custom_data_identifiers
        .as_ref()
        .and_then(|identifiers| identifiers.total_count)
        .unwrap_or_default();
    // The same occurrences, by the data identifier that detected them. A
    // detection that names NO identifier — a category reporting a total and no
    // type, a custom detection carrying neither ARN nor name — is left out: it
    // reports no type of sensitive data for a read to report one of.
    let mut detected: Vec<DetectedSensitiveData> = Vec::new();
    for item in result.sensitive_data.iter().flatten() {
        for detection in item.detections.iter().flatten() {
            let Some(name) = detection.r#type.clone() else {
                continue;
            };
            detected.push(DetectedSensitiveData {
                identifier_type: DATA_IDENTIFIER_TYPE_MANAGED,
                arn: None,
                name: Some(name),
                count: detection.count.unwrap_or_default(),
            });
        }
    }
    for detection in result
        .custom_data_identifiers
        .iter()
        .flat_map(|identifiers| identifiers.detections.iter().flatten())
    {
        if detection.arn.is_none() && detection.name.is_none() {
            continue;
        }
        detected.push(DetectedSensitiveData {
            identifier_type: DATA_IDENTIFIER_TYPE_CUSTOM,
            arn: detection.arn.clone(),
            name: detection.name.clone(),
            count: detection.count.unwrap_or_default(),
        });
    }
    Some(ObjectAnalysis {
        at,
        object_key: finding_object_key(finding),
        bytes_classified: result.size_classified.unwrap_or_default(),
        detections: found.saturating_add(custom),
        detected,
        status_code: result
            .status
            .as_ref()
            .and_then(|status| status.code.clone()),
        automated: details.origin_type.as_deref() == Some(AUTOMATED_DISCOVERY_ORIGIN),
    })
}

/// The instant a bucket's profile reports, from the latest result Macie holds
/// for the bucket and the settings a request wrote for it: `profileUpdatedAt`
/// reports "when Amazon Macie most recently recalculated sensitive data
/// discovery statistics and details for the bucket", and either of those settles
/// something the profile reports.
///
/// `None` when Macie holds NEITHER — which is the bucket that has no profile at
/// all, and so no statistics, no score and no artifacts to report.
fn profile_instant(
    reported_at: Option<SystemTime>,
    settings: Option<&ResourceProfileSettings>,
) -> Option<SystemTime> {
    match (reported_at, settings) {
        (Some(reported), Some(settings)) => Some(reported.max(settings.updated_at)),
        (Some(reported), None) => Some(reported),
        (None, Some(settings)) => Some(settings.updated_at),
        (None, None) => None,
    }
}

impl ComAmazonawsMacie2Macie2State {
    /// What Macie holds about the bucket `bucket_name` in `region`: its latest
    /// analysis result per object, and when it last reported anything about the
    /// bucket.
    ///
    /// Macie is regional, so only the findings of the region the request
    /// addressed are walked: a bucket Macie analysed in another region is not
    /// reported here, exactly as every other resource of this service is scoped.
    fn bucket_analysis(&self, region: &str, bucket_name: &str) -> BucketAnalysis {
        let mut analysed = BucketAnalysis::default();
        for held in self.findings_in(region) {
            if finding_bucket(&held.finding).as_deref() != Some(bucket_name) {
                continue;
            }
            analysed.reported_at = Some(
                analysed
                    .reported_at
                    .map_or(held.created_at, |at: SystemTime| at.max(held.created_at)),
            );
            let Some(analysis) = object_analysis(&held.finding, held.created_at) else {
                continue;
            };
            // An analysis result names the object it applies to; a result that
            // names none is still one object's, so the finding's own id keys
            // it rather than merging it with another object's.
            let key = analysis
                .object_key
                .clone()
                .unwrap_or_else(|| held.id().to_string());
            if analysed
                .objects
                .get(&key)
                .is_none_or(|seen| seen.at <= analysis.at)
            {
                analysed.objects.insert(key, analysis);
            }
        }
        analysed
    }

    /// The resource profile of the bucket `bucket_name` in `region`, or `None`
    /// when Macie holds nothing about that bucket there.
    ///
    /// Macie is regional, so only the findings and the settings of the region
    /// the request addressed are read: a bucket Macie analysed in another
    /// region has no profile here, exactly as every other resource of this
    /// service is scoped.
    pub fn resource_profile(&self, region: &str, bucket_name: &str) -> Option<ResourceProfile> {
        let settings = self
            .resource_profile_settings
            .get(&(region.to_string(), bucket_name.to_string()));

        let analysed = self.bucket_analysis(region, bucket_name);

        // Macie holds nothing about the bucket: no result and no score of its
        // own, so there is no profile to report.
        let profile_updated_at = profile_instant(analysed.reported_at, settings)?;

        let mut statistics = ResourceProfileStatistics::default();
        for analysis in analysed.objects.values() {
            if analysis.skipped() {
                statistics.total_items_skipped = statistics.total_items_skipped.saturating_add(1);
                // Which of the three documented causes stopped Macie is not
                // something an analysis result records, so a skipped object
                // this emulator holds is counted in the total alone and in
                // none of the per-cause counts.
                continue;
            }
            statistics.total_items_classified = statistics.total_items_classified.saturating_add(1);
            statistics.total_bytes_classified = statistics
                .total_bytes_classified
                .saturating_add(analysis.bytes_classified);
            statistics.total_detections = statistics
                .total_detections
                .saturating_add(analysis.detections);
            if analysis.detections > 0 {
                statistics.total_items_sensitive =
                    statistics.total_items_sensitive.saturating_add(1);
            }
        }
        // Occurrences are suppressed by the bucket's sensitivity scoring
        // settings, which name the types of sensitive data to exclude from the
        // score; no setting of this store suppresses a type, so none of the
        // occurrences Macie found is suppressed.
        statistics.total_detections_suppressed = 0;

        let manual = settings.and_then(|settings| settings.sensitivity_score_override);
        Some(ResourceProfile {
            statistics,
            sensitivity_score: manual.unwrap_or_else(|| automatic_sensitivity_score(&statistics)),
            sensitivity_score_overridden: manual.is_some(),
            profile_updated_at,
        })
    }

    /// The objects Macie selected from the bucket `bucket_name` of `region` for
    /// automated sensitive data discovery, in the order a read reports them, or
    /// `None` when Macie holds no profile for that bucket at all — the same
    /// resource [`Self::resource_profile`] reports nothing for.
    ///
    /// An object is selected exactly when automated sensitive data discovery
    /// produced an analysis result naming it: the artifact reports "an S3 object
    /// that Amazon Macie selected for analysis while performing automated
    /// sensitive data discovery", so a result a classification job produced
    /// names no artifact, and neither does a report that analysed no object at
    /// all (a policy finding). The order is the one `artifacts` documents — the
    /// objects sensitive data was found in, then the ones analysed without any,
    /// then the ones Macie was stopped on — and, within each of those, the
    /// stable key order the store holds the objects in.
    ///
    /// A read: it reports what the store says now and writes nothing.
    pub fn resource_profile_artifacts(
        &self,
        region: &str,
        bucket_name: &str,
    ) -> Option<Vec<SelectedObject>> {
        let settings = self
            .resource_profile_settings
            .get(&(region.to_string(), bucket_name.to_string()));
        let analysed = self.bucket_analysis(region, bucket_name);
        profile_instant(analysed.reported_at, settings)?;

        let mut selected: Vec<SelectedObject> = analysed
            .objects
            .into_values()
            .filter(|analysis| analysis.automated)
            .filter_map(|analysis| {
                let object_key = analysis.object_key.clone()?;
                Some(SelectedObject {
                    object_key,
                    classification_result_status: analysis
                        .status_code
                        .clone()
                        .unwrap_or_else(|| CLASSIFICATION_COMPLETE_CODE.to_string()),
                    sensitive: !analysis.skipped() && analysis.detections > 0,
                })
            })
            .collect();
        // The objects arrive in key order, and this sort is stable, so ranking
        // them leaves that order inside each rank.
        selected.sort_by_key(SelectedObject::selection_rank);
        Some(selected)
    }

    /// The data identifier `detected` names, as a detection of a profile
    /// reports it.
    ///
    /// A MANAGED data identifier is named by the type of sensitive data it
    /// detects, which IS its unique identifier and the name a read reports
    /// (`Detection$name`: "For a managed data identifier, this value is the
    /// same as the unique identifier (id)"), and carries no ARN.
    ///
    /// A CUSTOM one is a data identifier of this account: it is resolved
    /// against the region's registry — by the ARN the analysis result recorded
    /// or, when it recorded none, by the identifier's name — and reported with
    /// that record's id, ARN and name, so a detection and the identifier's own
    /// read cannot name one identifier two ways. A retired identifier resolves
    /// too: `DeleteCustomDataIdentifier` soft deletes, and the result it
    /// produced still names it. One the account does NOT hold is reported as
    /// the result names it and nothing more — the store knows no id for it.
    fn identified_detection(
        &self,
        region: &str,
        detected: &DetectedSensitiveData,
    ) -> ProfileDetection {
        let held = (detected.identifier_type == DATA_IDENTIFIER_TYPE_CUSTOM)
            .then(|| self.detecting_identifier(region, detected))
            .flatten();
        ProfileDetection {
            id: match held {
                Some(identifier) => Some(identifier.id.clone()),
                // A managed data identifier's id is the type of sensitive data
                // it detects, which is how the result names it.
                None if detected.identifier_type == DATA_IDENTIFIER_TYPE_MANAGED => {
                    detected.name.clone()
                }
                None => None,
            },
            name: match held {
                Some(identifier) => Some(identifier.name.clone()),
                None => detected.name.clone(),
            },
            arn: match held {
                Some(identifier) => Some(identifier.arn.clone()),
                None => detected.arn.clone(),
            },
            identifier_type: detected.identifier_type,
            count: detected.count,
            // Occurrences are excluded from the score by the sensitivity
            // scoring settings of the bucket, which name the types of
            // sensitive data to suppress; no setting of this store suppresses
            // a type, so none of the occurrences Macie found is excluded —
            // the same fact [`Self::resource_profile`] reports as no
            // suppressed occurrences at all.
            suppressed: false,
        }
    }

    /// The custom data identifier of `region` that the analysis result named in
    /// `detected`, or `None` when the region holds none it names.
    fn detecting_identifier(
        &self,
        region: &str,
        detected: &DetectedSensitiveData,
    ) -> Option<&super::CustomDataIdentifier> {
        if let Some(arn) = detected.arn.as_deref() {
            let id = ::service_common::arn::resource_id_of_type(
                arn,
                super::CUSTOM_DATA_IDENTIFIER_RESOURCE_TYPE,
            )?;
            return self.identifier(region, id);
        }
        let name = detected.name.as_deref()?;
        self.custom_data_identifiers
            .values()
            .find(|identifier| identifier.region == region && identifier.name == name)
    }

    /// The types of sensitive data Macie found in the bucket `bucket_name` of
    /// `region`, in the order a read reports them, or `None` when Macie holds
    /// no profile for that bucket at all — the same resource
    /// [`Self::resource_profile`] reports nothing for.
    ///
    /// "Retrieves information about the types and amount of sensitive data that
    /// Amazon Macie found in an S3 bucket": the types are derived from the same
    /// analysis results the bucket's statistics and its artifacts rest on, so no
    /// read of the plane can disagree with another about what Macie found. A
    /// `Detection` reports data "that Amazon Macie found in an S3 bucket while
    /// performing automated sensitive data discovery", so only the results that
    /// discovery produced ([`AUTOMATED_DISCOVERY_ORIGIN`]) are summed — the same
    /// origin [`Self::resource_profile_artifacts`] reports the objects of — and
    /// an object Macie was stopped on reports no type, exactly as the statistics
    /// count it in neither the data analysed nor the occurrences found.
    ///
    /// Occurrences of ONE type found in several objects are ONE detection
    /// reporting their total, because what the operation reports is the types
    /// and amounts of a BUCKET. The order is the stable total order of the
    /// identifier's type and the identifier itself, which is what a page
    /// boundary rests on.
    ///
    /// A read: it reports what the store says now and writes nothing.
    pub fn resource_profile_detections(
        &self,
        region: &str,
        bucket_name: &str,
    ) -> Option<Vec<ProfileDetection>> {
        let settings = self
            .resource_profile_settings
            .get(&(region.to_string(), bucket_name.to_string()));
        let analysed = self.bucket_analysis(region, bucket_name);
        profile_instant(analysed.reported_at, settings)?;

        let mut found: BTreeMap<(&'static str, String), ProfileDetection> = BTreeMap::new();
        for analysis in analysed.objects.values() {
            if !analysis.automated || analysis.skipped() {
                continue;
            }
            for detected in &analysis.detected {
                let reported = self.identified_detection(region, detected);
                found
                    .entry((reported.identifier_type, reported.grouping_key()))
                    .and_modify(|held| held.count = held.count.saturating_add(detected.count))
                    .or_insert(reported);
            }
        }
        Some(found.into_values().collect())
    }

    /// Assign the bucket `bucket_name` of `region` the score `score`, or hand
    /// the score back to Macie to calculate when `score` is `None` — the two
    /// things `UpdateResourceProfile` does.
    ///
    /// The settings record is minted the first time a request writes one, and
    /// clearing the manual score keeps it: `profileUpdatedAt` reports when the
    /// score was most recently settled, and handing it back to Macie settles
    /// it as much as assigning one does.
    ///
    /// The number of records this store can hold is bounded by the findings
    /// plane rather than by a caller: a score is only ever written for a bucket
    /// that already HAS a profile, which means Macie holds a finding naming it,
    /// and the findings a region holds are capped
    /// ([`super::findings::MAX_FINDINGS`]). `forget_region` drops a region's
    /// records with the rest of its resources.
    pub fn set_sensitivity_score_override(
        &mut self,
        region: &str,
        bucket_name: &str,
        score: Option<i32>,
        now: SystemTime,
    ) {
        self.resource_profile_settings.insert(
            (region.to_string(), bucket_name.to_string()),
            ResourceProfileSettings {
                sensitivity_score_override: score,
                updated_at: now,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the ARN of an S3 bucket names a bucket a profile can be about, and
    /// the bucket it names is the ARN's resource field.
    ///
    /// The rows differ along what the rule generalises over: the partition, the
    /// shape of the bucket name, and every way a value fails to name one bucket
    /// — no ARN at all, an ARN of another service, an object inside a bucket,
    /// and an ARN that writes a Region or an account a bucket name never
    /// carries.
    #[test]
    fn only_an_s3_bucket_arn_names_a_profiled_bucket() {
        let named: &[(&str, &str, &str)] = &[
            (
                "a plain bucket",
                "arn:aws:s3:::sensitive-data",
                "sensitive-data",
            ),
            (
                "a name with dots and digits",
                "arn:aws:s3:::logs.2026.archive",
                "logs.2026.archive",
            ),
            (
                "another partition",
                "arn:aws-us-gov:s3:::agency-records",
                "agency-records",
            ),
            (
                "a documentation example name",
                "arn:aws:s3:::amzn-s3-demo-bucket",
                "amzn-s3-demo-bucket",
            ),
            (
                "surrounding space",
                "  arn:aws:s3:::padded-bucket  ",
                "padded-bucket",
            ),
        ];
        for (case, value, expected) in named {
            let actual = profiled_bucket_name(value);
            assert_eq!(
                actual,
                Some(*expected),
                "case {case:?}: expected {expected:?} for {value:?}, got {actual:?}"
            );
        }

        let unnamed: &[(&str, &str)] = &[
            ("nothing at all", ""),
            ("a value that is no ARN", "not-an-arn"),
            ("a bucket name on its own", "sensitive-data"),
            (
                "an ARN of another service",
                "arn:aws:macie2:us-east-1:000000000000:allow-list/aaaaaaaaaaaaaaaaaaaaaa",
            ),
            (
                "an object inside a bucket",
                "arn:aws:s3:::sensitive-data/records.csv",
            ),
            ("an ARN naming a Region", "arn:aws:s3:us-east-1::sensitive-data"),
            (
                "an ARN naming an account",
                "arn:aws:s3::000000000000:sensitive-data",
            ),
            ("an ARN with no resource", "arn:aws:s3:::"),
            ("an ARN missing its fields", "arn:aws:s3"),
        ];
        for (case, value) in unnamed {
            let actual = profiled_bucket_name(value);
            assert_eq!(
                actual, None,
                "case {case:?}: {value:?} names no bucket, got {actual:?}"
            );
        }
    }

    /// The score Macie calculates follows the two amounts it is documented to
    /// follow, over the documented range.
    ///
    /// The rows differ along what the rule generalises over: how much was
    /// analysed, how much of it was sensitive, and whether anything could be
    /// analysed at all — including both published bounds of the range and the
    /// rounding between them.
    #[test]
    fn the_calculated_score_follows_what_was_analysed_and_what_was_found() {
        let rows: &[(&str, i64, i64, i64, i32)] = &[
            ("nothing analysed and nothing skipped", 0, 0, 0, 0),
            ("every object skipped", 0, 0, 3, CLASSIFICATION_ERROR_SCORE),
            ("analysed with no sensitive data", 4, 0, 0, 0),
            (
                "every analysed object sensitive",
                4,
                4,
                0,
                MANUAL_SENSITIVITY_SCORE,
            ),
            ("half of them sensitive", 4, 2, 0, 50),
            ("one of three sensitive, rounded", 3, 1, 0, 33),
            ("two of three sensitive, rounded", 3, 2, 0, 67),
            ("one of a thousand sensitive", 1_000, 1, 0, 0),
            ("sensitive beside skipped objects", 2, 1, 5, 50),
        ];
        for (case, classified, sensitive, skipped, expected) in rows {
            let statistics = ResourceProfileStatistics {
                total_items_classified: *classified,
                total_items_sensitive: *sensitive,
                total_items_skipped: *skipped,
                ..ResourceProfileStatistics::default()
            };
            let actual = automatic_sensitivity_score(&statistics);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
            assert!(
                (CLASSIFICATION_ERROR_SCORE..=MANUAL_SENSITIVITY_SCORE).contains(&actual),
                "case {case:?}: {actual} is outside the documented score range"
            );
        }
    }

    /// Every statistic a profile reports is carried to the response, so a
    /// client reads the counts this plane computed and no default.
    #[test]
    fn the_statistics_reach_the_response_as_computed() {
        let statistics = ResourceProfileStatistics {
            total_bytes_classified: 2_048,
            total_detections: 7,
            total_detections_suppressed: 0,
            total_items_classified: 3,
            total_items_sensitive: 2,
            total_items_skipped: 1,
            total_items_skipped_invalid_encryption: 0,
            total_items_skipped_invalid_kms: 0,
            total_items_skipped_permission_denied: 0,
        };
        let reported = statistics.to_modeled();
        for (member, expected, actual) in [
            (
                "totalBytesClassified",
                statistics.total_bytes_classified,
                reported.total_bytes_classified,
            ),
            (
                "totalDetections",
                statistics.total_detections,
                reported.total_detections,
            ),
            (
                "totalDetectionsSuppressed",
                statistics.total_detections_suppressed,
                reported.total_detections_suppressed,
            ),
            (
                "totalItemsClassified",
                statistics.total_items_classified,
                reported.total_items_classified,
            ),
            (
                "totalItemsSensitive",
                statistics.total_items_sensitive,
                reported.total_items_sensitive,
            ),
            (
                "totalItemsSkipped",
                statistics.total_items_skipped,
                reported.total_items_skipped,
            ),
            (
                "totalItemsSkippedInvalidEncryption",
                statistics.total_items_skipped_invalid_encryption,
                reported.total_items_skipped_invalid_encryption,
            ),
            (
                "totalItemsSkippedInvalidKms",
                statistics.total_items_skipped_invalid_kms,
                reported.total_items_skipped_invalid_kms,
            ),
            (
                "totalItemsSkippedPermissionDenied",
                statistics.total_items_skipped_permission_denied,
                reported.total_items_skipped_permission_denied,
            ),
        ] {
            assert_eq!(
                actual,
                Some(expected),
                "case {member:?}: expected {expected}, got {actual:?}"
            );
        }
    }

    /// The region every case of the selection writes its results in.
    const SELECTION_REGION: &str = "us-west-2";

    /// The bucket they report on.
    const SELECTION_BUCKET: &str = "amzn-s3-demo-bucket";

    /// The `originType` of a result a classification job produced, the other
    /// value `OriginType` declares beside [`AUTOMATED_DISCOVERY_ORIGIN`].
    const JOB_ORIGIN: &str = "SENSITIVE_DATA_DISCOVERY_JOB";

    /// The `ClassificationResultStatus$code` of an object Macie analysed only
    /// part of, the third value that member's doc declares.
    const CLASSIFICATION_PARTIAL_CODE: &str = "PARTIAL";

    /// One report Macie holds about a bucket, as a case writes it into the
    /// store.
    struct Held {
        /// The finding's own id, which is also the key the store holds it
        /// under.
        id: &'static str,
        /// Whether the report analysed an object at all: a policy finding
        /// carries no analysis result ("This value is null for a policy
        /// finding").
        analysis: bool,
        /// The object the result applies to, or `None` when it names none.
        object_key: Option<&'static str>,
        /// The status the result records, or `None` when it records none.
        status_code: Option<&'static str>,
        /// The occurrences of sensitive data the result reports.
        detections: i64,
        /// What produced the result, as `originType` names it.
        origin_type: Option<&'static str>,
        /// How many seconds after the epoch Macie produced the report.
        after: u64,
    }

    /// A store holding `held`, every report of it about
    /// [`SELECTION_BUCKET`] in `region`.
    fn store_of(region: &str, held: &[Held]) -> ComAmazonawsMacie2Macie2State {
        let mut state = ComAmazonawsMacie2Macie2State::default();
        for entry in held {
            let finding = if entry.analysis {
                crate::service::test_emulator::analysis_finding(
                    entry.id,
                    SELECTION_BUCKET,
                    entry.object_key,
                    entry.status_code,
                    entry.detections,
                    entry.origin_type,
                )
            } else {
                crate::service::test_emulator::bucket_report_finding(
                    entry.id,
                    SELECTION_BUCKET,
                    entry.object_key,
                )
            };
            state.findings.insert(
                entry.id.to_string(),
                crate::service::test_emulator::held_finding(
                    region,
                    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(entry.after),
                    finding,
                ),
            );
        }
        state
    }

    /// The selection of a bucket reports every object automated sensitive data
    /// discovery analysed, and only those, in the documented order.
    ///
    /// The rows differ along what the rule generalises over: the status the
    /// result records (including none at all), how many occurrences it found,
    /// what produced it, whether it names an object, whether it analysed one at
    /// all, and object keys that sort against the order the selection is
    /// reported in.
    #[test]
    fn the_selection_reports_the_objects_automated_discovery_analysed() {
        let held = &[
            Held {
                id: "sensitive-last-by-key",
                analysis: true,
                object_key: Some("zeta/ledger.csv"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detections: 2,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 10,
            },
            Held {
                id: "sensitive-partly-analysed",
                analysis: true,
                object_key: Some("mid/notes.txt"),
                status_code: Some(CLASSIFICATION_PARTIAL_CODE),
                detections: 1,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 11,
            },
            Held {
                id: "sensitive-with-no-status-recorded",
                analysis: true,
                object_key: Some("delta/plain.txt"),
                status_code: None,
                detections: 1,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 12,
            },
            Held {
                id: "analysed-without-sensitive-data",
                analysis: true,
                object_key: Some("alpha/readme.md"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detections: 0,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 13,
            },
            Held {
                id: "skipped",
                analysis: true,
                object_key: Some("beta/archive.zip"),
                status_code: Some(CLASSIFICATION_SKIPPED_CODE),
                detections: 0,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 14,
            },
            Held {
                id: "skipped-after-something-was-found",
                analysis: true,
                object_key: Some("gamma/report.pdf"),
                status_code: Some(CLASSIFICATION_SKIPPED_CODE),
                detections: 4,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 15,
            },
            Held {
                id: "produced-by-a-classification-job",
                analysis: true,
                object_key: Some("job/export.csv"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detections: 3,
                origin_type: Some(JOB_ORIGIN),
                after: 16,
            },
            Held {
                id: "naming-no-object",
                analysis: true,
                object_key: None,
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detections: 1,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 17,
            },
            Held {
                id: "analysing-no-object-at-all",
                analysis: false,
                object_key: None,
                status_code: None,
                detections: 0,
                origin_type: None,
                after: 18,
            },
        ];
        // The objects sensitive data was found in, then the one analysed
        // without any, then the ones Macie was stopped on — each group in key
        // order.
        let expected: &[(&str, &str, bool)] = &[
            ("delta/plain.txt", CLASSIFICATION_COMPLETE_CODE, true),
            ("mid/notes.txt", CLASSIFICATION_PARTIAL_CODE, true),
            ("zeta/ledger.csv", CLASSIFICATION_COMPLETE_CODE, true),
            ("alpha/readme.md", CLASSIFICATION_COMPLETE_CODE, false),
            ("beta/archive.zip", CLASSIFICATION_SKIPPED_CODE, false),
            ("gamma/report.pdf", CLASSIFICATION_SKIPPED_CODE, false),
        ];

        let state = store_of(SELECTION_REGION, held);
        let selected = state
            .resource_profile_artifacts(SELECTION_REGION, SELECTION_BUCKET)
            .unwrap_or_else(|| {
                panic!("the bucket Macie reported on must have a selection to report")
            });

        let reported: Vec<(&str, &str, bool)> = selected
            .iter()
            .map(|object| {
                (
                    object.object_key.as_str(),
                    object.classification_result_status.as_str(),
                    object.sensitive,
                )
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?}, got {reported:?}",
            "the whole selection"
        );

        // Each object's place in the order is one comparable value, which is
        // what a page of the selection resumes after, so it rises along the
        // order the objects are reported in.
        for pair in selected.windows(2) {
            let (earlier, later) = (&pair[0], &pair[1]);
            assert!(
                earlier.page_cursor() < later.page_cursor(),
                "case {:?}: {:?} must sort before {:?}, got {:?} and {:?}",
                "the page cursors",
                earlier.object_key,
                later.object_key,
                earlier.page_cursor(),
                later.page_cursor()
            );
        }

        // Each artifact names the object itself, inside the bucket the request
        // addressed.
        for object in &selected {
            let artifact = object.to_modeled(SELECTION_BUCKET);
            let expected_arn = super::super::s3_object_arn(SELECTION_BUCKET, &object.object_key);
            assert_eq!(
                artifact.arn, expected_arn,
                "case {:?}: expected the ARN {expected_arn:?}, got {:?}",
                object.object_key, artifact.arn
            );
            assert_eq!(
                (
                    artifact.classification_result_status.as_str(),
                    artifact.sensitive
                ),
                (
                    object.classification_result_status.as_str(),
                    Some(object.sensitive)
                ),
                "case {:?}: the artifact must report what the analysis said, got {artifact:?}",
                object.object_key
            );
        }
    }

    /// An object analysed more than once is reported once, as its LATEST result
    /// says — the earlier result has been superseded.
    #[test]
    fn an_object_analysed_again_is_reported_as_its_latest_result_says() {
        let held = &[
            Held {
                id: "the-earlier-result",
                analysis: true,
                object_key: Some("sample-data/records.csv"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detections: 3,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 10,
            },
            Held {
                id: "the-later-result",
                analysis: true,
                object_key: Some("sample-data/records.csv"),
                status_code: Some(CLASSIFICATION_SKIPPED_CODE),
                detections: 0,
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 20,
            },
        ];
        let state = store_of(SELECTION_REGION, held);
        let selected = state
            .resource_profile_artifacts(SELECTION_REGION, SELECTION_BUCKET)
            .unwrap_or_else(|| panic!("the analysed bucket must have a selection to report"));
        let reported: Vec<(&str, &str, bool)> = selected
            .iter()
            .map(|object| {
                (
                    object.object_key.as_str(),
                    object.classification_result_status.as_str(),
                    object.sensitive,
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![(
                "sample-data/records.csv",
                CLASSIFICATION_SKIPPED_CODE,
                false
            )],
            "case {:?}: one object analysed twice is one object, as the later result says, \
             got {reported:?}",
            "an object analysed again"
        );
    }

    /// A bucket has a selection exactly when it has a profile: a bucket Macie
    /// holds nothing about in the region has neither, and one a score was
    /// written for has a selection with nothing in it.
    #[test]
    fn only_a_bucket_with_a_profile_has_a_selection() {
        let held = &[Held {
            id: "the-only-result",
            analysis: true,
            object_key: Some("sample-data/records.csv"),
            status_code: Some(CLASSIFICATION_COMPLETE_CODE),
            detections: 1,
            origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
            after: 10,
        }];
        let state = store_of(SELECTION_REGION, held);

        for (case, region, bucket) in [
            (
                "a bucket nothing was ever reported about",
                SELECTION_REGION,
                "records-archive",
            ),
            (
                "the analysed bucket in another region",
                "eu-west-1",
                SELECTION_BUCKET,
            ),
        ] {
            let selected = state.resource_profile_artifacts(region, bucket);
            assert!(
                selected.is_none(),
                "case {case:?}: a bucket with no profile has no selection, got {selected:?}"
            );
        }

        // A bucket a score was written for HAS a profile, and so a selection —
        // with nothing in it until Macie analyses an object of it.
        let mut scored = ComAmazonawsMacie2Macie2State::default();
        scored.set_sensitivity_score_override(
            SELECTION_REGION,
            "records-archive",
            Some(MANUAL_SENSITIVITY_SCORE),
            SystemTime::UNIX_EPOCH,
        );
        let selected = scored.resource_profile_artifacts(SELECTION_REGION, "records-archive");
        assert_eq!(
            selected,
            Some(Vec::new()),
            "case {:?}: a scored bucket Macie has analysed nothing in reports an empty \
             selection, got {selected:?}",
            "a bucket with a score and no analysis"
        );
    }

    /// The two values a detection's `type` may carry are the ones the model
    /// declares for `DataIdentifierType`, so this plane can report no type the
    /// wire does not accept.
    #[test]
    fn a_detection_reports_only_a_modelled_data_identifier_type() {
        for (case, value) in [
            ("a custom data identifier", DATA_IDENTIFIER_TYPE_CUSTOM),
            ("a managed data identifier", DATA_IDENTIFIER_TYPE_MANAGED),
        ] {
            assert!(
                crate::ops::types::DATA_IDENTIFIER_TYPE_VALUES.contains(&value),
                "case {case:?}: {value:?} is not one of the modelled values {:?}",
                crate::ops::types::DATA_IDENTIFIER_TYPE_VALUES
            );
        }
    }

    /// One analysis result reporting WHICH data identifiers found sensitive
    /// data in an object, as a case writes it into the store.
    struct Found<'a> {
        /// The finding's own id, and the key the store holds it under.
        id: &'static str,
        /// The object the result applies to, or `None` when it names none.
        object_key: Option<&'static str>,
        /// The status the result records, or `None` when it records none.
        status_code: Option<&'static str>,
        /// What the result reports as detected in the object.
        detected: crate::service::test_emulator::Detected<'a>,
        /// What produced the result, as `originType` names it.
        origin_type: Option<&'static str>,
        /// How many seconds after the epoch Macie produced the result.
        after: u64,
    }

    /// A store holding `held`, every result of it about [`SELECTION_BUCKET`] in
    /// `region`.
    fn detection_store(region: &str, held: &[Found<'_>]) -> ComAmazonawsMacie2Macie2State {
        let mut state = ComAmazonawsMacie2Macie2State::default();
        for entry in held {
            let finding = crate::service::test_emulator::detection_finding(
                entry.id,
                SELECTION_BUCKET,
                entry.object_key,
                entry.status_code,
                entry.detected,
                entry.origin_type,
            );
            state.findings.insert(
                entry.id.to_string(),
                crate::service::test_emulator::held_finding(
                    region,
                    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(entry.after),
                    finding,
                ),
            );
        }
        state
    }

    /// A custom data identifier of `region` under `id`, named `name`, as the
    /// registry holds one.
    fn held_identifier(region: &str, id: &str, name: &str) -> crate::state::CustomDataIdentifier {
        crate::state::CustomDataIdentifier {
            id: id.to_string(),
            arn: crate::state::custom_data_identifier_arn(region, id),
            region: region.to_string(),
            name: name.to_string(),
            description: None,
            regex: "[0-9]{3}".to_string(),
            keywords: Vec::new(),
            ignore_words: Vec::new(),
            maximum_match_distance: crate::state::DEFAULT_MAXIMUM_MATCH_DISTANCE,
            severity_levels: Vec::new(),
            tags: BTreeMap::new(),
            created_at: SystemTime::UNIX_EPOCH,
            deleted: false,
        }
    }

    /// A bucket's detections report every type of sensitive data automated
    /// sensitive data discovery found in it, and only those: one detection per
    /// data identifier, carrying the occurrences of that type found across the
    /// bucket's objects.
    ///
    /// The rows differ along what the rule generalises over: a managed data
    /// identifier and a custom one, a type found in one object and the same
    /// type found in two, a custom identifier named by ARN and one named by
    /// name alone, an identifier the account does not hold, the result of a
    /// classification job rather than of automated discovery, an object Macie
    /// was stopped on, and a detection naming no identifier at all.
    #[test]
    fn the_detections_report_the_types_automated_discovery_found_in_the_bucket() {
        /// The custom data identifier the region holds, which two results below
        /// name — one by its ARN and one by its name.
        const HELD_IDENTIFIER_ID: &str = "abcdefghij0123456789ab";
        const HELD_IDENTIFIER_NAME: &str = "support-ticket-numbers";

        let held_arn = crate::state::custom_data_identifier_arn(SELECTION_REGION, HELD_IDENTIFIER_ID);
        let by_arn: &[(Option<&str>, Option<&str>, i64)] =
            &[(Some(held_arn.as_str()), None, 2)];
        let by_name: &[(Option<&str>, Option<&str>, i64)] =
            &[(None, Some(HELD_IDENTIFIER_NAME), 3)];
        let unheld: &[(Option<&str>, Option<&str>, i64)] =
            &[(None, Some("sample-custom-data-identifier"), 4)];

        let held = &[
            Found {
                id: "two-managed-types",
                object_key: Some("alpha/customer-records.csv"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detected: crate::service::test_emulator::Detected {
                    managed: &[("CREDIT_CARD_NUMBER", 5), ("USA_SOCIAL_SECURITY_NUMBER", 1)],
                    custom: &[],
                },
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 10,
            },
            Found {
                id: "the-same-managed-type-again",
                object_key: Some("beta/transactions.csv"),
                status_code: None,
                detected: crate::service::test_emulator::Detected {
                    managed: &[("CREDIT_CARD_NUMBER", 7)],
                    custom: by_arn,
                },
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 11,
            },
            Found {
                id: "the-held-identifier-by-name",
                object_key: Some("gamma/support-tickets.txt"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detected: crate::service::test_emulator::Detected {
                    managed: &[],
                    custom: by_name,
                },
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 12,
            },
            Found {
                id: "an-identifier-the-account-does-not-hold",
                object_key: Some("delta/notes.txt"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detected: crate::service::test_emulator::Detected {
                    managed: &[],
                    custom: unheld,
                },
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 13,
            },
            Found {
                id: "produced-by-a-classification-job",
                object_key: Some("job/export.csv"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detected: crate::service::test_emulator::Detected {
                    managed: &[("ADDRESS", 9)],
                    custom: &[],
                },
                origin_type: Some(JOB_ORIGIN),
                after: 14,
            },
            Found {
                id: "an-object-macie-was-stopped-on",
                object_key: Some("epsilon/archive.zip"),
                status_code: Some(CLASSIFICATION_SKIPPED_CODE),
                detected: crate::service::test_emulator::Detected {
                    managed: &[("PHONE_NUMBER", 6)],
                    custom: &[],
                },
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 15,
            },
            Found {
                id: "a-detection-naming-no-identifier",
                object_key: Some("zeta/plain.txt"),
                status_code: Some(CLASSIFICATION_COMPLETE_CODE),
                detected: crate::service::test_emulator::Detected {
                    managed: &[],
                    custom: &[(None, None, 8)],
                },
                origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
                after: 16,
            },
        ];

        let mut state = detection_store(SELECTION_REGION, held);
        state.custom_data_identifiers.insert(
            HELD_IDENTIFIER_ID.to_string(),
            held_identifier(SELECTION_REGION, HELD_IDENTIFIER_ID, HELD_IDENTIFIER_NAME),
        );

        // The detections of one data identifier, whatever object or objects
        // they were found in: the custom ones first, then the managed ones by
        // identifier.
        let expected: Vec<ProfileDetection> = vec![
            ProfileDetection {
                id: Some(HELD_IDENTIFIER_ID.to_string()),
                name: Some(HELD_IDENTIFIER_NAME.to_string()),
                arn: Some(held_arn.clone()),
                identifier_type: DATA_IDENTIFIER_TYPE_CUSTOM,
                // The same identifier named twice, once by ARN and once by
                // name, is ONE detection reporting both counts.
                count: 5,
                suppressed: false,
            },
            ProfileDetection {
                id: None,
                name: Some("sample-custom-data-identifier".to_string()),
                arn: None,
                identifier_type: DATA_IDENTIFIER_TYPE_CUSTOM,
                count: 4,
                suppressed: false,
            },
            ProfileDetection {
                id: Some("CREDIT_CARD_NUMBER".to_string()),
                name: Some("CREDIT_CARD_NUMBER".to_string()),
                arn: None,
                identifier_type: DATA_IDENTIFIER_TYPE_MANAGED,
                count: 12,
                suppressed: false,
            },
            ProfileDetection {
                id: Some("USA_SOCIAL_SECURITY_NUMBER".to_string()),
                name: Some("USA_SOCIAL_SECURITY_NUMBER".to_string()),
                arn: None,
                identifier_type: DATA_IDENTIFIER_TYPE_MANAGED,
                count: 1,
                suppressed: false,
            },
        ];

        let reported = state
            .resource_profile_detections(SELECTION_REGION, SELECTION_BUCKET)
            .unwrap_or_else(|| {
                panic!("the bucket Macie reported on must have detections to report")
            });
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?}, got {reported:?}",
            "every result of the bucket"
        );

        // Each detection's place in that order is one comparable value, which
        // is what a page of them resumes after, so the cursors ascend with the
        // order the detections are reported in.
        let cursors: Vec<String> = reported.iter().map(ProfileDetection::page_cursor).collect();
        let mut ascending = cursors.clone();
        ascending.sort();
        assert_eq!(
            cursors, ascending,
            "case {:?}: the page cursors must ascend with the reported order, got {cursors:?}",
            "the cursors of every detection"
        );

        // A read reports what the store says and changes nothing, so the same
        // call answers the same detections again.
        let again = state.resource_profile_detections(SELECTION_REGION, SELECTION_BUCKET);
        assert_eq!(
            again,
            Some(reported),
            "case {:?}: a second read must report the same detections, got {again:?}",
            "the same bucket read twice"
        );
    }

    /// A bucket has detections exactly when it has a profile: a bucket Macie
    /// holds nothing about in the region has neither, and one a score was
    /// written for has detections with nothing in them.
    #[test]
    fn only_a_bucket_with_a_profile_has_detections() {
        let held = &[Found {
            id: "the-only-result",
            object_key: Some("sample-data/records.csv"),
            status_code: Some(CLASSIFICATION_COMPLETE_CODE),
            detected: crate::service::test_emulator::Detected {
                managed: &[("CREDIT_CARD_NUMBER", 1)],
                custom: &[],
            },
            origin_type: Some(AUTOMATED_DISCOVERY_ORIGIN),
            after: 10,
        }];
        let state = detection_store(SELECTION_REGION, held);

        for (case, region, bucket) in [
            (
                "a bucket nothing was ever reported about",
                SELECTION_REGION,
                "records-archive",
            ),
            (
                "the analysed bucket in another region",
                "eu-west-1",
                SELECTION_BUCKET,
            ),
        ] {
            let detections = state.resource_profile_detections(region, bucket);
            assert!(
                detections.is_none(),
                "case {case:?}: a bucket with no profile has no detections, got {detections:?}"
            );
        }

        let mut scored = ComAmazonawsMacie2Macie2State::default();
        scored.set_sensitivity_score_override(
            SELECTION_REGION,
            "records-archive",
            Some(MANUAL_SENSITIVITY_SCORE),
            SystemTime::UNIX_EPOCH,
        );
        let detections = scored.resource_profile_detections(SELECTION_REGION, "records-archive");
        assert_eq!(
            detections,
            Some(Vec::new()),
            "case {:?}: a scored bucket Macie has found nothing in reports no detections, got \
             {detections:?}",
            "a bucket with a score and no analysis"
        );
    }
}
