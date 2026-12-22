// SPDX-License-Identifier: CC0-1.0

//! WHICH KIND of container image a training job runs: one AWS itself publishes as a built-in
//! algorithm, or one of the caller's own.
//!
//! # Why the kind of image is a fact about the image
//!
//! `DescribeTrainingJob` answers a job launched from an image AWS publishes as a built-in
//! algorithm with an `ImageType` classifying that image as a SageMaker first-party algorithm
//! image. `ImageMetadata` is not declared in this service's on-disk model, so what it carries
//! is recorded behaviour — and what the classification follows from is WHICH image the job's
//! `AlgorithmSpecification$TrainingImage` names, never the run that read it: the same path
//! classifies the same way for every account, in every Region and on every read.
//!
//! The classification is what a client reads to tell a first-party algorithm image from a
//! framework container and from a container of the caller's own — the discriminator before
//! trusting a built-in algorithm's metric names ([`super::builtin_algorithm_metrics`]), its
//! hyperparameter contract or its artifact layout ([`super::training_algorithm`]). A container
//! of the caller's own is classified by nothing here: no record states what the recorded service
//! answers for one, so such a job is reported with NO classification rather than with a guessed
//! one.
//!
//! # Which references name a built-in algorithm
//!
//! A built-in algorithm is published as an image whose repository is the algorithm's own name
//! ("Docker registry paths and example code", whose registry-path tables list one repository
//! per algorithm), out of a registry AWS publishes SageMaker's containers from in the Region
//! the path names ([`super::aws_publishes_from`]). So BOTH parts of the reference decide:
//!
//! * the host, because a repository of the same name in the caller's own registry holds a
//!   different image — the caller's — and is no first-party algorithm image;
//! * the repository, matched in FULL, because the frameworks SageMaker builds itself are
//!   published beside the algorithms under their own `sagemaker-`-prefixed repositories
//!   (`sagemaker-xgboost` beside `xgboost`) and are a different family of image.
//!
//! The reference is read by the ONE reading of a path into a registry AWS publishes from
//! ([`super::aws_published_reference`]), the same reading [`super::published_image_digest`]
//! resolves a published image's digest through, so a path this service classifies and a path that
//! registry serves are the same paths.

// The reference reading and the registry table are [`super`]'s; nothing else is needed here.

/// The `ImageType` a job launched from an image AWS publishes as one of its built-in
/// algorithms is reported with.
///
/// Recorded behaviour, which is where the classification of an image is stated at all: the
/// member carrying it is in no on-disk shape, and the value names the family the image belongs
/// to — a SageMaker first-party algorithm image — rather than anything about the job.
pub const FIRST_PARTY_ALGORITHM_IMAGE_TYPE: &str = "SageMaker1PAlgorithm";

/// The repository segment SageMaker publishes its built-in LINEAR MODELS algorithm under
/// ("Docker registry paths and example code" lists it as `linear-learner`), which is how a job's
/// `TrainingImage` names that algorithm.
///
/// It is the one built-in algorithm whose single image trains a binary classifier, a multiclass
/// classifier and a regressor alike, which is why the metric set it publishes spans all three
/// task families ([`super::builtin_algorithm_metrics`]).
pub const LINEAR_MODELS_REPOSITORY: &str = "linear-learner";

/// The repository each built-in algorithm AWS publishes is published AS.
///
/// From the SageMaker Developer Guide's "Docker registry paths and example code" tables, which
/// give one repository per built-in algorithm per registry (the algorithms are split across the
/// two registries AWS publishes per Region, which is why only the repository is carried here
/// and the registry is asked of [`super::aws_published_reference`]). The repositories the rest of
/// this crate models the behaviour of are named through the constants it reads them off: the
/// gradient-boosted tree algorithm's ([`super::BOOSTED_TREES_REPOSITORY`]), the text algorithm's
/// ([`super::TEXT_CLASSIFICATION_REPOSITORY`]) and the linear models algorithm's
/// ([`LINEAR_MODELS_REPOSITORY`]).
const BUILT_IN_ALGORITHM_REPOSITORIES: &[&str] = &[
    super::BOOSTED_TREES_REPOSITORY,
    super::TEXT_CLASSIFICATION_REPOSITORY,
    LINEAR_MODELS_REPOSITORY,
    "factorization-machines",
    "forecasting-deepar",
    "image-classification",
    "ipinsights",
    "kmeans",
    "knn",
    "lda",
    "ntm",
    "object-detection",
    "object2vec",
    "pca",
    "randomcutforest",
    "semantic-segmentation",
    "seq2seq",
];

