// SPDX-License-Identifier: CC0-1.0

//! Whether the actions an `Action`/`NotAction` element names EXIST.
//!
//! The check beside this one in the parent module reads the SHAPE of an action — the full
//! wildcard, or `<service-prefix>:<action>` — which says only that the value could name an
//! action. This one reads the NAME: a statement granting an action no service defines grants
//! nothing at all, so the author learns it from the validation rather than from a permissions
//! failure later. It is the same reading, and the same `INVALID_ACTION` issue code, that a
//! policy a service REFUSES is refused by (Amazon S3's own bucket-policy reading of an
//! unpublished action, below), stated here as a finding because this operation reports rather
//! than refuses.
//!
//! The names come from the service that OWNS the actions: each service crate of this emulator
//! that keeps the set of action names its own resources are performed with publishes it, and
//! this check reads those catalogs ([`PUBLISHED_ACTIONS_BY_NAMESPACE`]) rather than keeping a
//! second copy of any of them. A namespace no catalog is carried for draws NO finding, the way
//! every other catalog in these checks is read: silence here means the names of that service
//! are not known to the emulator, never that the action exists. An element is a PATTERN — "the
//! wildcards `*` and `?` … within an action name" — so it is matched against the published
//! names rather than looked up, which is what lets `s3:Get*` name the actions it covers and
//! leaves an element whose own namespace is a pattern unjudged.

use super::*;

/// The action names each service PUBLISHES, by the namespace a policy element writes them
/// under.
///
/// Each list is the one the service's OWN crate keeps for the policy documents it reads
/// itself, so the two readings of "is this an action of that service" cannot drift and the
/// names are filed where the service that defines them lives. A service whose crate publishes
/// no such list is simply absent, and an action written in its namespace is not judged here.
const PUBLISHED_ACTIONS_BY_NAMESPACE: &[(&str, &[&str])] = &[(
    "s3",
    ::service_com_amazonaws_s3_amazons3::state::PUBLISHED_ACTIONS,
)];

/// The actions the service writing its actions under `namespace` publishes, or `None` when
/// this emulator carries no catalog for it. The comparison folds case, the way IAM reads the
/// service prefix of an action.
fn published_actions(namespace: &str) -> Option<&'static [&'static str]> {
    PUBLISHED_ACTIONS_BY_NAMESPACE
        .iter()
        .find(|(published, _)| published.eq_ignore_ascii_case(namespace))
        .map(|(_, actions)| *actions)
}

/// Whether `element` names at least one action that exists.
///
/// Answered permissively wherever the catalogs are not the authority: a value naming no
/// namespace at all (the bare wildcard, which stands for every action of every service), one
/// whose namespace is itself a pattern (it reaches services on both sides of the catalogs),
/// and one written in a namespace no catalog is carried for.
fn names_an_existing_action(element: &str) -> bool {
    let Some((namespace, _)) = element.split_once(':') else {
        return true;
    };
    if namespace.contains(['*', '?']) {
        return true;
    }
    let Some(published) = published_actions(namespace) else {
        return true;
    };
    published
        .iter()
        .any(|published| action_matches(element, published))
}

impl Linter<'_> {
    /// Report an action element that names no action any service defines, located at the
    /// element itself. Nothing is reported for one that names an action, or for one whose
    /// service this emulator carries no action names for.
    pub(super) fn lint_action_exists(&mut self, entry: &Entry) {
        let doc = self.doc;
        if names_an_existing_action(&entry.value) {
            return;
        }
        self.flag(
            FINDING_TYPE_ERROR,
            INVALID_ACTION,
            format!("The action {} does not exist.", entry.value),
            vec![doc.location(entry.path.clone(), entry.range)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an element names an existing action when it matches a name the service writing
    /// its actions under that namespace publishes; a namespace no catalog is carried for, a
    /// value naming no namespace and a patterned namespace are each answered permissively.
    #[test]
    fn an_action_exists_when_it_matches_a_name_its_service_publishes() {
        // Rows differ along what the rule generalises over: the exact name, its casing, the
        // wildcard forms a pattern takes, the namespace, and the names no service defines.
        // Each `true` row names an action that catalog really carries and each `false` row
        // one it does not; the actions named here are not the one the recorded case used.
        let rows: &[(&str, &str, bool)] = &[
            ("an action of a catalogued service", "s3:PutObjectRetention", true),
            // IAM reads an action name without regard to case.
            ("the same action in another case", "S3:putobjectretention", true),
            ("a prefix pattern that covers published actions", "s3:Get*", true),
            ("the whole namespace", "s3:*", true),
            ("a single-character wildcard", "s3:GetObjec?", true),
            ("an infix pattern", "s3:*ObjectTagging", true),
            // A name of the right shape that the service defines nothing under.
            ("a misspelled action", "s3:GetObjekt", false),
            ("an action with a suffix no name carries", "s3:ListBucketEverywhere", false),
            ("a pattern that covers no published action", "s3:NoSuchThing*", false),
            // The namespaces and forms the catalogs are not the authority for.
            ("an action of a service no catalog is carried for", "ec2:RunInstances", true),
            ("a misspelling in such a namespace", "ec2:RunInstancez", true),
            ("the bare wildcard", "*", true),
            ("a patterned namespace", "s3*:GetObjekt", true),
        ];
        for (case, element, expected) in rows {
            assert_eq!(
                names_an_existing_action(element),
                *expected,
                "case {case:?} ({element:?}): expected {expected}, got {}",
                names_an_existing_action(element)
            );
        }
    }

    /// RULE: the catalog is read by namespace, so a namespace it carries answers with that
    /// service's own published names and every other namespace answers with none.
    #[test]
    fn a_catalog_is_resolved_by_the_namespace_it_was_filed_under() {
        for (namespace, actions) in PUBLISHED_ACTIONS_BY_NAMESPACE {
            assert!(
                !actions.is_empty(),
                "case {namespace:?}: a catalogued namespace must publish action names"
            );
            for action in *actions {
                assert!(
                    action
                        .split_once(':')
                        .is_some_and(|(prefix, name)| prefix.eq_ignore_ascii_case(namespace)
                            && !name.is_empty()),
                    "case {namespace:?}: every published name must be written as \
                     {namespace}:<Action>, got {action:?}"
                );
            }
            assert_eq!(
                published_actions(&namespace.to_ascii_uppercase()),
                Some(*actions),
                "case {namespace:?}: the namespace must resolve without regard to case"
            );
        }
        assert_eq!(
            published_actions("not-a-service"),
            None,
            "a namespace no catalog is carried for must resolve to no action names"
        );
    }
}
