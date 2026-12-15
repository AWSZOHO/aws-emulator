// SPDX-License-Identifier: CC0-1.0

//! The stored environment (`/environments`), and the projections the five
//! environment operations answer with.
//!
//! One record per `environmentId` holds everything a read of the environment
//! reports: its minted id and ARN, its name, its status and the instants that
//! status, the record and its creation were last written, plus the configuration
//! `CreateEnvironment` persisted and `UpdateEnvironment` merges into. Every
//! response member of `CreateEnvironment`, `GetEnvironment`,
//! `UpdateEnvironment`, `ListEnvironments` comes out of this record, so the
//! five cannot disagree about one environment.

use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;
use std::time::SystemTime;

use crate::ops::types::{
    CodeConfigurationDetails, CreateEnvironmentConfiguration, CreateEnvironmentOutput,
    EnvironmentConfiguration, EnvironmentConfigurationDetails, EnvironmentListEntry,
    EnvironmentSourceConfiguration, GetEnvironmentOutput, PentestAwsResources,
    PentestConfigurationDetails, PentestConfigurationInput, ResourceNotFoundException,
    UpdateEnvironmentConfiguration, UpdateEnvironmentOutput,
};
use crate::state::{
    encode_page_token, timestamp, ComAmazonawsContinuumContinuumcontrolplaneState, ARN_SERVICE,
};

/// The only status `EnvironmentStatus` admits (`ENVIRONMENT_STATUS_VALUES`, from
/// `smithy_query shape=EnvironmentStatus`), which `CreateEnvironment`'s output
/// documents as "Always ACTIVE on successful creation" — so an environment is
/// ready when it is created and the clock owes it no later transition.
pub const ENVIRONMENT_STATUS_ACTIVE: &str = "ACTIVE";

/// The scan cadence an environment created without one runs on:
/// `EnvironmentConfiguration$scanFrequency` — "Defaults to P1D when creating an
/// environment."
pub const DEFAULT_SCAN_FREQUENCY: &str = "P1D";

/// Whether a new environment creates patches for proposed remediations:
/// `EnvironmentConfiguration$patchCreationPolicy` — "Defaults to DISABLED."
pub const DEFAULT_PATCH_CREATION_POLICY: &str = "DISABLED";

/// Which findings a new environment pursues:
/// `EnvironmentConfiguration$focusMode` — "Defaults to COMPREHENSIVE."
pub const DEFAULT_FOCUS_MODE: &str = "COMPREHENSIVE";

/// How many environments one account can hold here, after which
/// `CreateEnvironment` answers its modelled `ServiceQuotaExceededException`
/// rather than growing this process's memory for as long as a caller keeps
/// asking.
///
/// An emulator-chosen bound, not an AWS-published limit: the model declares the
/// quota error but no quota value, so this number caps the store rather than
/// reproducing a documented service limit.
pub const MAX_ENVIRONMENTS: usize = 100;

/// How many tags of the caller's own one resource carries: `TagMap` documents "A
/// resource carries at most 50 tags of your own, plus up to 3
/// `aws:cloudformation:` tags when a CloudFormation stack creates it", and the
/// map's own modelled ceiling of 53 is that sum — so the boundary walk cannot
/// tell the two apart and the own-tag limit is checked here.
pub const MAX_OWN_TAGS: usize = 50;

/// The key prefix of the tags the documented allowance above is additional to:
/// the ones a CloudFormation stack stamps on a resource it creates.
pub const CLOUDFORMATION_TAG_PREFIX: &str = "aws:cloudformation:";

/// How many tags of the caller's own a tag map carries — every key outside the
/// [`CLOUDFORMATION_TAG_PREFIX`] allowance.
pub fn own_tag_count(tags: &HashMap<String, String>) -> usize {
    tags.keys()
        .filter(|key| !key.starts_with(CLOUDFORMATION_TAG_PREFIX))
        .count()
}

