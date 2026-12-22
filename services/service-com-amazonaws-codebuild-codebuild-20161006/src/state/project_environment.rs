// SPDX-License-Identifier: CC0-1.0

//! What a build ENVIRONMENT has to be before a project is stored with it or a build is
//! started on it: the rules a [`ProjectEnvironment`] satisfies, stated once for every
//! operation that SETS one.
//!
//! Two rules live here, both about members the model leaves to the service to judge:
//!
//! * the IMAGE the environment names has to be an image reference a registry could serve.
//!   `ProjectEnvironment$image` is "the image tag or image digest that identifies the Docker
//!   image to use for this build project", written "`<registry>/<repository>:<tag>`" for a
//!   tag and "`<registry>/<repository>@<digest>`" for a digest, whose example digest is
//!   `sha256:` followed by sixty-four hex characters. The member targets `NonEmptyString`,
//!   so any text past one character reaches a handler and the form is this service's to
//!   check ([`environment_image_violation`]);
//! * the COMPUTE the environment runs on has to be compute that environment can have. An
//!   environment attached to no fleet runs on ON-DEMAND machines, and the compute whose
//!   machine is described by attributes rather than named by the compute type itself
//!   ([`super::COMPUTE_TYPES_NEEDING_CONFIGURATION`]) is reserved-capacity compute: a fleet
//!   holds it, an on-demand environment cannot, and neither can it carry the
//!   `computeConfiguration` that describes such a machine
//!   ([`environment_compute_violation`]).
//!
//! Both are questions about the environment ALONE, so they are asked wherever one is
//! configured — the project a create or an update stores, and the environment a build is
//! started with once its `*Override` members have been applied — before any state is
//! written. [`project_environment_violation`] is the two of them in the order a request is
//! judged in.

use super::ProjectEnvironment;

/// What CodeBuild states as the reason the image an environment names is not an image
/// reference, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error: it
/// names the characters an image reference is written with and quotes nothing of the
/// request, so every such refusal reads the same and a client can key on it.
pub const INVALID_IMAGE_NAME_MESSAGE: &str = "Invalid characters found in the image name. Only \
                                              alphanumeric characters, hyphens, underscores, \
                                              colons, periods, forward slashes, the at symbols \
                                              and number signs are supported";

/// The punctuation an image reference is written with, beside the alphanumeric characters —
/// the set [`INVALID_IMAGE_NAME_MESSAGE`] itself names: hyphens, underscores, colons,
/// periods, forward slashes, at symbols and number signs.
const IMAGE_REFERENCE_PUNCTUATION: [char; 7] = ['-', '_', ':', '.', '/', '@', '#'];

/// The digest algorithms an image is addressed by, each with the number of hex characters
/// its digest is written in.
///
/// `sha256` is the algorithm `ProjectEnvironment$image` writes its own example digest with,
/// over sixty-four hex characters; `sha512` is the other algorithm the OCI image
/// specification registers for a content digest, over a hundred and twenty-eight. An
/// algorithm's digest has exactly that many characters, because it is the hex rendering of a
/// hash of that width.
const DIGEST_ALGORITHMS: [(&str, usize); 2] = [("sha256", 64), ("sha512", 128)];

/// Why `image` is not an image reference, as the message the modelled `InvalidInputException`
/// carries — or `None` when it is one.
///
/// Two halves of ONE form:
///
/// * every character of the reference is one an image reference is written with
///   ([`IMAGE_REFERENCE_PUNCTUATION`]);
/// * a reference that addresses its image by DIGEST — everything after the `@` the documented
///   `<registry>/<repository>@<digest>` form separates it with — states a digest of one of
///   the algorithms an image is addressed by, in that algorithm's own width
///   ([`DIGEST_ALGORITHMS`]). A digest one character short of it addresses no image in any
///   registry: it is not the hash of anything.
///
/// Both are refused with the same sentence, because CodeBuild states one sentence for an
/// image name it cannot read.
#[must_use]
pub fn environment_image_violation(image: &str) -> Option<&'static str> {
    if !image
        .chars()
        .all(|written| written.is_ascii_alphanumeric() || IMAGE_REFERENCE_PUNCTUATION.contains(&written))
    {
        return Some(INVALID_IMAGE_NAME_MESSAGE);
    }
    match image.split_once('@') {
        Some((_repository, digest)) if !addresses_an_image(digest) => {
            Some(INVALID_IMAGE_NAME_MESSAGE)
        }
        _ => None,
    }
}

/// Whether `digest` addresses an image: an algorithm an image is addressed by, a colon, and
/// that algorithm's own number of lower-case hex characters.
fn addresses_an_image(digest: &str) -> bool {
    let Some((algorithm, hex)) = digest.split_once(':') else {
        return false;
    };
    DIGEST_ALGORITHMS
        .iter()
        .any(|(addressed_by, width)| *addressed_by == algorithm && *width == hex.len())
        && hex.chars().all(|written| matches!(written, '0'..='9' | 'a'..='f'))
}

