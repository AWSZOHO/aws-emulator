// SPDX-License-Identifier: CC0-1.0

//! The members a SageMaker READ answers with that the on-disk model does not declare.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives a structure's
//! `Schema`, its serializer and its deserializer from the on-disk model's member list, and
//! it admits EXACTLY that list: a Rust field with no member behind it is a compile error, so
//! a member the service really reports but the model omits cannot be declared through the
//! derive at all. The structures below WRAP the derived ones: each delegates to the derived
//! `serialize_members` for the modelled members and then writes the extra ones from its own
//! member schemas — the same way the framework's own awsJson writer appends `__type` to an
//! error body from a member schema that is in no structure's member list
//! (`aws_smithy_schema_server::rpc`). A JSON member's key is read off the member schema
//! handed to the write (`json::JsonShapeSerializer::emit_member_key`), so a member written
//! this way lands on the wire exactly like a modelled one.
//!
//! A member the model does not declare sits in a namespace of its own
//! ([`RECORDED_NAMESPACE`]), so it can neither claim to be modelled nor collide with a
//! member the model may declare later: a model refresh only has to add the field to the
//! derived structure and drop the wrapper. The ids never leave the process — the codec
//! writes a member's NAME as the key.
//!
//! WHERE THIS MODULE IS DECLARED: `src/state.rs`, and not in `types/mod.rs`, which carries
//! `@generated` and is rewritten from the model by every update, nor in
//! `src/ops/types_local/mod.rs`, which that rewrite re-exports as a module of its own and
//! which therefore only re-exports this one — a `mod` line in it would compile this file a
//! second time and give every structure below a twin. The file stays beside the rendered
//! ones, which an update neither overwrites nor deletes.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reason the derive's own output would be inert
//! here: the constraint traits (the validating walk runs on operation INPUTS only, and
//! every structure here is output-only) and the `@http` chain (baked on only for an
//! operation's input).
//!
//! Nothing here decides a VALUE: every member is written from what the reading operation
//! passes in (`ops::describe_domain`, `ops::describe_feature_group`,
//! `ops::describe_hyper_parameter_tuning_job`, `ops::describe_image_version`,
//! `ops::describe_mlflow_app`, `ops::describe_training_job`), which reads it off the stored
//! resource. Nor can anything
//! here panic: no value is indexed, sliced, unwrapped or arithmetic, and a member reported
//! only for some resources is written under an `if let` over an `Option`.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};

use crate::ops::types::{
    Channel, DescribeDomainOutput, DescribeFeatureGroupOutput,
    DescribeHyperParameterTuningJobOutput, DescribeImageVersionOutput, DescribeMlflowAppOutput,
    DescribeTrainingJobOutput, HyperParameterTrainingJobDefinition,
    HyperParameterTuningJobConsumedResources, OutputDataConfig, ResourceConfig,
};

/// The namespace the members the on-disk model does not declare sit in: NOT this service's
/// own, so a hand-written member can never be mistaken for a modelled one.
const RECORDED_NAMESPACE: &str = "com.amazonaws.sagemaker.recorded";

/// One member of `$local` the on-disk model does not declare: its shape id in
/// [`RECORDED_NAMESPACE`], its shape type, its wire name and the index it would take in
/// `$local`'s member list.
///
/// The namespace is spelled out as a literal as well, because `concat!` takes literals only;
/// it has to stay in step with [`RECORDED_NAMESPACE`] beside it.
macro_rules! recorded_member {
    ($local:literal, $wire:literal, $shape_type:expr, $index:literal) => {
        Schema::new_member(
            ShapeId::from_static(
                concat!("com.amazonaws.sagemaker.recorded#", $local, "$", $wire),
                RECORDED_NAMESPACE,
                $wire,
            ),
            $shape_type,
            $wire,
            $index,
        )
    };
}

/// `DescribeDomain`'s answer: the modelled response, plus the member the recorded service
/// carries for every Studio domain — how the domain's non-EFS traffic is routed, beside the
/// modelled `AppNetworkAccessType` that names the mode routing it that way.
///
/// The modelled members keep the indices the model gives them (0..=23); the recorded one is
/// appended after them.
#[derive(Debug, Clone)]
pub struct DescribeDomainRecordedOutput {
    /// Every member `DescribeDomainResponse` declares.
    pub modelled: DescribeDomainOutput,
    /// The access the domain's apps have beyond its EFS traffic, as
    /// `crate::state::app_network_access` projects it from the domain's own access type.
    pub app_network_access: String,
}

