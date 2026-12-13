// SPDX-License-Identifier: CC0-1.0

//! The ML PROJECT slice of this service's state: the [`Project`] record `CreateProject`
//! writes and `DescribeProject` replays, its bound, the statuses its creation moves
//! through and the template providers it provisions infrastructure from.
//!
//! A project "can contain one or more templates that set up an ML pipeline from training to
//! deploying an approved model" (`CreateProject`), and the project itself is what SageMaker
//! owns: the name it is addressed by, the id and ARN minted for it, the provisioning
//! details the create submitted and the status its provisioning has reached. Keyed by
//! `ProjectName`, which every project operation addresses one by (`DescribeProject`,
//! `UpdateProject` and `DeleteProject` each take that member alone), so the readers resolve
//! exactly what the create stored.
//!
//! # The infrastructure of a project is NOT this service's
//!
//! A `CfnCreateTemplateProvider` names "the Amazon S3 URL of the CloudFormation template"
//! whose stack holds the project's infrastructure resources, and
//! `ServiceCatalogProvisioningDetails` names "the product ID and provisioning artifact ID to
//! provision a service catalog" — so a project's infrastructure is a CloudFormation stack
//! ([`super::project_template`]) or a Service Catalog provisioned product
//! ([`super::project_product`]), and each is stood up THERE, through the owning service's own
//! API. What this record keeps is the handle that service minted, and what a reader reports
//! for it is what that service answers from its own read — never a name, an id or a status
//! composed here.
//!
//! # The status is moved by the CLOCK and by what was provisioned, never by a read
//!
//! `ProjectStatus` starts non-terminal, so its move to a terminal status is owed: the
//! instant the project's own provisioning falls due is stored at create time and
//! [`Project::settle_status`] materialises only what is already due, so a read never
//! changes what a later caller sees. A project is a COMPOSITE: it reaches `CreateCompleted`
//! only once everything it provisions — its template providers' stacks, its provisioned
//! product — has itself come up, and `CreateFailed` when one of them did not.

use super::*;

/// The ARN resource kind a project carries, i.e. the `<kind>` in [`resource_arn`]. Fixed by
/// `ProjectArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:project/[\S]{1,2048}$`), and
/// named once here so the create mints and every reader matches the same ARN.
pub const PROJECT_ARN_KIND: &str = "project";

/// See [`MODEL_QUOTA`]. Bounds the project store the same way, and is what `CreateProject`
/// answers `ResourceLimitExceeded` past.
pub const PROJECT_QUOTA: usize = 1_000;

/// How long after `CreateProject` the clock owes the project's own creation, i.e. the move
/// out of a non-terminal `ProjectStatus`. Same shape as [`DOMAIN_IN_SERVICE_AFTER`]: a
/// caller that describes the project straight after creating it still observes the
/// transient status and whatever that status refuses, one that waits observes the terminal
/// one. Real SageMaker takes minutes; the span is compressed, never zero.
pub const PROJECT_CREATED_AFTER: Duration = Duration::from_secs(3);

/// `ProjectStatus`'s member a project is created in when nothing was submitted to
/// provision for it: the provisioning has been accepted and has not started
/// (`smithy_query(query="shape",shape="ProjectStatus")`).
pub const PROJECT_STATUS_PENDING: &str = "Pending";
/// `ProjectStatus`'s member a project is in while its infrastructure is being stood up.
pub const PROJECT_STATUS_CREATE_IN_PROGRESS: &str = "CreateInProgress";
/// `ProjectStatus`'s terminal member for a creation that succeeded.
pub const PROJECT_STATUS_CREATE_COMPLETED: &str = "CreateCompleted";
/// `ProjectStatus`'s terminal member for a creation that did not.
pub const PROJECT_STATUS_CREATE_FAILED: &str = "CreateFailed";
/// `ProjectStatus`'s member a project is in while `DeleteProject`'s removal of it and of
/// the infrastructure it provisioned is under way.
pub const PROJECT_STATUS_DELETE_IN_PROGRESS: &str = "DeleteInProgress";
/// `ProjectStatus`'s terminal member for a deletion that completed.
pub const PROJECT_STATUS_DELETE_COMPLETED: &str = "DeleteCompleted";
/// `ProjectStatus`'s terminal member for a deletion that did not.
pub const PROJECT_STATUS_DELETE_FAILED: &str = "DeleteFailed";
/// `ProjectStatus`'s member for a change to a project that is under way.
pub const PROJECT_STATUS_UPDATE_IN_PROGRESS: &str = "UpdateInProgress";
/// `ProjectStatus`'s terminal member for a change that completed.
pub const PROJECT_STATUS_UPDATE_COMPLETED: &str = "UpdateCompleted";
/// `ProjectStatus`'s terminal member for a change that did not.
pub const PROJECT_STATUS_UPDATE_FAILED: &str = "UpdateFailed";

