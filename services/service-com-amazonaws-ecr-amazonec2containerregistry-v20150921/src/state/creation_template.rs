// SPDX-License-Identifier: CC0-1.0

//! Applying a repository creation template: the settings a repository THIS REGISTRY creates
//! on the account's behalf is born with.
//!
//! A repository creation template "is used to define the settings for repositories created
//! by Amazon ECR on your behalf" (`CreateRepositoryCreationTemplate`), and its `appliedFor`
//! names the creation scenarios it is to be used for — `CREATE_ON_PUSH`,
//! `PULL_THROUGH_CACHE` and `REPLICATION`. So every path that creates a repository WITHOUT a
//! `CreateRepository` request of its own resolves the template covering the name it is
//! creating, for the scenario it is creating it in, and the repository carries that
//! template's settings from the moment it exists: a push to a name no repository answers to
//! ([`crate::ops::initiate_layer_upload`] and the registry plane's blob upload), the first
//! pull through a cache rule ([`super::registry_pull::import_covered_image`]) and the copy
//! replication makes into a registry holding no such repository ([`super::replication`]).
//!
//! WHICH template covers a name is the same reading a pull through cache rule's prefix gets
//! ([`super::normalize_prefix`]): "a prefix of prod would apply to all repositories beginning
//! with prod/", with "always an assumed / applied to the end of the prefix", and the LONGEST
//! such prefix when several of them match — plus `ROOT`, which "appl[ies] a template to all
//! repositories in your registry that don't have an associated creation template" and is
//! therefore read only when no other prefix covers the name. A name the covering template's
//! `appliedFor` does not name THIS scenario for is covered by nothing: that registry creates
//! no repository for it, which is what makes a push under a template bound to another
//! scenario alone the plain "no such repository" it would be under no template at all.

use super::*;

/// The `RCTAppliedFor` value naming the scenario "a push to a repository that does not exist
/// yet", the one a layer upload opened against an absent repository creates it in.
/// `smithy_query(query="shape", shape="RCTAppliedFor")` gives the three values, which
/// [`crate::ops::types::R_C_T_APPLIED_FOR_VALUES`] lists.
pub const CREATE_ON_PUSH: &str = "CREATE_ON_PUSH";

/// The `RCTAppliedFor` value naming the scenario "the repository a pull through cache rule
/// caches an upstream image into".
pub const PULL_THROUGH_CACHE: &str = "PULL_THROUGH_CACHE";

/// The `RCTAppliedFor` value naming the scenario "the repository replication creates at a
/// destination registry that holds none of that name".
pub const REPLICATION: &str = "REPLICATION";

/// The `prefix` that stands for every repository of the registry: "To apply a template to
/// all repositories in your registry that don't have an associated creation template, you
/// can use ROOT as the prefix" (`Prefix`), which is also the value
/// [`super::DEFAULT_UPSTREAM_REPOSITORY_PREFIX`] carries for the same word.
pub const ROOT_PREFIX: &str = "ROOT";

/// The template ASSOCIATED with the repository name `name`: the one whose prefix covers it
/// ([`namespace_prefix_covers`]), the longest where several do, and the registry's `ROOT`
/// template for a name no other prefix covers at all.
pub fn covering_template<'store>(
    store: &'store ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    name: &str,
) -> Option<&'store CreationTemplate> {
    store
        .creation_templates
        .iter()
        .filter(|(prefix, _)| {
            prefix.as_str() != ROOT_PREFIX && namespace_prefix_covers(prefix, name)
        })
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(_, template)| template)
        .or_else(|| store.creation_templates.get(ROOT_PREFIX))
}

/// The template this registry creates the repository `name` FROM when it creates it in
/// `scenario`, and `None` when the name's associated template does not apply to that
/// scenario (or there is none): the repository is then created with the settings a
/// repository nobody configured carries, and a path that creates one only under a template
/// creates nothing at all.
pub fn template_for<'store>(
    store: &'store ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    name: &str,
    scenario: &str,
) -> Option<&'store CreationTemplate> {
    covering_template(store, name)
        .filter(|template| template.applied_for.iter().any(|value| value == scenario))
}