/// What CodeBuild states as the reason an on-demand environment was given a machine
/// description, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour: `computeConfiguration` describes a
/// reserved-capacity machine, so an environment running on no fleet has nothing to describe.
pub const ON_DEMAND_COMPUTE_CONFIGURATION_MESSAGE: &str =
    "Compute configuration is not available for on-demand project environment";

/// What CodeBuild states as the reason an on-demand environment asked for reserved-capacity
/// compute, carried by the modelled `InvalidInputException`.
///
/// The text is fixed; the compute type at fault is the one the request named, because it is
/// what the caller has to replace.
#[must_use]
pub fn on_demand_compute_type_message(compute_type: &str) -> String {
    format!("{compute_type} compute type is not available for on-demand project environment")
}

/// Why the compute `environment` asks for is not compute it can run on, as the message the
/// modelled `InvalidInputException` carries — or `None` when it is.
///
/// An environment attached to a fleet runs that fleet's reserved capacity, so it may ask for
/// any compute the fleet holds and describe it. An environment attached to NO fleet runs
/// on-demand, and then neither the machine DESCRIPTION nor a compute type that only such a
/// description can name is available to it — the description is reported first, because a
/// request carrying one is asking for a machine rather than for a named size.
#[must_use]
pub fn environment_compute_violation(environment: &ProjectEnvironment) -> Option<String> {
    if runs_on_a_fleet(environment) {
        return None;
    }
    if environment.compute_configuration.is_some() {
        return Some(ON_DEMAND_COMPUTE_CONFIGURATION_MESSAGE.to_string());
    }
    super::COMPUTE_TYPES_NEEDING_CONFIGURATION
        .contains(&environment.compute_type.as_str())
        .then(|| on_demand_compute_type_message(&environment.compute_type))
}

/// Whether `environment` runs on a compute fleet's reserved capacity: `ProjectEnvironment$fleet`
/// is "a ProjectFleet object to use for this build project", and that object names the fleet
/// by its ARN. An environment carrying no fleet, or one naming none, runs on-demand.
fn runs_on_a_fleet(environment: &ProjectEnvironment) -> bool {
    environment
        .fleet
        .as_ref()
        .and_then(|fleet| fleet.fleet_arn.as_deref())
        .is_some_and(|arn| !arn.trim().is_empty())
}

/// Why `environment` is not a build environment, as the message the modelled
/// `InvalidInputException` carries — or `None` when it is one.
///
/// The two rules of this module in the order a request is judged in: the IMAGE a build would
/// run in, and then the COMPUTE it would run on. Applied wherever an environment is
/// configured, so a project is never stored with an environment no build of it could run,
/// and a build is never started on one.
#[must_use]
pub fn project_environment_violation(environment: &ProjectEnvironment) -> Option<String> {
    if let Some(message) = environment_image_violation(&environment.image) {
        return Some(message.to_string());
    }
    environment_compute_violation(environment)
}

#[cfg(test)]
mod tests {
    use super::{
        environment_compute_violation, environment_image_violation, on_demand_compute_type_message,
        INVALID_IMAGE_NAME_MESSAGE, ON_DEMAND_COMPUTE_CONFIGURATION_MESSAGE,
    };
    use crate::ops::types::{ComputeConfiguration, ProjectEnvironment, ProjectFleet};

    /// Sixty-four hex characters, the width of a `sha256` digest.
    fn sha256_hex() -> String {
        "ab01".repeat(16)
    }

    /// RULE: an image reference is accepted exactly when every character is one a reference is
    /// written with and any digest it addresses the image by has its algorithm's own width.
    #[test]
    fn an_image_reference_is_judged_by_its_form() {
        let sha256 = sha256_hex();
        let sha512 = "ab01".repeat(32);
        // (case, the reference, whether it is a reference)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a tag", "aws/codebuild/standard:7.0".to_string(), true),
            (
                "a registry, a repository and a tag",
                "public.ecr.aws/docker/library/ubuntu:22.04".to_string(),
                true,
            ),
            (
                "a sha256 digest",
                format!("sim2real/cbimg@sha256:{sha256}"),
                true,
            ),
            // The other algorithm an image is addressed by, which the issue did not cite.
            (
                "a sha512 digest",
                format!("sim2real/cbimg@sha512:{sha512}"),
                true,
            ),
            (
                "a sha256 digest one character short",
                format!("sim2real/cbimg@sha256:{}", &sha256[1..]),
                false,
            ),
            (
                "a sha256 digest one character long",
                format!("sim2real/cbimg@sha256:{sha256}a"),
                false,
            ),
            (
                "a sha512 digest one character short",
                format!("sim2real/cbimg@sha512:{}", &sha512[1..]),
                false,
            ),
            (
                "a digest of no algorithm at all",
                format!("sim2real/cbimg@{sha256}"),
                false,
            ),
            (
                "a digest written in upper case",
                format!("sim2real/cbimg@sha256:{}", sha256.to_uppercase()),
                false,
            ),
            (
                "a digest naming an algorithm an image is not addressed by",
                format!("sim2real/cbimg@md5:{}", &sha256[..32]),
                false,
            ),
            ("an empty digest", "sim2real/cbimg@".to_string(), false),
            (
                "a reference carrying a space",
                "sim2real/cb img:1".to_string(),
                false,
            ),
            (
                "a reference carrying a character outside the set",
                "sim2real/cb+img:1".to_string(),
                false,
            ),
        ];