/// How long after `DeleteProject` the clock owes the project's own removal, i.e. the move
/// out of `DeleteInProgress`. Same shape as [`PROJECT_CREATED_AFTER`]: a caller that
/// describes the project straight after deleting it still observes the transient status,
/// one that waits observes the terminal one. Real SageMaker takes minutes; the span is
/// compressed, never zero.
pub const PROJECT_DELETED_AFTER: Duration = Duration::from_secs(3);

/// `ProjectType`'s member for "a project that provisions resources from an Amazon Web
/// Services Service Catalog product or from template providers", which is what a create
/// naming either of those asks for.
pub const PROJECT_TYPE_CLASSIC: &str = "CLASSIC";
/// `ProjectType`'s other member: "a project that SageMaker sets up with an Amazon Web
/// Services CodeCommit repository and a leaderboard" — the kind a create that names no
/// product and no template provider asks for.
pub const PROJECT_TYPE_STANDARD: &str = "STANDARD";

/// The entity label the project's not-found sentence names a project by — one word, the way
/// this service spells the resource type for the kinds whose refusal quotes the ARN.
pub const PROJECT_ENTITY: &str = "Project";

/// The most of one failed creation's sentence a project keeps, which is what
/// `ProjectConfigDetails$StatusMessage` can report: that member is modelled
/// `length 0..1024`, and the reason comes from another service's own answer, whose length is
/// that service's rather than this one's.
pub const PROJECT_STATUS_MESSAGE_MAX: usize = 1_024;

/// `reason` as a project's record KEEPS it: within [`PROJECT_STATUS_MESSAGE_MAX`]
/// characters, so what is stored per project is bounded whatever another service answered.
pub fn recorded_failure_reason(reason: String) -> String {
    match reason.char_indices().nth(PROJECT_STATUS_MESSAGE_MAX) {
        Some((end, _)) => reason[..end].to_string(),
        None => reason,
    }
}

/// The prefix the id SageMaker mints for a project carries, followed by
/// [`PROJECT_ID_DIGITS`] of an opaque id: the `p-…` form `ProjectId` is reported in, inside
/// its modelled `length 1..20` and `^[a-zA-Z0-9](-*[a-zA-Z0-9])*$` for every id minted.
pub const PROJECT_ID_PREFIX: &str = "p-";

/// How many digits of [`mint_opaque_resource_id`] a project id carries (see
/// [`PROJECT_ID_PREFIX`]).
pub const PROJECT_ID_DIGITS: usize = 12;

/// Mint the `ProjectId` SageMaker assigns a project: [`PROJECT_ID_PREFIX`] and
/// [`PROJECT_ID_DIGITS`] hex digits of this crate's one opaque-id mint.
///
/// The caller never supplies it — no input member carries a project id — so it is the
/// server's to generate and is derived from nothing in the request.
pub fn mint_project_id() -> String {
    let minted: String = mint_opaque_resource_id()
        .chars()
        .take(PROJECT_ID_DIGITS)
        .collect();
    format!("{PROJECT_ID_PREFIX}{minted}")
}

/// How this service states that the account already holds a project under the
/// `ProjectName` a create submitted: `Project already exists: ` and the ARN of the project
/// that holds the name, which is the identifier a successful create would have answered
/// with.
///
/// Stated once here so every write that takes a `ProjectName` words the one fact the same
/// way, and the ARN is the STORED project's, so the same conflict reads the same however
/// the second caller signed.
pub fn project_already_exists(stored_arn: &str) -> String {
    format!("Project already exists: {stored_arn}")
}

/// How this service states that the project a delete names cannot be taken away in the
/// status it is in: the project's ARN and the status the record carries.
///
/// Stated once here beside the other project refusals, so the writers of this resource
/// cannot word the one fact differently — the way the cluster family words its own.
pub fn project_not_deletable(arn: &str, status: &str) -> String {
    format!("Project \"{arn}\" cannot be deleted while it is in {status} status.")
}