impl DescribeDomainRecordedOutput {
    const M_APP_NETWORK_ACCESS: Schema = recorded_member!(
        "DescribeDomainResponse",
        "AppNetworkAccess",
        ShapeType::String,
        24
    );

    /// The modelled response beside the access the domain it read is routed with. Every
    /// domain carries an access type — the create resolves one for a request that named none
    /// (`crate::state::DEFAULT_APP_NETWORK_ACCESS_TYPE`) — so this member is reported for
    /// the life of the domain rather than only for some of them.
    #[must_use]
    pub fn new(modelled: DescribeDomainOutput, app_network_access: String) -> Self {
        Self {
            modelled,
            app_network_access,
        }
    }
}

impl SerializableStruct for DescribeDomainRecordedOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        s.write_string(&Self::M_APP_NETWORK_ACCESS, self.app_network_access.as_str())?;
        Ok(())
    }
}

/// `DescribeFeatureGroup`'s answer: the modelled response, plus the three online-store
/// members the recorded service carries for a group that keeps an online store.
///
/// The modelled members keep the indices the model gives them (0..=17); the three recorded
/// ones are appended after them.
#[derive(Debug, Clone)]
pub struct DescribeFeatureGroupRecordedOutput {
    /// Every member `DescribeFeatureGroupResponse` declares.
    pub modelled: DescribeFeatureGroupOutput,
    /// Whether the online store may be read AND written, or only read.
    pub online_store_read_write_type: Option<String>,
    /// The online store's replicas — the stores that mirror it.
    pub online_store_replicas: Option<Vec<String>>,
    /// How many items the online store holds.
    pub online_store_total_item_count: Option<i64>,
}

impl DescribeFeatureGroupRecordedOutput {
    const M_ONLINE_STORE_READ_WRITE_TYPE: Schema = recorded_member!(
        "DescribeFeatureGroupResponse",
        "OnlineStoreReadWriteType",
        ShapeType::String,
        18
    );
    const M_ONLINE_STORE_REPLICAS: Schema = recorded_member!(
        "DescribeFeatureGroupResponse",
        "OnlineStoreReplicas",
        ShapeType::List,
        19
    );
    const M_ONLINE_STORE_TOTAL_ITEM_COUNT: Schema = recorded_member!(
        "DescribeFeatureGroupResponse",
        "OnlineStoreTotalItemCount",
        ShapeType::Long,
        20
    );
    /// The ELEMENT schema of the replica list, which the list write hands each entry — the
    /// `member` sub-schema the derive emits for a list-typed member, under that member's own
    /// shape id.
    const M_ONLINE_STORE_REPLICAS_MEMBER: Schema = recorded_member!(
        "DescribeFeatureGroupResponse$OnlineStoreReplicas",
        "member",
        ShapeType::String,
        0
    );

    /// The modelled response with no recorded member reported yet; the reading operation
    /// fills the ones the group it read has.
    #[must_use]
    pub fn new(modelled: DescribeFeatureGroupOutput) -> Self {
        Self {
            modelled,
            online_store_read_write_type: None,
            online_store_replicas: None,
            online_store_total_item_count: None,
        }
    }
}

impl SerializableStruct for DescribeFeatureGroupRecordedOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(mode) = self.online_store_read_write_type.as_ref() {
            s.write_string(&Self::M_ONLINE_STORE_READ_WRITE_TYPE, mode.as_str())?;
        }
        if let Some(replicas) = self.online_store_replicas.as_ref() {
            s.write_list(&Self::M_ONLINE_STORE_REPLICAS, &|element| {
                for replica in replicas {
                    element.write_string(&Self::M_ONLINE_STORE_REPLICAS_MEMBER, replica.as_str())?;
                }
                Ok(())
            })?;
        }
        if let Some(count) = self.online_store_total_item_count {
            s.write_long(&Self::M_ONLINE_STORE_TOTAL_ITEM_COUNT, count)?;
        }
        Ok(())
    }
}

/// `DescribeImageVersion`'s answer: the modelled response, plus the two capability flags the
/// recorded service carries for every image version.
///
/// The modelled members keep the indices the model gives them (0..=15); the recorded ones are
/// appended after them.
#[derive(Debug, Clone)]
pub struct DescribeImageVersionRecordedOutput {
    /// Every member `DescribeImageVersionResponse` declares.
    pub modelled: DescribeImageVersionOutput,
    /// Whether this version took an alias that another version of the image already held.
    pub override_alias_image_version: Option<bool>,
    /// Whether the version's container image carries a SOCI index, which is what lets it be
    /// loaded lazily.
    pub soci_image: Option<bool>,
}