        for (case, image, is_a_reference) in rows {
            let stated = environment_image_violation(&image);
            assert_eq!(
                stated.is_none(),
                is_a_reference,
                "case {case:?}: expected a reference to be {}, got {stated:?}",
                if is_a_reference { "served" } else { "refused" }
            );
            if !is_a_reference {
                assert_eq!(
                    stated,
                    Some(INVALID_IMAGE_NAME_MESSAGE),
                    "case {case:?}: expected CodeBuild's image sentence, got {stated:?}"
                );
            }
        }
    }

    /// An environment on `compute_type`, carrying the machine description and the fleet the
    /// row asks for.
    fn environment(
        compute_type: &str,
        described: bool,
        fleet_arn: Option<&str>,
    ) -> ProjectEnvironment {
        ProjectEnvironment {
            r#type: "LINUX_CONTAINER".to_string(),
            image: "aws/codebuild/standard:7.0".to_string(),
            compute_type: compute_type.to_string(),
            compute_configuration: described.then(|| ComputeConfiguration {
                v_cpu: Some(2),
                memory: Some(4),
                disk: Some(64),
                machine_type: Some("GENERAL".to_string()),
                instance_type: None,
            }),
            fleet: fleet_arn.map(|arn| ProjectFleet {
                fleet_arn: Some(arn.to_string()),
            }),
            ..ProjectEnvironment::default()
        }
    }

    /// RULE: reserved-capacity compute, and the machine description that names it, belong to a
    /// fleet — an environment attached to none is refused for either.
    #[test]
    fn on_demand_compute_is_neither_described_nor_attribute_driven() {
        let fleet = "arn:aws:codebuild:us-east-1:000000000000:fleet/held-fleet:1";
        // (case, the environment, the sentence owed)
        let rows: Vec<(&str, ProjectEnvironment, Option<String>)> = vec![
            (
                "a named size on demand",
                environment("BUILD_GENERAL1_SMALL", false, None),
                None,
            ),
            (
                "attribute-based compute on demand",
                environment("ATTRIBUTE_BASED_COMPUTE", false, None),
                Some(on_demand_compute_type_message("ATTRIBUTE_BASED_COMPUTE")),
            ),
            (
                // The other compute type a machine description names, which the issue did
                // not cite.
                "a custom instance type on demand",
                environment("CUSTOM_INSTANCE_TYPE", false, None),
                Some(on_demand_compute_type_message("CUSTOM_INSTANCE_TYPE")),
            ),
            (
                "a machine description on demand",
                environment("ATTRIBUTE_BASED_COMPUTE", true, None),
                Some(ON_DEMAND_COMPUTE_CONFIGURATION_MESSAGE.to_string()),
            ),
            (
                "a machine description on demand under a named size",
                environment("BUILD_GENERAL1_SMALL", true, None),
                Some(ON_DEMAND_COMPUTE_CONFIGURATION_MESSAGE.to_string()),
            ),
            (
                "attribute-based compute on a fleet",
                environment("ATTRIBUTE_BASED_COMPUTE", true, Some(fleet)),
                None,
            ),
            (
                "a custom instance type on a fleet",
                environment("CUSTOM_INSTANCE_TYPE", true, Some(fleet)),
                None,
            ),
            (
                "a named size on a fleet",
                environment("BUILD_GENERAL1_LARGE", false, Some(fleet)),
                None,
            ),
            (
                // A fleet member naming no fleet attaches the environment to none.
                "attribute-based compute under a blank fleet ARN",
                environment("ATTRIBUTE_BASED_COMPUTE", false, Some("  ")),
                Some(on_demand_compute_type_message("ATTRIBUTE_BASED_COMPUTE")),
            ),
        ];

        for (case, environment, owed) in rows {
            let stated = environment_compute_violation(&environment);
            assert_eq!(
                stated, owed,
                "case {case:?}: expected {owed:?}, got {stated:?}"
            );
        }
    }
}