/// The BUILT-IN ALGORITHM the image path `image` names, as the repository AWS publishes that
/// algorithm as — and `None` for a path naming no built-in algorithm image.
///
/// The ONE reading of which built-in algorithm a reference names, so the classification the image
/// is reported with ([`training_image_type`]) and the metric set that algorithm publishes
/// ([`super::builtin_algorithm_metrics`]) follow from the same reading of the path. Both parts of
/// the reference decide: the host has to address a registry AWS publishes SageMaker's containers
/// from in the Region it names, and the repository has to be one of the catalogue above, matched in
/// full.
///
/// So a path that addresses no Amazon ECR registry, one into the caller's own registry, one naming
/// an AWS registry account inside another Region's host, a framework or deep-learning repository
/// and any other repository all name no built-in algorithm.
#[must_use]
pub fn built_in_algorithm_repository(image: &str) -> Option<&'static str> {
    let reference = super::aws_published_reference(image)?;
    BUILT_IN_ALGORITHM_REPOSITORIES
        .iter()
        .find(|repository| **repository == reference.repository_name)
        .copied()
}

/// The built-in ALGORITHM the container the path `image` names RUNS, and `None` for a path
/// naming no container of a built-in algorithm.
///
/// AWS publishes a built-in algorithm as TWO containers out of the registries it publishes
/// SageMaker's containers from: the algorithm's own image, under the algorithm's repository
/// ([`built_in_algorithm_repository`]), and the framework container SageMaker builds for that same
/// algorithm, published beside it as [`SAGEMAKER_FRAMEWORK_PREFIX`] and the algorithm's repository
/// (`sagemaker-xgboost` beside `xgboost`). Both run that algorithm, so both write the log lines
/// its published metrics are read out of — which is what this reading is for
/// ([`super::builtin_algorithm_metrics`]).
///
/// WHICH FAMILY an image belongs to is a different question, and the two containers answer it
/// differently: the algorithm's own image is a first-party algorithm image and the framework
/// container SageMaker builds is a framework image ([`training_image_type`]).
#[must_use]
pub fn container_algorithm(image: &str) -> Option<&'static str> {
    let reference = super::aws_published_reference(image)?;
    let repository = reference.repository_name.as_str();
    let algorithm = repository
        .strip_prefix(SAGEMAKER_FRAMEWORK_PREFIX)
        .unwrap_or(repository);
    BUILT_IN_ALGORITHM_REPOSITORIES
        .iter()
        .find(|published| **published == algorithm)
        .copied()
}

/// The `ImageType` a job launched from a FRAMEWORK image AWS publishes is reported with.
///
/// Recorded behaviour, like [`FIRST_PARTY_ALGORITHM_IMAGE_TYPE`] beside it: the value names the
/// family the image belongs to — a machine-learning framework container — rather than anything
/// about the job.
pub const FRAMEWORK_IMAGE_TYPE: &str = "MLFramework";

/// How the repositories of the frameworks SAGEMAKER ITSELF builds are named: `sagemaker-` and
/// then the framework (`sagemaker-xgboost`, `sagemaker-scikit-learn`,
/// `sagemaker-sparkml-serving`), which is the second of the three families AWS publishes from
/// the registries [`super::aws_container_registry`] carries.
const SAGEMAKER_FRAMEWORK_PREFIX: &str = "sagemaker-";

/// How the repositories of the DEEP LEARNING CONTAINERS are named, the third family AWS
/// publishes: the framework, then what the container is for (`pytorch-training`,
/// `tensorflow-inference`, `huggingface-pytorch-inference`), optionally followed by the
/// accelerator it is built for (`tensorflow-inference-graviton`, `pytorch-training-neuronx`).
/// So a repository of that family carries one of these segments.
const DEEP_LEARNING_CONTAINER_SEGMENTS: [&str; 2] = ["-training", "-inference"];