impl DescribeImageVersionRecordedOutput {
    const M_OVERRIDE_ALIAS_IMAGE_VERSION: Schema = recorded_member!(
        "DescribeImageVersionResponse",
        "OverrideAliasImageVersion",
        ShapeType::Boolean,
        16
    );
    const M_SOCI_IMAGE: Schema =
        recorded_member!("DescribeImageVersionResponse", "SociImage", ShapeType::Boolean, 17);

    /// The modelled response beside the two flags the version it read carries.
    #[must_use]
    pub fn new(
        modelled: DescribeImageVersionOutput,
        override_alias_image_version: bool,
        soci_image: bool,
    ) -> Self {
        Self {
            modelled,
            override_alias_image_version: Some(override_alias_image_version),
            soci_image: Some(soci_image),
        }
    }
}

impl SerializableStruct for DescribeImageVersionRecordedOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(overrode) = self.override_alias_image_version {
            s.write_boolean(&Self::M_OVERRIDE_ALIAS_IMAGE_VERSION, overrode)?;
        }
        if let Some(soci) = self.soci_image {
            s.write_boolean(&Self::M_SOCI_IMAGE, soci)?;
        }
        Ok(())
    }
}

/// `DescribeMlflowApp`'s answer: the modelled response, plus the address of the app's MLflow
/// tracking UI, which the recorded service carries on every successful read of an app.
///
/// The modelled members keep the indices the model gives them (0..=16); the recorded one is
/// appended after them.
#[derive(Debug, Clone)]
pub struct DescribeMlflowAppRecordedOutput {
    /// Every member `DescribeMlflowAppResponse` declares.
    pub modelled: DescribeMlflowAppOutput,
    /// Where the app's MLflow tracking UI is served, as `crate::state::MlflowApp::url` holds
    /// it — the address the create resolved for the app, not a value composed on the read
    /// path.
    pub url: String,
}

impl DescribeMlflowAppRecordedOutput {
    const M_URL: Schema =
        recorded_member!("DescribeMlflowAppResponse", "Url", ShapeType::String, 17);

    /// The modelled response beside the UI address of the app it read. Every app carries one
    /// — the create resolves it before the app is stored — so the member is reported for the
    /// life of the app rather than only for some of them.
    #[must_use]
    pub fn new(modelled: DescribeMlflowAppOutput, url: String) -> Self {
        Self { modelled, url }
    }
}

impl SerializableStruct for DescribeMlflowAppRecordedOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        s.write_string(&Self::M_URL, self.url.as_str())?;
        Ok(())
    }
}

/// One input channel of a training job as a READ reports it: the modelled channel, plus the
/// member the recorded service carries beside it.
#[derive(Debug, Clone)]
pub struct RecordedChannel {
    /// Every member `Channel` declares.
    pub modelled: Channel,
    /// Whether the channel's data is read in FAST FILE mode — streamed from Amazon S3 with
    /// file system access to it — rather than downloaded or piped.
    pub enable_ffm: Option<bool>,
}

impl RecordedChannel {
    const M_ENABLE_FFM: Schema =
        recorded_member!("Channel", "EnableFFM", ShapeType::Boolean, 7);

    /// The modelled channel with no recorded member reported yet.
    #[must_use]
    pub fn new(modelled: Channel) -> Self {
        Self {
            modelled,
            enable_ffm: None,
        }
    }
}

impl SerializableStruct for RecordedChannel {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(enabled) = self.enable_ffm {
            s.write_boolean(&Self::M_ENABLE_FFM, enabled)?;
        }
        Ok(())
    }
}

/// A training job's `OutputDataConfig` as a READ reports it: the modelled configuration,
/// plus the two members the recorded service carries beside it.
#[derive(Debug, Clone)]
pub struct RecordedOutputDataConfig {
    /// Every member `OutputDataConfig` declares.
    pub modelled: OutputDataConfig,
    /// Whether the job's model artifacts are NOT uploaded to the output location.
    pub disable_model_upload: Option<bool>,
    /// Whether the job's name is left OUT of the S3 path its artifacts are written under.
    pub remove_job_name_from_s3_output_path: Option<bool>,
}

impl RecordedOutputDataConfig {
    const M_DISABLE_MODEL_UPLOAD: Schema =
        recorded_member!("OutputDataConfig", "DisableModelUpload", ShapeType::Boolean, 3);
    const M_REMOVE_JOB_NAME_FROM_S3_OUTPUT_PATH: Schema = recorded_member!(
        "OutputDataConfig",
        "RemoveJobNameFromS3OutputPath",
        ShapeType::Boolean,
        4
    );