/// How every operation that cannot resolve the project a request names states it: the
/// `does not exist.` sentence over the project's ARN — UNQUOTED, as the recorded refusal
/// words a project's ([`entity_does_not_exist`]) — resolved from the requested `ProjectName`
/// against the Region the request signed for.
///
/// Stated once here so the readers and the writers of this resource cannot word the one
/// fact differently.
pub fn project_not_found(region: &str, project_name: &str) -> String {
    entity_does_not_exist(
        PROJECT_ENTITY,
        &resource_arn(region, PROJECT_ARN_KIND, project_name),
    )
}

/// How far along the infrastructure a project provisions is — its template providers'
/// CloudFormation stacks ([`super::project_template::stacks_progress`]) and its Service
/// Catalog provisioned product ([`super::project_product::product_progress`]) — which is
/// what decides the terminal status the project settles into
/// ([`Project::settle_status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvisioningProgress {
    /// Everything the project provisions is up — including the vacuous case of a project
    /// that provisions nothing, which waits on nothing.
    Ready,
    /// At least one thing is still coming up, or nothing is known about it yet: no evidence
    /// either way, so the project is not moved.
    InFlight,
    /// At least one thing will not come up.
    Failed,
}

impl ProvisioningProgress {
    /// How far along a project is that provisions BOTH of these: one thing that will not
    /// come up decides the whole project, and anything unsettled holds it.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Failed, _) | (_, Self::Failed) => Self::Failed,
            (Self::InFlight, _) | (_, Self::InFlight) => Self::InFlight,
            (Self::Ready, Self::Ready) => Self::Ready,
        }
    }
}

/// One CloudFormation stack a project's template provider stands up, as this record keeps
/// the handle to it: both members are CloudFormation's own answer to the create
/// ([`super::project_template::create_template_provider_stack`]), never values composed
/// here.
#[derive(Debug, Clone)]
pub struct ProvisionedStack {
    /// The `StackName` the stack was created under.
    pub name: String,
    /// The `StackId` CloudFormation minted for it, which is the handle every later read of
    /// that stack uses.
    pub id: String,
}

/// One template provider of a project, as the `CreateProject` that named it recorded it.
///
/// The three configuration members are the request's own (`CfnCreateTemplateProvider`), so
/// `DescribeProject` replays exactly what the create carried; `parameters` is held as a
/// list rather than an `Option` of one, because the provider reports the parameter set it
/// holds and a provider created with none holds the empty set.
#[derive(Debug, Clone)]
pub struct ProjectTemplateProvider {
    pub template_name: String,
    pub template_url: String,
    pub role_arn: Option<String>,
    pub parameters: Vec<crate::ops::types::CfnStackParameter>,
    /// The stack CloudFormation stood up for this provider, or `None` where no stack was
    /// created at all — in which case the provider reports no `StackDetail`, because a
    /// stack this emulator did not create is one no client flow could follow.
    pub stack: Option<ProvisionedStack>,
}

impl ProjectTemplateProvider {
    /// The provider one `CfnCreateTemplateProvider` of a create asks for, before anything
    /// has been provisioned for it.
    pub fn requested(requested: &crate::ops::types::CfnCreateTemplateProvider) -> Self {
        Self {
            template_name: requested.template_name.clone(),
            template_url: requested.template_url.clone(),
            role_arn: requested.role_arn.clone(),
            parameters: requested
                .parameters
                .iter()
                .flatten()
                .map(|parameter| crate::ops::types::CfnStackParameter {
                    key: parameter.key.clone(),
                    value: parameter.value.clone(),
                })
                .collect(),
            stack: None,
        }
    }

    /// This provider as `DescribeProject` reports it, with `report` the answer
    /// CloudFormation gave about its stack.
    ///
    /// `StackDetail` is reported only for a stack CloudFormation ANSWERED about: its
    /// `StatusMessage` is that answer, so a detail reported without one would be a claim
    /// about a stack nothing confirmed.
    pub fn detail(
        &self,
        report: Option<&super::project_template::StackReport>,
    ) -> crate::ops::types::TemplateProviderDetail {
        crate::ops::types::TemplateProviderDetail {
            cfn_template_provider_detail: Some(crate::ops::types::CfnTemplateProviderDetail {
                template_name: self.template_name.clone(),
                template_url: self.template_url.clone(),
                role_arn: self.role_arn.clone(),
                parameters: Some(self.parameters.clone()),
                stack_detail: self.stack.as_ref().zip(report).map(|(stack, report)| {
                    crate::ops::types::CfnStackDetail {
                        name: Some(stack.name.clone()),
                        id: Some(stack.id.clone()),
                        status_message: report.status_message(),
                    }
                }),
            }),
        }
    }
}

