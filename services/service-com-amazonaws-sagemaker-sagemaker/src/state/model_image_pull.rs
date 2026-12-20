// SPDX-License-Identifier: CC0-1.0

//! The ONE question a HOSTING registration asks about each container image it is registered
//! around: is that image really in the Amazon ECR repository the path names, and may the
//! registration's execution role pull it?
//!
//! A model's containers are PULLED when the model is deployed — `ContainerDefinition$Image` is
//! "the path where inference code is stored … in the Amazon EC2 Container Registry"
//! (`smithy_query(query="shape",shape="ContainerDefinition")`) — and that pull is made as the
//! `ExecutionRoleArn` the registration names, the role SageMaker "can assume to access model
//! artifacts and docker image for deployment"
//! (`smithy_query(query="operation",operation="CreateModel")`). So a registration resolves the
//! pull BEFORE it stores anything, exactly as it resolves the model data the same role reads
//! ([`super::s3_access`]): an image the registry answers to nothing for, and one the documents
//! in force withhold the pull of, back no deployable model at all.
//!
//! # Only what the REGISTRY and the documents ANSWERED refuses
//!
//! Amazon ECR is another service's registry, and the question is put to it rather than guessed:
//! the path is resolved by that registry's own reading of a pull reference
//! ([`super::image_digest::reference_in_this_registry`]) and answered out of its own store
//! ([`ecr_store::registry_pull::resolve_repository_pull`], the read a control plane asks before
//! any pull is made). Four answers, and only two of them refuse:
//!
//! * the repository HOLDS nothing the reference names — the registry answered about the image,
//!   so the registration is refused as an image that could not be found;
//! * the repository holds it and no policy in force on the role permits the repository-scoped
//!   calls a pull makes — the role's own identity-based documents and the repository's own
//!   resource-based policy, with an explicit `Deny` in either winning over every `Allow` — so
//!   the registration is refused as a pull that role may not make;
//! * the repository holds it and nothing withholds the pull: the image is there to deploy;
//! * the registry states NOTHING about the image — a path addressing another account's
//!   registry or no Amazon ECR registry at all, a repository this registry does not hold (an
//!   image AWS publishes from one of its own accounts, or one a push has yet to create), or an
//!   engine carrying no registry to ask. Nothing is withheld on evidence this emulator does not
//!   have, so such a path refuses nothing — the same rule every other gate in this tree keeps,
//!   and what lets a registration name an image no registry here was ever asked to hold.
//!
//! A registration that names NO execution role assumes none, so there is no principal for a
//! policy to be read against and only the first answer is left to refuse.
//!
//! What this does NOT decide: the FORM of the path (`super::container_image`), which registry a
//! path addresses for a model-package registration (`super::image_pull`), and the digest the
//! reference resolves to (`super::image_digest`).
//!
//! A READ: the registry is only consulted, so resolving an image changes nothing a later caller
//! sees. Nothing here holds this service's store guard.

use ::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state as ecr_store;
use ecr_store::registry_pull::{PullPrincipal, RepositoryPull};

use super::image_digest::reference_in_this_registry;

/// Why one container image of a registration backs no deployable model, with the image path AS
/// THE REQUEST WROTE IT.
///
/// Two conditions, because a caller is told different things about them: an image the registry
/// holding its repository answers to nothing for, and one the role may not pull (see the module
/// docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpullableContainerImage<'request> {
    /// The repository is in this registry and holds nothing the reference names.
    NotFound {
        /// The image path, as the request wrote it.
        image: &'request str,
    },
    /// The repository holds the image and no document in force permits this role the pull.
    NotAuthorized {
        /// The image path, as the request wrote it.
        image: &'request str,
        /// The execution role the pull would be made as, as the request wrote it.
        role_arn: &'request str,
    },
}

impl UnpullableContainerImage<'_> {
    /// The sentence SageMaker refuses this image with ([`requested_image_not_found`],
    /// [`role_cannot_pull_image`]).
    #[must_use]
    pub fn refusal(&self) -> String {
        match self {
            Self::NotFound { image } => requested_image_not_found(image),
            Self::NotAuthorized { image, role_arn } => role_cannot_pull_image(role_arn, image),
        }
    }
}

/// The FIRST of `images` this emulator's own Amazon ECR answers cannot be pulled as `role_arn`,
/// as the request wrote it, and WHY — and `None` when it answers that about none of them.
///
/// This is the question a hosting registration asks about every container image it would
/// deploy, in the order the request carries them, so the refusal names the same image whichever
/// others the request also carries. A path repeated by two containers is asked about once.
///
/// `role_arn` is the execution role the pull would be made as, and `None` a registration that
/// names none — which states nothing for a policy to be read against (see the module docs).
#[must_use]
pub fn first_unpullable_container_image<'request, Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    role_arn: Option<&'request str>,
    images: impl IntoIterator<Item = &'request str>,
) -> Option<UnpullableContainerImage<'request>> {
    let principal = role_arn.map(PullPrincipal::of_role);
    let mut asked = ::std::collections::BTreeSet::new();
    for image in images {
        if !asked.insert(image) {
            continue;
        }
        let Some(reference) = reference_in_this_registry(engine, ctx, image) else {
            continue;
        };
        match ecr_store::registry_pull::resolve_repository_pull(engine, &reference, principal) {
            Some(RepositoryPull::NoImage) => {
                return Some(UnpullableContainerImage::NotFound { image })
            }
            Some(RepositoryPull::NotAuthorized { .. }) => {
                // The variant is only reached for a pull decided against a principal, so a
                // registration naming no role never answers it.
                if let Some(role_arn) = role_arn {
                    return Some(UnpullableContainerImage::NotAuthorized { image, role_arn });
                }
            }
            // The registry holds the image, holds no repository to answer about it, or is not
            // there to ask: nothing is withheld on any of those.
            Some(RepositoryPull::Pullable { .. } | RepositoryPull::NoRepository) | None => {}
        }
    }
    None
}

/// How SageMaker words a container image the Amazon ECR repository holding it answers to
/// nothing for: the image path the request named, verbatim.
#[must_use]
pub fn requested_image_not_found(image: &str) -> String {
    format!("Requested image {image} not found.")
}

/// How SageMaker words a container image the execution role may not pull: the role the
/// registration named, the image it named, and the two things that have to hold for the pull to
/// be made.
#[must_use]
pub fn role_cannot_pull_image(role_arn: &str, image: &str) -> String {
    format!(
        "Role {role_arn} cannot pull {image}. Ensure that the role exists and the image was \
         granted pull permission."
    )
}