    /// The modelled configuration with no recorded member reported yet.
    #[must_use]
    pub fn new(modelled: OutputDataConfig) -> Self {
        Self {
            modelled,
            disable_model_upload: None,
            remove_job_name_from_s3_output_path: None,
        }
    }
}

impl SerializableStruct for RecordedOutputDataConfig {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(disabled) = self.disable_model_upload {
            s.write_boolean(&Self::M_DISABLE_MODEL_UPLOAD, disabled)?;
        }
        if let Some(removed) = self.remove_job_name_from_s3_output_path {
            s.write_boolean(&Self::M_REMOVE_JOB_NAME_FROM_S3_OUTPUT_PATH, removed)?;
        }
        Ok(())
    }
}

/// A training job's `ResourceConfig` as a READ reports it: the modelled configuration, plus
/// the member the recorded service carries beside it.
#[derive(Debug, Clone)]
pub struct RecordedResourceConfig {
    /// Every member `ResourceConfig` declares.
    pub modelled: ResourceConfig,
    /// Whether the job runs on capacity reserved ahead of it rather than on-demand.
    pub use_reserved_capacity: Option<bool>,
}

impl RecordedResourceConfig {
    const M_USE_RESERVED_CAPACITY: Schema =
        recorded_member!("ResourceConfig", "UseReservedCapacity", ShapeType::Boolean, 11);

    /// The modelled configuration with no recorded member reported yet.
    #[must_use]
    pub fn new(modelled: ResourceConfig) -> Self {
        Self {
            modelled,
            use_reserved_capacity: None,
        }
    }
}

impl SerializableStruct for RecordedResourceConfig {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(reserved) = self.use_reserved_capacity {
            s.write_boolean(&Self::M_USE_RESERVED_CAPACITY, reserved)?;
        }
        Ok(())
    }
}

/// What a training job's run LEFT BEHIND in Amazon S3, as the recorded service reports it
/// beside the modelled `ModelArtifacts`: the object the run wrote under the job's output
/// location.
#[derive(Debug, Clone)]
pub struct RecordedTrainingJobOutput {
    /// The URI of the object the run wrote under `OutputDataConfig.S3OutputPath`.
    pub s3_training_job_output: Option<String>,
}

impl RecordedTrainingJobOutput {
    const M_S3_TRAINING_JOB_OUTPUT: Schema =
        recorded_member!("TrainingJobOutput", "S3TrainingJobOutput", ShapeType::String, 0);

    /// The output of a job whose run wrote `uri`.
    #[must_use]
    pub fn new(uri: String) -> Self {
        Self {
            s3_training_job_output: Some(uri),
        }
    }
}

impl SerializableStruct for RecordedTrainingJobOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(uri) = self.s3_training_job_output.as_ref() {
            s.write_string(&Self::M_S3_TRAINING_JOB_OUTPUT, uri.as_str())?;
        }
        Ok(())
    }
}

/// The detail of the CONTAINER IMAGE a training job runs, as the recorded service reports it
/// on every read of the job: the image path the job was created with, and the classification
/// of the image that path names ([`crate::state::training_image_type`]).
///
/// A shape of its own, because the on-disk model declares neither the member carrying it nor a
/// shape for it: what it carries is recorded behaviour. The classification is absent for an
/// image whose family nothing here states — a container of the caller's own — and no digest
/// path is reported, because this service pulls no image and a digest it derived for a
/// reference no registry it serves holds would be a version of the image that matches nothing
/// published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedImageMetadata {
    /// "The image path you specified" (`DeployedImage$SpecifiedImage`, the modelled member of
    /// the same fact): the reference as the create was given it.
    pub specified_image: String,
    /// Which KIND of image that path names, when it names one this service classifies.
    pub image_type: Option<&'static str>,
}

impl RecordedImageMetadata {
    const M_SPECIFIED_IMAGE: Schema =
        recorded_member!("ImageMetadata", "SpecifiedImage", ShapeType::String, 0);
    const M_IMAGE_TYPE: Schema =
        recorded_member!("ImageMetadata", "ImageType", ShapeType::String, 1);

    /// The detail of the image `specified_image`, classified as `image_type` says.
    #[must_use]
    pub fn new(specified_image: String, image_type: Option<&'static str>) -> Self {
        Self {
            specified_image,
            image_type,
        }
    }
}

impl SerializableStruct for RecordedImageMetadata {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_SPECIFIED_IMAGE, self.specified_image.as_str())?;
        if let Some(image_type) = self.image_type {
            s.write_string(&Self::M_IMAGE_TYPE, image_type)?;
        }
        Ok(())
    }
}