/// A project created by `CreateProject`, as `DescribeProject` replays it.
///
/// `created_due_at` is the instant the clock owes the project's own creation; it is stored,
/// never slept on, and materialised by whichever reporting call first runs at or after it
/// ([`Project::settle_status`]).
///
/// `created_by` is the identity that signed the create, recorded once so every later read
/// reports the one that actually created the project. `tags` is stored so a later
/// `ListTags` reports what the create carried: `DescribeProject` models no tag member, so
/// the tag operations are the readers that surface it.
#[derive(Debug, Clone)]
pub struct Project {
    pub name: String,
    pub arn: String,
    pub id: String,
    pub description: Option<String>,
    pub service_catalog_provisioning_details:
        Option<crate::ops::types::ServiceCatalogProvisioningDetails>,
    /// The product Service Catalog provisioned for this project, or `None` where none was
    /// provisioned at all — in which case the project reports no
    /// `ServiceCatalogProvisionedProductDetails`, because a product this emulator did not
    /// launch is one no client flow could follow.
    pub provisioned_product: Option<super::project_product::ProvisionedProduct>,
    pub template_providers: Vec<ProjectTemplateProvider>,
    pub project_config: Option<crate::ops::types::ProjectConfig>,
    /// The CodeCommit repository a `STANDARD` project's code lives in, as that service
    /// answered for it ([`super::project_repository`]), or `None` for a project that has
    /// none — a `CLASSIC` one, and one whose repository this emulator could not set up.
    pub repository: Option<super::project_repository::ProjectRepository>,
    /// Why creating this project failed, as `ProjectConfigDetails$StatusMessage` reports it
    /// ("why creating the project failed. Set only when creation fails"): the sentence the
    /// service that would not stand the project's infrastructure up answered, within
    /// [`PROJECT_STATUS_MESSAGE_MAX`]. `None` for a creation that did not fail.
    pub creation_failure_reason: Option<String>,
    pub project_type: String,
    pub status: String,
    pub created_by: crate::ops::types::UserContext,
    pub last_modified_by: crate::ops::types::UserContext,
    pub tags: Vec<Tag>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub created_due_at: SystemTime,
    /// The instant the clock owes this project's REMOVAL, set by [`Project::begin_deletion`];
    /// `None` while no `DeleteProject` has asked for one. While it is set the project is on
    /// its way out ([`Project::is_deleting`]) and its status is the delete phase's, the way
    /// [`Space::removal_due_at`] carries the same fact for a Studio space.
    ///
    /// The record is KEPT past it: `ProjectStatus` carries the terminal `DeleteCompleted`
    /// and SageMaker answers `DescribeProject` for a deleted project with it, so a caller
    /// waiting on the deletion reads the outcome rather than a resource that vanished.
    pub deletion_due_at: Option<SystemTime>,
}