/// A repository of `region` named `name` as this registry creates it from `template`: the
/// record [`Repo::created`] is born as, carrying the settings the template defines for the
/// repositories it creates — and exactly that record for a creation no template covers.
///
/// Every setting a template holds for a repository is applied: its tag mutability and the
/// exclusion filters that go with it, the encryption posture it resolved when it was
/// written down ([`super::resolved_template_encryption`]), the metadata tags "to apply to
/// the repository", and the repository and lifecycle policies it carries — each stored the
/// way the operation that sets it on an existing repository stores it, so a reader cannot
/// tell a templated document from a `SetRepositoryPolicy`/`PutLifecyclePolicy` one.
pub fn repository_from_template(
    region: &str,
    name: &str,
    now: SystemTime,
    template: Option<&CreationTemplate>,
) -> Repo {
    let mut repo = Repo::created(region, name, now);
    let Some(template) = template else {
        return repo;
    };
    repo.image_tag_mutability = template.image_tag_mutability.clone();
    repo.image_tag_mutability_exclusion_filters =
        template.image_tag_mutability_exclusion_filters.clone();
    repo.encryption_config = EncryptionConfiguration {
        encryption_type: template.encryption_config.encryption_type.clone(),
        kms_key: template.encryption_config.kms_key.clone(),
    };
    repo.merge_tags(template.resource_tags.clone());
    repo.policy_text = template
        .repository_policy
        .as_deref()
        .map(canonical_policy_document);
    repo.lifecycle_policy = template
        .lifecycle_policy
        .as_deref()
        .map(|text| StoredLifecyclePolicy {
            text: normalize_lifecycle_policy(text),
            // Storing a document is not running it, so a policy a template put on the
            // repository has no last-run instant either ([`StoredLifecyclePolicy`]).
            last_evaluated_at: None,
        });
    repo
}

/// What a creation this registry makes under a template did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplatedCreation {
    /// The repository was created from the template covering its name, and holds the
    /// settings that template defines.
    Created,
    /// No template of this registry covers that name for this scenario, so there was
    /// nothing to create the repository from and nothing was written.
    NotCovered,
    /// A template covers the name, but this registry already holds [`MAX_REPOSITORIES`]
    /// repositories, so it has no room for another. Nothing was written.
    AtCapacity,
}