/// `DescribeTrainingJob`'s answer: the modelled response, plus the members the recorded
/// service carries — the job's own `DisableEFA`, the output its run left behind, the detail of
/// the image it runs, and the channels and configurations whose recorded members live inside
/// them.
///
/// The channel list and the two configurations are MOVED out of the modelled response (see
/// [`Self::new`]), so each is written exactly once: the modelled delegation below cannot
/// write a member the modelled response no longer holds.
#[derive(Debug, Clone)]
pub struct DescribeTrainingJobRecordedOutput {
    /// Every member `DescribeTrainingJobResponse` declares, except the channel list and the
    /// two configurations reported below.
    pub modelled: DescribeTrainingJobOutput,
    /// "An array of Channel objects that describes each data input channel", with the
    /// recorded member of each channel.
    pub input_data_config: Option<Vec<RecordedChannel>>,
    /// "The S3 path where model artifacts … are stored", with its recorded members.
    pub output_data_config: Option<RecordedOutputDataConfig>,
    /// The ML compute the job is configured for, with its recorded member.
    pub resource_config: Option<RecordedResourceConfig>,
    /// Whether the Elastic Fabric Adapter is switched off for the job's compute.
    pub disable_efa: Option<bool>,
    /// What the job's run left behind in Amazon S3.
    pub training_job_output: Option<RecordedTrainingJobOutput>,
    /// The CONTAINER IMAGE the job runs, as the create that launched it read the reference:
    /// the path it was given and the classification of the image that path names.
    pub image_metadata: Option<RecordedImageMetadata>,
}

impl DescribeTrainingJobRecordedOutput {
    /// The three modelled members whose recorded members are written by the wrappers above,
    /// at the indices the model gives them in `DescribeTrainingJobResponse`.
    const M_INPUT_DATA_CONFIG: Schema = recorded_member!(
        "DescribeTrainingJobResponse",
        "InputDataConfig",
        ShapeType::List,
        12
    );
    const M_OUTPUT_DATA_CONFIG: Schema = recorded_member!(
        "DescribeTrainingJobResponse",
        "OutputDataConfig",
        ShapeType::Structure,
        13
    );
    const M_RESOURCE_CONFIG: Schema = recorded_member!(
        "DescribeTrainingJobResponse",
        "ResourceConfig",
        ShapeType::Structure,
        14
    );
    /// The one member of the response itself the model does not declare, appended after the
    /// modelled ones (0..=49).
    const M_DISABLE_EFA: Schema =
        recorded_member!("DescribeTrainingJobResponse", "DisableEFA", ShapeType::Boolean, 50);
    const M_TRAINING_JOB_OUTPUT: Schema = recorded_member!(
        "DescribeTrainingJobResponse",
        "TrainingJobOutput",
        ShapeType::Structure,
        51
    );
    const M_IMAGE_METADATA: Schema = recorded_member!(
        "DescribeTrainingJobResponse",
        "ImageMetadata",
        ShapeType::Structure,
        52
    );

    /// Take the channel list and the output and resource configurations OUT of the modelled
    /// response, so each is reported through its own wrapper and never twice.
    #[must_use]
    pub fn new(mut modelled: DescribeTrainingJobOutput) -> Self {
        let input_data_config = modelled.input_data_config.take().map(|channels| {
            channels.into_iter().map(RecordedChannel::new).collect()
        });
        let output_data_config = modelled
            .output_data_config
            .take()
            .map(RecordedOutputDataConfig::new);
        let resource_config = modelled
            .resource_config
            .take()
            .map(RecordedResourceConfig::new);
        Self {
            modelled,
            input_data_config,
            output_data_config,
            resource_config,
            disable_efa: None,
            training_job_output: None,
            image_metadata: None,
        }
    }
}

impl SerializableStruct for DescribeTrainingJobRecordedOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(channels) = self.input_data_config.as_ref() {
            s.write_list(&Self::M_INPUT_DATA_CONFIG, &|element| {
                for channel in channels {
                    element.write_struct(&Channel::SCHEMA, channel)?;
                }
                Ok(())
            })?;
        }
        if let Some(config) = self.output_data_config.as_ref() {
            s.write_struct(&Self::M_OUTPUT_DATA_CONFIG, config)?;
        }
        if let Some(config) = self.resource_config.as_ref() {
            s.write_struct(&Self::M_RESOURCE_CONFIG, config)?;
        }
        if let Some(disabled) = self.disable_efa {
            s.write_boolean(&Self::M_DISABLE_EFA, disabled)?;
        }
        if let Some(output) = self.training_job_output.as_ref() {
            s.write_struct(&Self::M_TRAINING_JOB_OUTPUT, output)?;
        }
        if let Some(image) = self.image_metadata.as_ref() {
            s.write_struct(&Self::M_IMAGE_METADATA, image)?;
        }
        Ok(())
    }
}