impl Project {
    /// The `ProjectType` a create asks for: `CLASSIC` for one that provisions from a
    /// Service Catalog product or from template providers, and `STANDARD` — the kind
    /// SageMaker sets up itself — for one that names neither.
    pub fn requested_type(
        service_catalog_provisioning_details: Option<
            &crate::ops::types::ServiceCatalogProvisioningDetails,
        >,
        template_providers: &[ProjectTemplateProvider],
    ) -> &'static str {
        if service_catalog_provisioning_details.is_some() || !template_providers.is_empty() {
            PROJECT_TYPE_CLASSIC
        } else {
            PROJECT_TYPE_STANDARD
        }
    }

    /// Whether this project's creation has already settled, i.e. its status is one of
    /// `ProjectStatus`'s terminal members for a create.
    pub fn creation_settled(&self) -> bool {
        self.status == PROJECT_STATUS_CREATE_COMPLETED || self.status == PROJECT_STATUS_CREATE_FAILED
    }

    /// Whether a `DeleteProject` has asked for this project's removal, i.e. it is in the
    /// delete phase of `ProjectStatus` and the name it holds is on its way out.
    pub fn is_deleting(&self) -> bool {
        self.deletion_due_at.is_some()
    }

    /// Whether this project's deletion has already settled, i.e. its status is one of
    /// `ProjectStatus`'s terminal members for a delete.
    pub fn deletion_settled(&self) -> bool {
        self.status == PROJECT_STATUS_DELETE_COMPLETED || self.status == PROJECT_STATUS_DELETE_FAILED
    }

    /// Whether this project's deletion is DONE, i.e. the removal completed and the project
    /// no longer holds its name: a create may take the name again from there, which is the
    /// clean slate a deleted project leaves behind.
    pub fn released(&self) -> bool {
        self.status == PROJECT_STATUS_DELETE_COMPLETED
    }

    /// Start the removal `DeleteProject` asked for: the project reports `DeleteInProgress`,
    /// and the clock owes its removal [`PROJECT_DELETED_AFTER`] later — stored as an
    /// instant and never slept on. `failed` is why the teardown of the project's
    /// infrastructure was not submitted, which settles the deletion as `DeleteFailed`
    /// straight away: what the project provisioned is still standing, so the deletion did
    /// not happen.
    ///
    /// The record is NOT dropped: `ProjectStatus` carries `DeleteInProgress` and
    /// `DeleteCompleted`, so both are observable, and the transition is a change to the
    /// project, so it moves `last_modified_time` too.
    pub fn begin_deletion(&mut self, now: SystemTime, failed: bool) {
        self.status = if failed {
            PROJECT_STATUS_DELETE_FAILED.to_string()
        } else {
            PROJECT_STATUS_DELETE_IN_PROGRESS.to_string()
        };
        self.last_modified_time = now;
        self.deletion_due_at = Some(now + PROJECT_DELETED_AFTER);
    }

    /// Materialise the terminal `ProjectStatus` the clock, and the resources this project
    /// provisions, already owe it — whichever phase of its lifecycle the project is in: its
    /// creation ([`Project::settle_status`]) until a `DeleteProject` asks for its removal,
    /// and that removal ([`Project::settle_deletion`]) from then on.
    ///
    /// `stacks` is what CloudFormation answered about each of its template providers' stacks
    /// and `product` what Service Catalog answered about its provisioned product, in both
    /// phases: the project is a COMPOSITE, so it settles only once the resources it stood up
    /// have themselves come up — or, under a deletion, once they are themselves gone.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle(
        &mut self,
        now: SystemTime,
        stacks: &[Option<super::project_template::StackReport>],
        product: Option<&super::project_product::ProductReport>,
    ) -> bool {
        if self.is_deleting() {
            let progress = super::project_template::stacks_teardown_progress(stacks).and(
                match &self.provisioned_product {
                    // A project that launched no product has none to terminate.
                    None => ProvisioningProgress::Ready,
                    Some(_) => super::project_product::product_teardown_progress(product),
                },
            );
            return self.settle_deletion(now, progress);
        }
        let progress =
            super::project_template::stacks_progress(stacks).and(match &self.provisioned_product {
                // A project that launched no product waits on none; one that launched a
                // product waits on what Service Catalog says about it.
                None => ProvisioningProgress::Ready,
                Some(_) => super::project_product::product_progress(product),
            });
        self.settle_status(now, progress)
    }

    /// Materialise the terminal `ProjectStatus` of a DELETION the clock and the teardown of
    /// this project's infrastructure already owe it, the way [`Project::settle_status`] does
    /// for its creation: the removal was due at `deletion_due_at` whether or not anybody
    /// described the project, and the resources it provisioned reached their own statuses
    /// whether or not this call read them, so the observer makes no difference to the
    /// result.
    ///
    /// A project whose infrastructure could not be taken away is `DeleteFailed`: what it
    /// provisioned is still standing, so its deletion did not succeed.
    pub fn settle_deletion(&mut self, now: SystemTime, progress: ProvisioningProgress) -> bool {
        let Some(due) = self.deletion_due_at else {
            return false;
        };
        if self.deletion_settled() {
            return false;
        }
        match progress {
            ProvisioningProgress::Failed => {
                self.status = PROJECT_STATUS_DELETE_FAILED.to_string();
                // The instant this service could first tell: the failure is another
                // service's, whose own instant it does not carry, and it is written once —
                // the status is terminal afterwards.
                self.last_modified_time = now;
                true
            }
            ProvisioningProgress::Ready if now >= due => {
                self.status = PROJECT_STATUS_DELETE_COMPLETED.to_string();
                // The instant the removal fell due, rather than "now": the transition was
                // owed then, so two readers arriving at different times report the same
                // instant for it.
                self.last_modified_time = due;
                true
            }
            _ => false,
        }
    }

    /// Materialise the terminal `ProjectStatus` the clock, and the stacks this project's
    /// template providers stand up, already owe it — the way [`Endpoint::settle_status`]
    /// does for an endpoint.
    ///
    /// The creation was due at `created_due_at` whether or not anybody described the
    /// project, and the stacks reached their own statuses whether or not this call read
    /// them, so the observer makes no difference to the result. A project whose stack did
    /// not come up is `CreateFailed`: the infrastructure the project was created to
    /// provision is not there, so its creation did not succeed.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(
        &mut self,
        now: SystemTime,
        progress: ProvisioningProgress,
    ) -> bool {
        if self.creation_settled() {
            return false;
        }
        match progress {
            ProvisioningProgress::Failed => {
                self.status = PROJECT_STATUS_CREATE_FAILED.to_string();
                // The instant this service could first tell: the failure is another
                // service's, whose own instant it does not carry, and it is written once —
                // the status is terminal afterwards — so every later reader reports the
                // same instant for it.
                self.last_modified_time = now;
                true
            }
            ProvisioningProgress::Ready if now >= self.created_due_at => {
                self.status = PROJECT_STATUS_CREATE_COMPLETED.to_string();
                // The instant the project's own creation fell due, rather than "now": the
                // transition was owed then, so two readers arriving at different times
                // report the same instant for it.
                self.last_modified_time = self.created_due_at;
                true
            }
            _ => false,
        }
    }

    /// This project's `ServiceCatalogProvisionedProductDetails`, with `report` the answer
    /// Service Catalog gave about its provisioned product.
    ///
    /// Reported only for a product Service Catalog ANSWERED about: the member's
    /// `ProvisionedProductStatusMessage` is "the current status of the product", so a detail
    /// reported without one would be a claim about a product nothing confirmed.
    pub fn provisioned_product_details(
        &self,
        report: Option<&super::project_product::ProductReport>,
    ) -> Option<crate::ops::types::ServiceCatalogProvisionedProductDetails> {
        let (product, report) = self.provisioned_product.as_ref().zip(report)?;
        Some(crate::ops::types::ServiceCatalogProvisionedProductDetails {
            provisioned_product_id: Some(product.id.clone()),
            provisioned_product_status_message: Some(report.status.clone()),
        })
    }

    /// This project's `ProjectConfigDetails`, i.e. the configuration of a `STANDARD`
    /// project as the create carried it, with what SageMaker set up for it — or `None` for a
    /// project that has no configuration and no repository, which is every `CLASSIC` one.
    ///
    /// `RepositoryUrl` is "the HTTPS clone URL of the project's source code repository": the
    /// URL CodeCommit announced for the repository this project's creation set up, and absent
    /// for a project that has none. `StatusMessage` is "why creating the project failed. Set
    /// only when creation fails", so it carries the reason exactly when the creation failed.
    pub fn project_config_details(&self) -> Option<crate::ops::types::ProjectConfigDetails> {
        if self.project_config.is_none() && self.repository.is_none() {
            return None;
        }
        let config = self.project_config.clone().unwrap_or_default();
        Some(crate::ops::types::ProjectConfigDetails {
            repository_config: config.repository_config,
            repository_url: self
                .repository
                .as_ref()
                .map(|repository| repository.clone_url.clone()),
            leaderboard_arn: config.leaderboard_arn,
            status_message: self
                .creation_failure_reason
                .clone()
                .filter(|_| self.status == PROJECT_STATUS_CREATE_FAILED),
        })
    }

    /// This project's `TemplateProviderDetails`, with `reports` CloudFormation's answers
    /// about the stacks, one per provider in the same order.
    ///
    /// `None` for a project created with no template provider at all: the modelled list is
    /// `length 1..1`, so an empty list is not a value the member takes — the project simply
    /// has no providers to report.
    pub fn template_provider_details(
        &self,
        reports: &[Option<super::project_template::StackReport>],
    ) -> Option<Vec<crate::ops::types::TemplateProviderDetail>> {
        if self.template_providers.is_empty() {
            return None;
        }
        Some(
            self.template_providers
                .iter()
                .enumerate()
                .map(|(index, provider)| provider.detail(reports.get(index).and_then(Option::as_ref)))
                .collect(),
        )
    }

    /// The stacks this project's template providers stand up, in provider order: the handle
    /// to each one, or `None` for a provider that has no stack.
    pub fn provisioned_stacks(&self) -> Vec<Option<ProvisionedStack>> {
        self.template_providers
            .iter()
            .map(|provider| provider.stack.clone())
            .collect()
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another project fits, i.e. the store is below [`PROJECT_QUOTA`]. A second
    /// inherent `impl` block, beside this slice's own types rather than in the one in
    /// `state.rs`.
    pub fn projects_below_quota(&self) -> bool {
        self.projects.len() < PROJECT_QUOTA
    }
}