/// Create the repository `name` of the registry in `region` from the template covering it
/// for `scenario`, and answer what that did.
///
/// This is the whole of create-on-push and of every other creation a template drives: a
/// caller that found no repository of that name asks for it, and acts on the answer — a
/// `Created` repository is there for the rest of the call to use, and anything else leaves
/// the registry exactly as it found it, so the caller refuses as it would have without a
/// template at all.
pub fn create_from_template(
    store: &mut ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    region: &str,
    name: &str,
    scenario: &str,
    now: SystemTime,
) -> TemplatedCreation {
    let Some(template) = template_for(store, name, scenario).cloned() else {
        return TemplatedCreation::NotCovered;
    };
    // The store is bounded: past its cap no repository is created, here as in the create
    // a request makes ([`MAX_REPOSITORIES`]).
    if store.repositories.len() >= MAX_REPOSITORIES {
        return TemplatedCreation::AtCapacity;
    }
    let repo = repository_from_template(region, name, now, Some(&template));
    store
        .repositories
        .insert(repository_key(region, name), repo);
    TemplatedCreation::Created
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A template of `prefix` applying to `applied_for`, with the tag mutability `setting`.
    fn template(prefix: &str, applied_for: &[&str], setting: &str) -> CreationTemplate {
        CreationTemplate {
            prefix: prefix.to_string(),
            description: None,
            encryption_config: default_template_encryption(),
            resource_tags: Vec::new(),
            image_tag_mutability: setting.to_string(),
            image_tag_mutability_exclusion_filters: Vec::new(),
            repository_policy: None,
            lifecycle_policy: None,
            applied_for: applied_for.iter().map(|value| value.to_string()).collect(),
            custom_role_arn: None,
            created_at: SystemTime::UNIX_EPOCH,
            updated_at: SystemTime::UNIX_EPOCH,
        }
    }

    /// The store holding `templates`.
    fn store_with(
        templates: &[CreationTemplate],
    ) -> ComAmazonawsEcrAmazonec2containerregistryV20150921State {
        let mut store = ComAmazonawsEcrAmazonec2containerregistryV20150921State::default();
        for template in templates {
            store
                .creation_templates
                .insert(template.prefix.clone(), template.clone());
        }
        store
    }

    #[test]
    fn the_template_associated_with_a_name_is_the_longest_prefix_covering_it() {
        let store = store_with(&[
            template("prod", &[CREATE_ON_PUSH], "IMMUTABLE"),
            template("prod/team", &[CREATE_ON_PUSH], "MUTABLE"),
            template(ROOT_PREFIX, &[CREATE_ON_PUSH], "IMMUTABLE_WITH_EXCLUSION"),
        ]);

        // (name, the prefix of the template that covers it)
        let cases = [
            ("prod/app", "prod"),
            ("prod/team/app", "prod/team"),
            ("prod/team", "prod"),
            ("staging/app", ROOT_PREFIX),
            ("prod", ROOT_PREFIX),
            ("production/app", ROOT_PREFIX),
        ];
        for (name, expected) in cases {
            let covering = covering_template(&store, name).map(|template| template.prefix.clone());
            assert_eq!(
                covering.as_deref(),
                Some(expected),
                "case {name:?}: expected the template of {expected:?}, got {covering:?}"
            );
        }
    }

    #[test]
    fn a_name_whose_template_does_not_apply_to_the_scenario_is_covered_by_nothing() {
        let store = store_with(&[
            template("mirror", &[PULL_THROUGH_CACHE, REPLICATION], "IMMUTABLE"),
            template("mirror/push", &[CREATE_ON_PUSH], "IMMUTABLE"),
        ]);

        // (name, scenario, the prefix of the template it is created from)
        let cases = [
            ("mirror/app", CREATE_ON_PUSH, None),
            ("mirror/app", PULL_THROUGH_CACHE, Some("mirror")),
            ("mirror/app", REPLICATION, Some("mirror")),
            ("mirror/push/app", CREATE_ON_PUSH, Some("mirror/push")),
            // The longest prefix is the associated template, and it applies to this
            // scenario alone: a shorter prefix does not stand in for it.
            ("mirror/push/app", PULL_THROUGH_CACHE, None),
        ];
        for (name, scenario, expected) in cases {
            let resolved =
                template_for(&store, name, scenario).map(|template| template.prefix.clone());
            assert_eq!(
                resolved.as_deref(),
                expected,
                "case {name:?}/{scenario}: expected {expected:?}, got {resolved:?}"
            );
        }
    }

    #[test]
    fn a_creation_no_template_covers_writes_nothing() {
        let mut store = store_with(&[template("mirror", &[REPLICATION], "IMMUTABLE")]);

        let created = create_from_template(
            &mut store,
            "eu-west-1",
            "mirror/app",
            CREATE_ON_PUSH,
            SystemTime::UNIX_EPOCH,
        );
        assert_eq!(
            created,
            TemplatedCreation::NotCovered,
            "a template applying to replication alone creates no repository on push, got \
             {created:?}"
        );
        assert!(
            store.repositories.is_empty(),
            "the refused creation stored nothing, got {:?}",
            store.repositories.keys().collect::<Vec<_>>()
        );
    }
}