/// Whether a pentest configuration a request carried conveys no setting at all:
/// the "empty object, or an object whose members are all null" that
/// `PentestConfigurationInput` documents — `CreateEnvironment` rejects it, and
/// on `UpdateEnvironment` it removes the environment's pentest configuration.
///
/// A member deserialised from `null` arrives as an empty list or a structure
/// whose own members are all unset, so a member that carries nothing is read as
/// one the request did not set.
pub fn pentest_configuration_is_empty(requested: &PentestConfigurationInput) -> bool {
    !sets_aws_resources(requested) && !sets_target_domain_ids(requested)
}

/// Whether the request chose the AWS resources a pentest reaches.
fn sets_aws_resources(requested: &PentestConfigurationInput) -> bool {
    requested
        .aws_resources
        .as_ref()
        .is_some_and(|resources| !aws_resources_are_empty(resources))
}

/// Whether the request chose the target domains a pentest may use.
fn sets_target_domain_ids(requested: &PentestConfigurationInput) -> bool {
    requested
        .target_domain_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty())
}

/// Whether an AWS resource set names no resource of any of the six kinds
/// `PentestAwsResources` declares.
fn aws_resources_are_empty(resources: &PentestAwsResources) -> bool {
    let PentestAwsResources {
        vpcs,
        log_groups,
        s3_buckets,
        secret_arns,
        lambda_function_arns,
        iam_roles,
    } = resources;
    vpcs.as_ref().is_none_or(|list| list.is_empty())
        && log_groups.as_ref().is_none_or(|list| list.is_empty())
        && s3_buckets.as_ref().is_none_or(|list| list.is_empty())
        && secret_arns.as_ref().is_none_or(|list| list.is_empty())
        && lambda_function_arns
            .as_ref()
            .is_none_or(|list| list.is_empty())
        && iam_roles.as_ref().is_none_or(|list| list.is_empty())
}

/// `arn:aws:continuum:{region}:{account}:environments/{environmentId}` —
/// `EnvironmentArn`'s pattern
/// (`^arn:[a-z0-9-]+:continuum:[a-z0-9-]+:[0-9]{12}:environments/[a-z0-9]+$`).
pub fn environment_arn(region: &str, environment_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("environments/{environment_id}"),
    )
}

/// How every environment operation words an id that names no stored
/// environment: the model's own `ResourceNotFoundException` text, with the
/// identifier the request carried.
pub fn environment_not_found(environment_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!(
            "Environment {environment_id} was not found. Verify that the resource identifier is \
             correct and that the resource exists."
        ),
    }
}

/// An environment's stored configuration — the operating policy and sources a
/// code environment runs with, and the pentest settings it holds — as
/// `CreateEnvironmentConfiguration` / `UpdateEnvironmentConfiguration` carry it
/// and `EnvironmentConfigurationDetails` reports it back.
#[derive(Debug, Clone, Default)]
pub struct EnvironmentConfig {
    pub code_configuration: Option<CodeConfig>,
    pub pentest_configuration: Option<PentestConfig>,
}

/// An environment's stored pentest settings, as `PentestConfigurationInput`
/// carries them and `PentestConfigurationDetails` reports them back, with the
/// instant the settings were last written (`updatedAt`).
#[derive(Debug, Clone)]
pub struct PentestConfig {
    pub aws_resources: Option<PentestAwsResources>,
    pub target_domain_ids: Option<Vec<String>>,
    pub updated_at: SystemTime,
}

impl PentestConfig {
    /// The settings a request carried, written at `at`: the members it set, and
    /// nothing for the members it left unset.
    fn new(requested: PentestConfigurationInput, at: SystemTime) -> Self {
        let mut created = Self {
            aws_resources: None,
            target_domain_ids: None,
            updated_at: at,
        };
        created.apply_update(requested, at);
        created
    }

    /// Replace each member the request sets, keep every member it leaves unset,
    /// and record that the pentest configuration changed at `at`.
    fn apply_update(&mut self, requested: PentestConfigurationInput, at: SystemTime) {
        let sets_resources = sets_aws_resources(&requested);
        let sets_domains = sets_target_domain_ids(&requested);
        if sets_resources {
            self.aws_resources = requested.aws_resources;
        }
        if sets_domains {
            self.target_domain_ids = requested.target_domain_ids;
        }
        self.updated_at = at;
    }