/// Materialise the terminal `ProjectStatus` of a DELETION the clock and the project's own
/// teardown already owe the project `project_name`, for a WRITER that has to know whether
/// the name is still held ([`Project::released`]).
///
/// The same settle `DescribeProject` makes, from the same reads of the services that own
/// what the project provisioned, so what a name is answered with does not depend on who read
/// it last: a caller that deletes a project, waits, and then creates under the same name
/// without describing it in between is answered exactly as one that described it.
///
/// Only a project with a removal still outstanding is asked about at all, so the hop is made
/// only where it can change the answer. Call it with NO state guard held — it awaits.
pub async fn settle_project_deletion(
    state: &::engine::ServiceState<ComAmazonawsSagemakerSagemakerState>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    project_name: &str,
) {
    let outstanding = {
        let store = state.lock();
        store
            .projects
            .get(project_name)
            .filter(|project| project.is_deleting() && !project.deletion_settled())
            .map(|project| {
                (
                    project.provisioned_stacks(),
                    project.provisioned_product.clone(),
                )
            })
    };
    let Some((stacks, product)) = outstanding else {
        return;
    };
    let reports = super::project_template::stack_reports(ctx, region, &stacks).await;
    let report = super::project_product::product_report(ctx, region, product.as_ref()).await;
    if let Some(project) = state.lock().projects.get_mut(project_name) {
        project.settle(SystemTime::now(), &reports, report.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One project to drive the lifecycle transitions over, created at `now` with nothing
    /// provisioned for it.
    fn project_at(now: SystemTime) -> Project {
        Project {
            name: "lifecycle".to_string(),
            arn: "arn:aws:sagemaker:us-east-1:000000000000:project/lifecycle".to_string(),
            id: "p-0123456789ab".to_string(),
            description: None,
            service_catalog_provisioning_details: None,
            provisioned_product: None,
            template_providers: Vec::new(),
            project_config: None,
            repository: None,
            creation_failure_reason: None,
            project_type: PROJECT_TYPE_STANDARD.to_string(),
            status: PROJECT_STATUS_CREATE_IN_PROGRESS.to_string(),
            created_by: crate::ops::types::UserContext::default(),
            last_modified_by: crate::ops::types::UserContext::default(),
            tags: Vec::new(),
            creation_time: now,
            last_modified_time: now,
            created_due_at: now + PROJECT_CREATED_AFTER,
            deletion_due_at: None,
        }
    }

    /// RULE: a deletion moves the project to `DeleteInProgress` and then, once the clock has
    /// made the removal due AND what the project provisioned is itself gone, to the terminal
    /// `DeleteCompleted` — `DeleteFailed` when that infrastructure is still standing — and a
    /// terminal status is never moved again.
    ///
    /// The rows differ along what the rule generalises over: how far along the teardown is
    /// and whether the clock has made the removal due.
    #[test]
    fn a_deletion_settles_on_the_clock_and_on_the_teardown() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let due = now + PROJECT_DELETED_AFTER;
        let cases: [(&str, SystemTime, ProvisioningProgress, &str); 5] = [
            (
                "nothing torn down yet",
                now,
                ProvisioningProgress::InFlight,
                PROJECT_STATUS_DELETE_IN_PROGRESS,
            ),
            (
                "gone before the removal is due",
                now,
                ProvisioningProgress::Ready,
                PROJECT_STATUS_DELETE_IN_PROGRESS,
            ),
            (
                "due but still standing",
                due,
                ProvisioningProgress::InFlight,
                PROJECT_STATUS_DELETE_IN_PROGRESS,
            ),
            (
                "due and gone",
                due,
                ProvisioningProgress::Ready,
                PROJECT_STATUS_DELETE_COMPLETED,
            ),
            (
                "a teardown that failed",
                now,
                ProvisioningProgress::Failed,
                PROJECT_STATUS_DELETE_FAILED,
            ),
        ];
        for (case, at, progress, expected) in cases {
            let mut project = project_at(now);
            project.status = PROJECT_STATUS_CREATE_COMPLETED.to_string();
            project.begin_deletion(now, false);
            assert!(
                project.status == PROJECT_STATUS_DELETE_IN_PROGRESS && project.is_deleting(),
                "case {case:?}: expected {PROJECT_STATUS_DELETE_IN_PROGRESS} once the deletion \
                 started, got {}",
                project.status
            );
            project.settle_deletion(at, progress);
            assert!(
                project.status == expected,
                "case {case:?}: expected {expected}, got {}",
                project.status
            );
            // A status the deletion already settled on is not moved again, whatever a later
            // reader finds.
            if project.deletion_settled() {
                let moved = project
                    .settle_deletion(due + PROJECT_DELETED_AFTER, ProvisioningProgress::Failed);
                assert!(
                    !moved && project.status == expected,
                    "case {case:?}: expected the terminal {expected} to stand, got {} (moved \
                     {moved})",
                    project.status
                );
            }
        }
    }

    /// RULE: a deletion whose teardown could not even be submitted is `DeleteFailed` from
    /// the start — what the project provisioned is still standing — and the project is gone
    /// for a writer only once the removal COMPLETED, which is when its name is free again.
    #[test]
    fn a_deletion_nothing_could_submit_fails_at_once() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut project = project_at(now);
        project.begin_deletion(now, true);
        assert!(
            project.status == PROJECT_STATUS_DELETE_FAILED,
            "expected {PROJECT_STATUS_DELETE_FAILED} for a teardown nothing submitted, got {}",
            project.status
        );
        assert!(
            project.is_deleting() && !project.released(),
            "expected a project on its way out that still holds its name, got {}",
            project.status
        );
        let mut completed = project_at(now);
        completed.begin_deletion(now, false);
        completed.settle_deletion(now + PROJECT_DELETED_AFTER, ProvisioningProgress::Ready);
        assert!(
            completed.released(),
            "expected the name of a completed deletion to be free, got {}",
            completed.status
        );
    }

    /// RULE: a minted `ProjectId` is inside `ProjectId`'s modelled shape — `length 1..20`
    /// and `^[a-zA-Z0-9](-*[a-zA-Z0-9])*$` — and no two mints collide.
    #[test]
    fn a_minted_project_id_has_the_modelled_shape() {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for ordinal in 0..32 {
            let id = mint_project_id();
            assert!(
                !id.is_empty() && id.len() <= 20,
                "case {ordinal}: expected an id of 1..20 characters, got {} in {id:?}",
                id.len()
            );
            let first = id.chars().next().expect("a non-empty id");
            assert!(
                first.is_ascii_alphanumeric(),
                "case {ordinal}: expected an alphanumeric first character, got {id:?}"
            );
            assert!(
                id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    && !id.ends_with('-')
                    && !id.contains("--"),
                "case {ordinal}: expected an id the modelled pattern admits, got {id:?}"
            );
            assert!(
                seen.insert(id.clone()),
                "case {ordinal}: expected an id no earlier mint answered, got {id:?}"
            );
        }
    }

    /// RULE: the `ProjectType` of a create is `CLASSIC` when it provisions from a Service
    /// Catalog product or from template providers, and `STANDARD` when it names neither.
    #[test]
    fn the_project_type_follows_what_the_create_provisions_from() {
        let product = crate::ops::types::ServiceCatalogProvisioningDetails {
            product_id: "prod-0123456789".to_string(),
            ..crate::ops::types::ServiceCatalogProvisioningDetails::default()
        };
        let provider = ProjectTemplateProvider::requested(
            &crate::ops::types::CfnCreateTemplateProvider {
                template_name: "infra".to_string(),
                template_url: "https://bucket.s3.us-east-1.amazonaws.com/template.yaml"
                    .to_string(),
                role_arn: None,
                parameters: None,
            },
        );
        let cases: [(&str, Option<&crate::ops::types::ServiceCatalogProvisioningDetails>, Vec<ProjectTemplateProvider>, &str); 4] = [
            ("neither", None, Vec::new(), PROJECT_TYPE_STANDARD),
            ("product", Some(&product), Vec::new(), PROJECT_TYPE_CLASSIC),
            ("template provider", None, vec![provider.clone()], PROJECT_TYPE_CLASSIC),
            ("both", Some(&product), vec![provider], PROJECT_TYPE_CLASSIC),
        ];
        for (case, product, providers, expected) in cases {
            let answered = Project::requested_type(product, &providers);
            assert!(
                answered == expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }
}