/// The resources a hyperparameter tuning job has consumed, as a READ reports them: the
/// modelled runtime, plus the member the recorded service carries beside it.
#[derive(Debug, Clone)]
pub struct RecordedConsumedResources {
    /// Every member `HyperParameterTuningJobConsumedResources` declares.
    pub modelled: HyperParameterTuningJobConsumedResources,
    /// The seconds of the training jobs the tuning job launched that are billed for.
    pub billable_time_in_seconds: Option<i32>,
}

impl RecordedConsumedResources {
    const M_BILLABLE_TIME_IN_SECONDS: Schema = recorded_member!(
        "HyperParameterTuningJobConsumedResources",
        "BillableTimeInSeconds",
        ShapeType::Integer,
        1
    );

    /// The resources consumed, with the runtime `modelled` carries and the billable seconds
    /// `billable_time_in_seconds` states.
    #[must_use]
    pub fn new(
        modelled: HyperParameterTuningJobConsumedResources,
        billable_time_in_seconds: Option<i32>,
    ) -> Self {
        Self {
            modelled,
            billable_time_in_seconds,
        }
    }
}

impl SerializableStruct for RecordedConsumedResources {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(seconds) = self.billable_time_in_seconds {
            s.write_integer(&Self::M_BILLABLE_TIME_IN_SECONDS, seconds)?;
        }
        Ok(())
    }
}

/// A tuning job's training-job definition as a READ reports it: every member
/// `HyperParameterTrainingJobDefinition` declares, with the recorded members of the channels
/// and of the two configurations inside it.
///
/// This one writes each modelled member itself rather than delegating to the derived
/// `serialize_members`: `OutputDataConfig` is a REQUIRED member, so the derive would write it
/// unconditionally and the wrapped copy beside it would land on the wire twice. Every member
/// is written from the definition it was built from; nothing here decides a value.
#[derive(Debug, Clone)]
pub struct RecordedHyperParameterTrainingJobDefinition {
    /// The definition as the tuning job stores it. Its channel list and its output and
    /// resource configurations are reported through the wrappers below instead.
    pub definition: HyperParameterTrainingJobDefinition,
    /// The definition's channels, each with its recorded member.
    pub input_data_config: Option<Vec<RecordedChannel>>,
    /// Where the launched jobs write their artifacts, with its recorded members.
    pub output_data_config: RecordedOutputDataConfig,
    /// The ML compute the launched jobs run on, with its recorded member.
    pub resource_config: Option<RecordedResourceConfig>,
}

impl RecordedHyperParameterTrainingJobDefinition {
    const M_DEFINITION_NAME: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "DefinitionName",
        ShapeType::String,
        0
    );
    const M_TUNING_OBJECTIVE: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "TuningObjective",
        ShapeType::Structure,
        1
    );
    const M_HYPER_PARAMETER_RANGES: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "HyperParameterRanges",
        ShapeType::Structure,
        2
    );
    const M_STATIC_HYPER_PARAMETERS: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "StaticHyperParameters",
        ShapeType::Map,
        3
    );
    const M_ALGORITHM_SPECIFICATION: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "AlgorithmSpecification",
        ShapeType::Structure,
        4
    );
    const M_ROLE_ARN: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "RoleArn",
        ShapeType::String,
        5
    );
    const M_INPUT_DATA_CONFIG: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "InputDataConfig",
        ShapeType::List,
        6
    );
    const M_VPC_CONFIG: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "VpcConfig",
        ShapeType::Structure,
        7
    );
    const M_OUTPUT_DATA_CONFIG: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "OutputDataConfig",
        ShapeType::Structure,
        8
    );
    const M_RESOURCE_CONFIG: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "ResourceConfig",
        ShapeType::Structure,
        9
    );
    const M_TUNING_RESOURCE_CONFIG: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "HyperParameterTuningResourceConfig",
        ShapeType::Structure,
        10
    );
    const M_STOPPING_CONDITION: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "StoppingCondition",
        ShapeType::Structure,
        11
    );
    const M_ENABLE_NETWORK_ISOLATION: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "EnableNetworkIsolation",
        ShapeType::Boolean,
        12
    );
    const M_ENABLE_INTER_CONTAINER_TRAFFIC_ENCRYPTION: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "EnableInterContainerTrafficEncryption",
        ShapeType::Boolean,
        13
    );
    const M_ENABLE_MANAGED_SPOT_TRAINING: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "EnableManagedSpotTraining",
        ShapeType::Boolean,
        14
    );
    const M_CHECKPOINT_CONFIG: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "CheckpointConfig",
        ShapeType::Structure,
        15
    );
    const M_RETRY_STRATEGY: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "RetryStrategy",
        ShapeType::Structure,
        16
    );
    const M_ENVIRONMENT: Schema = recorded_member!(
        "HyperParameterTrainingJobDefinition",
        "Environment",
        ShapeType::Map,
        17
    );

    /// Take the channel list and the output and resource configurations OUT of the stored
    /// definition, so each is reported through its own wrapper and never twice.
    #[must_use]
    pub fn new(mut definition: HyperParameterTrainingJobDefinition) -> Self {
        let input_data_config = definition
            .input_data_config
            .take()
            .map(|channels| channels.into_iter().map(RecordedChannel::new).collect());
        let output_data_config =
            RecordedOutputDataConfig::new(::std::mem::take(&mut definition.output_data_config));
        let resource_config = definition
            .resource_config
            .take()
            .map(RecordedResourceConfig::new);
        Self {
            definition,
            input_data_config,
            output_data_config,
            resource_config,
        }
    }
}