/// The classification the image `image` is REPORTED with, and `None` for an image whose family
/// nothing here states — a container of the caller's own included.
///
/// A registry AWS publishes SageMaker's containers from holds the three families this crate's
/// registry table is built from ([`super::aws_container_registry`]). The classification follows
/// from which of them the repository names: a built-in algorithm's own repository
/// ([`built_in_algorithm_repository`]) is a first-party algorithm image, and the frameworks
/// SageMaker builds itself and the Deep Learning Containers — named as
/// [`SAGEMAKER_FRAMEWORK_PREFIX`] and [`DEEP_LEARNING_CONTAINER_SEGMENTS`] state — are framework
/// images. A path into any other registry, and a repository of no published family, name an
/// image whose family nothing states.
#[must_use]
pub fn training_image_type(image: &str) -> Option<&'static str> {
    let reference = super::aws_published_reference(image)?;
    let repository = reference.repository_name.as_str();
    if BUILT_IN_ALGORITHM_REPOSITORIES.contains(&repository) {
        return Some(FIRST_PARTY_ALGORITHM_IMAGE_TYPE);
    }
    let framework = repository.starts_with(SAGEMAKER_FRAMEWORK_PREFIX)
        || DEEP_LEARNING_CONTAINER_SEGMENTS
            .iter()
            .any(|segment| repository.contains(segment));
    framework.then_some(FRAMEWORK_IMAGE_TYPE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a path names a built-in algorithm exactly when it names that algorithm's own
    /// published repository in a registry AWS publishes SageMaker's containers from in that
    /// Region — and such an image, and only such an image, is classified as a first-party
    /// algorithm image.
    #[test]
    fn only_a_published_built_in_algorithm_repository_is_a_first_party_algorithm_image() {
        // Rows differ along what the rule generalises over: which published registry (and so
        // which Region) the path names, which built-in algorithm's repository it names,
        // whether it carries a tag, a digest or neither, whose registry the host addresses,
        // and whether the repository is an algorithm's at all. `kmeans` and `pca` are
        // catalogue entries no report cited. The last column is the algorithm the path names.
        let rows: [(&str, &str, Option<&str>); 14] = [
            (
                "a published algorithm repository in one Region",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1",
                Some("xgboost"),
            ),
            (
                "another published algorithm in another Region",
                "811284229777.dkr.ecr.us-east-1.amazonaws.com/linear-learner:1",
                Some("linear-learner"),
            ),
            (
                "a published algorithm this catalogue carries for its own sake",
                "174872318107.dkr.ecr.us-west-2.amazonaws.com/kmeans:1",
                Some("kmeans"),
            ),
            (
                "a published algorithm named with no tag at all",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/pca",
                Some("pca"),
            ),
            (
                "a published algorithm pinned by digest",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/randomcutforest@sha256:abc",
                Some("randomcutforest"),
            ),
            (
                "the text algorithm's repository",
                "811284229777.dkr.ecr.us-east-1.amazonaws.com/blazingtext:1",
                Some("blazingtext"),
            ),
            (
                "a framework image published beside the algorithms",
                "246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost:1",
                None,
            ),
            (
                "a deep-learning container",
                "763104351884.dkr.ecr.us-west-2.amazonaws.com/pytorch-inference:2.1-cpu",
                None,
            ),
            (
                "the same algorithm repository in the caller's own registry",
                "000000000000.dkr.ecr.us-west-2.amazonaws.com/xgboost:1",
                None,
            ),
            (
                "a published registry account inside another Region's host",
                "433757028032.dkr.ecr.us-east-1.amazonaws.com/xgboost:1",
                None,
            ),
            (
                "a container of the caller's own",
                "000000000000.dkr.ecr.us-east-1.amazonaws.com/trainer:1",
                None,
            ),
            (
                "a repository whose name merely starts the same",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboostish:1",
                None,
            ),
            (
                "a registry that is no Amazon ECR registry",
                "registry.example.com/xgboost:1",
                None,
            ),
            ("a bare repository naming no registry", "xgboost:1", None),
        ];
        for (case, image, algorithm) in rows {
            let named = built_in_algorithm_repository(image);
            assert_eq!(
                named, algorithm,
                "case {case:?}: expected {image:?} to name the algorithm {algorithm:?}, got \
                 {named:?}"
            );
            if algorithm.is_some() {
                assert_eq!(
                    training_image_type(image),
                    Some(FIRST_PARTY_ALGORITHM_IMAGE_TYPE),
                    "case {case:?}: a built-in algorithm's image is classified as the \
                     first-party algorithm family"
                );
            }
        }
    }

    /// RULE: a training image published in a registry AWS publishes SageMaker's containers
    /// from is classified by WHICH family of that registry its repository names — the
    /// built-in algorithm images by the algorithm's own repository, and every other
    /// repository of such a registry (the frameworks SageMaker builds itself and the Deep
    /// Learning Containers) as a framework image — while an image of any other registry is
    /// classified as nothing.
    #[test]
    fn a_published_image_that_names_no_built_in_algorithm_is_a_framework_image() {
        // Rows differ along which published family and Region the path names, how the
        // framework repository is spelled (a SageMaker-built framework, a Deep Learning
        // Container, an accelerator-suffixed one), and whose registry the host addresses.
        let rows: [(&str, &str, Option<&str>); 10] = [
            (
                "a framework SageMaker builds itself",
                "246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost:1.7-1",
                Some(FRAMEWORK_IMAGE_TYPE),
            ),
            (
                "another SageMaker-built framework, in another Region",
                "683313688378.dkr.ecr.us-east-1.amazonaws.com/sagemaker-scikit-learn:1.2-1",
                Some(FRAMEWORK_IMAGE_TYPE),
            ),
            (
                "a Deep Learning Container",
                "763104351884.dkr.ecr.us-west-2.amazonaws.com/pytorch-training:2.1-cpu",
                Some(FRAMEWORK_IMAGE_TYPE),
            ),
            (
                "a Deep Learning Container with an accelerator suffix",
                "763104351884.dkr.ecr.eu-west-1.amazonaws.com/tensorflow-inference-graviton:2.14",
                Some(FRAMEWORK_IMAGE_TYPE),
            ),
            (
                "a framework pinned by digest rather than by tag",
                "763104351884.dkr.ecr.us-east-1.amazonaws.com/huggingface-pytorch-training@sha256:abc",
                Some(FRAMEWORK_IMAGE_TYPE),
            ),
            (
                "a built-in algorithm published in the same kind of registry",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1",
                Some(FIRST_PARTY_ALGORITHM_IMAGE_TYPE),
            ),
            (
                "a framework repository name in the caller's own registry",
                "000000000000.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost:1.7-1",
                None,
            ),
            (
                "a published registry account inside another Region's host",
                "246618743249.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1",
                None,
            ),
            (
                "a published repository of no family at all",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboostish:1",
                None,
            ),
            (
                "a registry that is no Amazon ECR registry",
                "registry.example.com/pytorch-training:2.1-cpu",
                None,
            ),
        ];
        for (case, image, expected) in rows {
            let classified = training_image_type(image);
            assert_eq!(
                classified, expected,
                "case {case:?}: expected {image:?} to be classified {expected:?}, got \
                 {classified:?}"
            );
        }
    }

    /// RULE: the ALGORITHM a container runs follows the repository its path names, so both the
    /// algorithm's own published image and the framework container SageMaker builds for that same
    /// algorithm name that algorithm — while each is still classified as the family it belongs to,
    /// and a path naming neither container of a published algorithm names no algorithm at all.
    #[test]
    fn both_containers_of_a_published_algorithm_name_that_algorithm() {
        // Rows differ along which of an algorithm's containers the path names, which published
        // registry (and so which Region) it names, which algorithm, whose registry the host
        // addresses, and whether the repository belongs to a published family at all. The last
        // column is the algorithm the container runs.
        let rows: [(&str, &str, Option<&str>); 9] = [
            (
                "the algorithm's own published image",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1",
                Some("xgboost"),
            ),
            (
                "the framework container SageMaker builds for that algorithm",
                "246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost:1.7-1",
                Some("xgboost"),
            ),
            (
                "that framework container in another Region",
                "683313688378.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1",
                Some("xgboost"),
            ),
            (
                "another algorithm's own published image",
                "811284229777.dkr.ecr.us-east-1.amazonaws.com/linear-learner:1",
                Some("linear-learner"),
            ),
            (
                "a framework container of no published algorithm",
                "683313688378.dkr.ecr.us-east-1.amazonaws.com/sagemaker-scikit-learn:1.2-1",
                None,
            ),
            (
                "a deep-learning container",
                "763104351884.dkr.ecr.us-west-2.amazonaws.com/pytorch-training:2.1-cpu",
                None,
            ),
            (
                "the framework spelling in the caller's own registry",
                "000000000000.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost:1.7-1",
                None,
            ),
            (
                "a repository whose name merely starts the same",
                "433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboostish:1",
                None,
            ),
            ("a bare repository naming no registry", "xgboost:1", None),
        ];
        for (case, image, algorithm) in rows {
            let runs = container_algorithm(image);
            assert_eq!(
                runs, algorithm,
                "case {case:?}: expected {image:?} to run the algorithm {algorithm:?}, got \
                 {runs:?}"
            );
        }

        // The two containers of ONE algorithm are still classified as the families they belong
        // to: the algorithm's own image as a first-party algorithm image, the framework container
        // SageMaker builds as a framework image.
        assert_eq!(
            (
                training_image_type("433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1"),
                training_image_type(
                    "246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost:1.7-1"
                ),
            ),
            (
                Some(FIRST_PARTY_ALGORITHM_IMAGE_TYPE),
                Some(FRAMEWORK_IMAGE_TYPE)
            ),
            "the algorithm a container runs does not change which family its image belongs to"
        );
    }
}