    /// The stored settings as `PentestConfigurationDetails`, the shape a read of
    /// the environment reports them in.
    fn details(&self) -> PentestConfigurationDetails {
        PentestConfigurationDetails {
            aws_resources: self.aws_resources.clone(),
            target_domain_ids: self.target_domain_ids.clone(),
            updated_at: Some(timestamp(self.updated_at)),
        }
    }
}

/// A code environment's stored sources and operating policy.
#[derive(Debug, Clone, Default)]
pub struct CodeConfig {
    pub source_configuration: Option<EnvironmentSourceConfiguration>,
    pub environment_configuration: Option<EnvironmentConfiguration>,
}

impl EnvironmentConfig {
    /// The configuration a create persists.
    ///
    /// `CreateEnvironmentConfiguration` documents that omission "creates a code
    /// environment with the default operating policy and no sources", so an
    /// omitted member — the whole configuration, its `codeConfiguration`, or one
    /// policy member of it — leaves the documented default in the store rather
    /// than nothing.
    fn from_create(requested: Option<CreateEnvironmentConfiguration>, at: SystemTime) -> Self {
        let (requested_code, requested_pentest) = match requested {
            Some(configuration) => (
                configuration.code_configuration,
                configuration.pentest_configuration,
            ),
            None => (None, None),
        };
        let (sources, policy) = match requested_code {
            Some(code) => (code.source_configuration, code.environment_configuration),
            None => (None, None),
        };
        let policy = policy.unwrap_or_default();
        Self {
            code_configuration: Some(CodeConfig {
                source_configuration: sources,
                environment_configuration: Some(EnvironmentConfiguration {
                    network: policy.network,
                    scan_frequency: Some(
                        policy
                            .scan_frequency
                            .unwrap_or_else(|| DEFAULT_SCAN_FREQUENCY.to_string()),
                    ),
                    patch_creation_policy: Some(
                        policy
                            .patch_creation_policy
                            .unwrap_or_else(|| DEFAULT_PATCH_CREATION_POLICY.to_string()),
                    ),
                    focus_mode: Some(
                        policy
                            .focus_mode
                            .unwrap_or_else(|| DEFAULT_FOCUS_MODE.to_string()),
                    ),
                    // `issueBudget` documents no default: "Absent, or
                    // maxIssuesPerScan 0, means no cap", so an omitted budget
                    // stays omitted rather than being materialised as a cap.
                    issue_budget: policy.issue_budget,
                }),
            }),
            // `PentestConfigurationInput` is stored as the create carried it;
            // the create refuses an empty object before reaching here, so a
            // stored pentest configuration always sets at least one member.
            pentest_configuration: requested_pentest
                .map(|pentest| PentestConfig::new(pentest, at)),
        }
    }

    /// Merge the changes an update carries into the stored configuration.
    ///
    /// `UpdateEnvironmentConfiguration` documents the rule at every level:
    /// "Omitted members preserve stored values", and a member the request does
    /// carry replaces the stored one — `s3Sources` replaces the environment's S3
    /// source, `repositorySources` its repository selections, `network` its
    /// network policy, `patchCreationPolicy` and `scanFrequency` their policies,
    /// `focusMode` which findings the environment pursues, and `issueBudget` the
    /// per-scan cap on new issues.
    fn apply_update(&mut self, requested: UpdateEnvironmentConfiguration, at: SystemTime) {
        // `pentestConfiguration` carries its own three-way rule: omission
        // preserves the stored settings, an object setting no member removes
        // them, and an object that sets members replaces exactly those.
        match requested.pentest_configuration {
            None => {}
            Some(pentest) if pentest_configuration_is_empty(&pentest) => {
                self.pentest_configuration = None;
            }
            Some(pentest) => match self.pentest_configuration.as_mut() {
                Some(stored) => stored.apply_update(pentest, at),
                None => self.pentest_configuration = Some(PentestConfig::new(pentest, at)),
            },
        }
        let Some(code) = requested.code_configuration else {
            return;
        };
        let stored = self.code_configuration.get_or_insert_with(CodeConfig::default);
        if let Some(sources) = code.source_configuration {
            let stored_sources = stored
                .source_configuration
                .get_or_insert_with(EnvironmentSourceConfiguration::default);
            if sources.s3_sources.is_some() {
                stored_sources.s3_sources = sources.s3_sources;
            }
            if sources.repository_sources.is_some() {
                stored_sources.repository_sources = sources.repository_sources;
            }
        }
        if let Some(policy) = code.environment_configuration {
            let stored_policy = stored
                .environment_configuration
                .get_or_insert_with(EnvironmentConfiguration::default);
            if policy.network.is_some() {
                stored_policy.network = policy.network;
            }
            if policy.scan_frequency.is_some() {
                stored_policy.scan_frequency = policy.scan_frequency;
            }
            if policy.patch_creation_policy.is_some() {
                stored_policy.patch_creation_policy = policy.patch_creation_policy;
            }
            if policy.focus_mode.is_some() {
                stored_policy.focus_mode = policy.focus_mode;
            }
            if policy.issue_budget.is_some() {
                stored_policy.issue_budget = policy.issue_budget;
            }
        }
    }