impl SerializableStruct for RecordedHyperParameterTrainingJobDefinition {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let definition = &self.definition;
        if let Some(name) = definition.definition_name.as_ref() {
            s.write_string(&Self::M_DEFINITION_NAME, name.as_str())?;
        }
        if let Some(objective) = definition.tuning_objective.as_ref() {
            s.write_struct(&Self::M_TUNING_OBJECTIVE, objective)?;
        }
        if let Some(ranges) = definition.hyper_parameter_ranges.as_ref() {
            s.write_struct(&Self::M_HYPER_PARAMETER_RANGES, ranges)?;
        }
        if let Some(parameters) = definition.static_hyper_parameters.as_ref() {
            s.write_map(&Self::M_STATIC_HYPER_PARAMETERS, &|entry| {
                for (name, value) in parameters {
                    entry.write_string(&Self::M_STATIC_HYPER_PARAMETERS, name.as_str())?;
                    entry.write_string(&Self::M_STATIC_HYPER_PARAMETERS, value.as_str())?;
                }
                Ok(())
            })?;
        }
        s.write_struct(
            &Self::M_ALGORITHM_SPECIFICATION,
            &definition.algorithm_specification,
        )?;
        s.write_string(&Self::M_ROLE_ARN, definition.role_arn.as_str())?;
        if let Some(channels) = self.input_data_config.as_ref() {
            s.write_list(&Self::M_INPUT_DATA_CONFIG, &|element| {
                for channel in channels {
                    element.write_struct(&Channel::SCHEMA, channel)?;
                }
                Ok(())
            })?;
        }
        if let Some(config) = definition.vpc_config.as_ref() {
            s.write_struct(&Self::M_VPC_CONFIG, config)?;
        }
        s.write_struct(&Self::M_OUTPUT_DATA_CONFIG, &self.output_data_config)?;
        if let Some(config) = self.resource_config.as_ref() {
            s.write_struct(&Self::M_RESOURCE_CONFIG, config)?;
        }
        if let Some(config) = definition.hyper_parameter_tuning_resource_config.as_ref() {
            s.write_struct(&Self::M_TUNING_RESOURCE_CONFIG, config)?;
        }
        s.write_struct(&Self::M_STOPPING_CONDITION, &definition.stopping_condition)?;
        if let Some(isolated) = definition.enable_network_isolation {
            s.write_boolean(&Self::M_ENABLE_NETWORK_ISOLATION, isolated)?;
        }
        if let Some(encrypted) = definition.enable_inter_container_traffic_encryption {
            s.write_boolean(
                &Self::M_ENABLE_INTER_CONTAINER_TRAFFIC_ENCRYPTION,
                encrypted,
            )?;
        }
        if let Some(spot) = definition.enable_managed_spot_training {
            s.write_boolean(&Self::M_ENABLE_MANAGED_SPOT_TRAINING, spot)?;
        }
        if let Some(config) = definition.checkpoint_config.as_ref() {
            s.write_struct(&Self::M_CHECKPOINT_CONFIG, config)?;
        }
        if let Some(strategy) = definition.retry_strategy.as_ref() {
            s.write_struct(&Self::M_RETRY_STRATEGY, strategy)?;
        }
        if let Some(environment) = definition.environment.as_ref() {
            s.write_map(&Self::M_ENVIRONMENT, &|entry| {
                for (name, value) in environment {
                    entry.write_string(&Self::M_ENVIRONMENT, name.as_str())?;
                    entry.write_string(&Self::M_ENVIRONMENT, value.as_str())?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

/// `DescribeHyperParameterTuningJob`'s answer: the modelled response, with the training-job
/// definitions and the consumed resources reported through the wrappers that carry their
/// recorded members.
///
/// The three are MOVED out of the modelled response (see [`Self::new`]), so each is written
/// exactly once.
#[derive(Debug, Clone)]
pub struct DescribeHyperParameterTuningJobRecordedOutput {
    /// Every member `DescribeHyperParameterTuningJobResponse` declares, except the two
    /// definition members and the consumed resources reported below.
    pub modelled: DescribeHyperParameterTuningJobOutput,
    /// The definition of the training jobs this tuning job launches, when it carries the
    /// singular member.
    pub training_job_definition: Option<RecordedHyperParameterTrainingJobDefinition>,
    /// The definitions it launches, when it carries the plural member instead.
    pub training_job_definitions: Option<Vec<RecordedHyperParameterTrainingJobDefinition>>,
    /// What the tuning job's own work has consumed.
    pub consumed_resources: Option<RecordedConsumedResources>,
    /// Why the tuning job is over, when it ran to the end: the member the recorded service
    /// carries beside the modelled completion details, written from what the reading operation
    /// resolved off the job's own run
    /// (`crate::state::tuning_job_completion_reason`).
    pub tuning_job_completion_reason: Option<String>,
}

impl DescribeHyperParameterTuningJobRecordedOutput {
    const M_TRAINING_JOB_DEFINITION: Schema = recorded_member!(
        "DescribeHyperParameterTuningJobResponse",
        "TrainingJobDefinition",
        ShapeType::Structure,
        3
    );
    const M_TRAINING_JOB_DEFINITIONS: Schema = recorded_member!(
        "DescribeHyperParameterTuningJobResponse",
        "TrainingJobDefinitions",
        ShapeType::List,
        4
    );
    /// The ELEMENT schema of the definition list, which the list write hands each entry.
    const M_TRAINING_JOB_DEFINITIONS_MEMBER: Schema = recorded_member!(
        "DescribeHyperParameterTuningJobResponse$TrainingJobDefinitions",
        "member",
        ShapeType::Structure,
        0
    );
    const M_CONSUMED_RESOURCES: Schema = recorded_member!(
        "DescribeHyperParameterTuningJobResponse",
        "ConsumedResources",
        ShapeType::Structure,
        17
    );
    const M_TUNING_JOB_COMPLETION_REASON: Schema = recorded_member!(
        "DescribeHyperParameterTuningJobResponse",
        "TuningJobCompletionReason",
        ShapeType::String,
        18
    );

    /// Take the definitions and the consumed resources OUT of the modelled response, so each
    /// is reported through its own wrapper and never twice.
    #[must_use]
    pub fn new(mut modelled: DescribeHyperParameterTuningJobOutput) -> Self {
        let training_job_definition = modelled
            .training_job_definition
            .take()
            .map(RecordedHyperParameterTrainingJobDefinition::new);
        let training_job_definitions = modelled.training_job_definitions.take().map(|list| {
            list.into_iter()
                .map(RecordedHyperParameterTrainingJobDefinition::new)
                .collect()
        });
        let consumed_resources = modelled
            .consumed_resources
            .take()
            .map(|consumed| RecordedConsumedResources::new(consumed, None));
        Self {
            modelled,
            training_job_definition,
            training_job_definitions,
            consumed_resources,
            // Written by the reading operation, which resolves it off the job it read.
            tuning_job_completion_reason: None,
        }
    }
}

impl SerializableStruct for DescribeHyperParameterTuningJobRecordedOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.modelled.serialize_members(s)?;
        if let Some(definition) = self.training_job_definition.as_ref() {
            s.write_struct(&Self::M_TRAINING_JOB_DEFINITION, definition)?;
        }
        if let Some(definitions) = self.training_job_definitions.as_ref() {
            s.write_list(&Self::M_TRAINING_JOB_DEFINITIONS, &|element| {
                for definition in definitions {
                    element
                        .write_struct(&Self::M_TRAINING_JOB_DEFINITIONS_MEMBER, definition)?;
                }
                Ok(())
            })?;
        }
        if let Some(consumed) = self.consumed_resources.as_ref() {
            s.write_struct(&Self::M_CONSUMED_RESOURCES, consumed)?;
        }
        if let Some(reason) = self.tuning_job_completion_reason.as_ref() {
            s.write_string(&Self::M_TUNING_JOB_COMPLETION_REASON, reason.as_str())?;
        }
        Ok(())
    }
}