    /// The stored configuration as `EnvironmentConfigurationDetails`, the shape
    /// `GetEnvironment` and `UpdateEnvironment` report it in.
    fn details(&self) -> EnvironmentConfigurationDetails {
        EnvironmentConfigurationDetails {
            code_configuration: self.code_configuration.as_ref().map(|code| {
                CodeConfigurationDetails {
                    // Both members report other resources of this service: the
                    // collector `AssociateCollector` attached, and the run
                    // `CreateCodeScan` last started. Neither operation is
                    // implemented, so no stored collector or scan backs either
                    // one and reporting a value here would describe work
                    // nothing performed.
                    collector_details: None,
                    latest_scan: None,
                    source_configuration: code.source_configuration.clone(),
                    environment_configuration: code.environment_configuration.clone(),
                }
            }),
            // Reported only for an environment that has pentest settings:
            // `EnvironmentConfigurationDetails$pentestConfiguration` is
            // "Omitted when the environment has no pentest configuration".
            pentest_configuration: self
                .pentest_configuration
                .as_ref()
                .map(PentestConfig::details),
        }
    }
}

/// One stored environment.
#[derive(Debug, Clone)]
pub struct Environment {
    pub environment_id: String,
    pub environment_arn: String,
    pub name: String,
    pub status: String,
    pub status_message: Option<String>,
    pub status_updated_at: SystemTime,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    pub configuration: EnvironmentConfig,
    /// The tags the environment carries, keyed by tag key. A `BTreeMap` so the
    /// store holds one stable order whatever order a request listed them in.
    pub tags: BTreeMap<String, String>,
}

impl Environment {
    /// The record a create persists: the id it was minted under, the ARN that
    /// id resolves to in the region the request was signed for, the name the
    /// caller gave, and the configuration [`EnvironmentConfig::from_create`]
    /// resolved.
    pub fn new(
        region: &str,
        environment_id: String,
        name: String,
        configuration: Option<CreateEnvironmentConfiguration>,
        tags: Option<HashMap<String, String>>,
        at: SystemTime,
    ) -> Self {
        Self {
            environment_arn: environment_arn(region, &environment_id),
            environment_id,
            name,
            status: ENVIRONMENT_STATUS_ACTIVE.to_string(),
            // Nothing has qualified this environment's status, so it carries no
            // message: `statusMessage` is optional and reports why a status is
            // what it is.
            status_message: None,
            status_updated_at: at,
            created_at: at,
            updated_at: at,
            configuration: EnvironmentConfig::from_create(configuration, at),
            tags: tags.unwrap_or_default().into_iter().collect(),
        }
    }

    /// Write the members an update carries, leaving every member it omits as it
    /// was stored, and record that the environment changed at `at`.
    pub fn apply_update(
        &mut self,
        name: Option<String>,
        configuration: Option<UpdateEnvironmentConfiguration>,
        at: SystemTime,
    ) {
        if let Some(name) = name {
            self.name = name;
        }
        if let Some(configuration) = configuration {
            self.configuration.apply_update(configuration, at);
        }
        self.updated_at = at;
        // The environment is re-validated under its new configuration, so the
        // status is restated as of this call even though ACTIVE is the only
        // status it can hold.
        self.status_updated_at = at;
    }

    /// The tags a response reports: the stored set, or no member at all for an
    /// environment that carries none, rather than an empty map.
    fn tags_output(&self) -> Option<HashMap<String, String>> {
        if self.tags.is_empty() {
            return None;
        }
        Some(
            self.tags
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }

    /// `CreateEnvironment`'s output: the five members the model declares.
    pub fn create_output(&self) -> CreateEnvironmentOutput {
        CreateEnvironmentOutput {
            environment_id: self.environment_id.clone(),
            environment_arn: self.environment_arn.clone(),
            status: self.status.clone(),
            created_at: timestamp(self.created_at),
            tags: self.tags_output(),
        }
    }

    /// `GetEnvironment`'s output: the whole stored record.
    pub fn get_output(&self) -> GetEnvironmentOutput {
        GetEnvironmentOutput {
            environment_id: self.environment_id.clone(),
            environment_arn: self.environment_arn.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            status_message: self.status_message.clone(),
            status_updated_at: timestamp(self.status_updated_at),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            configuration: self.configuration.details(),
            tags: self.tags_output(),
        }
    }

    /// `UpdateEnvironment`'s output: the merged record. The model gives it no
    /// `updatedAt`, so the instant this call wrote is observed through
    /// `GetEnvironment`.
    pub fn update_output(&self) -> UpdateEnvironmentOutput {
        UpdateEnvironmentOutput {
            environment_id: self.environment_id.clone(),
            environment_arn: self.environment_arn.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            status_message: self.status_message.clone(),
            status_updated_at: timestamp(self.status_updated_at),
            created_at: timestamp(self.created_at),
            configuration: self.configuration.details(),
        }
    }

    /// One `ListEnvironments` entry: the five members `EnvironmentListEntry`
    /// declares, every one read out of this record.
    pub fn list_entry(&self) -> EnvironmentListEntry {
        EnvironmentListEntry {
            environment_id: self.environment_id.clone(),
            environment_arn: self.environment_arn.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            created_at: timestamp(self.created_at),
        }
    }
}

impl ComAmazonawsContinuumContinuumcontrolplaneState {
    /// Mint an `environmentId` no stored environment holds.
    ///
    /// The id is derived from the name, the store's own monotonic counter and
    /// the creation instant, so two creates — of the same name or of different
    /// ones — cannot collide, and the loop re-mints rather than overwriting if
    /// one ever did.
    pub fn mint_environment_id(&mut self, name: &str, at: SystemTime) -> String {
        loop {
            self.next_environment_seq = self.next_environment_seq.wrapping_add(1);
            let candidate = derived_id(name, self.next_environment_seq, at);
            if !self.environments.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// One page of the live environments, in `environmentId` order, resuming
    /// after the key a previous page ended on.
    ///
    /// The second member is the `nextToken` for the page after this one, and is
    /// present only while entries remain — a page that exhausted the store ends
    /// the listing.
    pub fn page_environments(
        &self,
        after: Option<&str>,
        page_size: usize,
    ) -> (Vec<EnvironmentListEntry>, Option<String>) {
        let lower = match after {
            Some(key) => Bound::Excluded(key),
            None => Bound::Unbounded,
        };
        let mut items = Vec::new();
        let mut next_token = None;
        let mut last_included: Option<&str> = None;
        for (key, record) in self
            .environments
            .range::<str, _>((lower, Bound::Unbounded))
        {
            if items.len() >= page_size {
                // At least one environment is left over, so hand back a token
                // that resumes exactly where this page ended.
                next_token = last_included
                    .map(|cursor| encode_page_token(&self.page_token_key, cursor));
                break;
            }
            items.push(record.list_entry());
            last_included = Some(key.as_str());
        }
        (items, next_token)
    }
}

/// An `^[a-z0-9]+$` identifier derived from a name, a mint counter and an
/// instant: the workspace's one stable mixing function
/// ([`service_common::stable_hex_id`], SHA-256 over the parts), whose hex output
/// is a subset of the characters `EnvironmentId`'s pattern admits.
fn derived_id(name: &str, counter: u64, at: SystemTime) -> String {
    let nanos = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    ::service_common::stable_hex_id(&[name, &counter.to_string(), &nanos.to_string()])
}
