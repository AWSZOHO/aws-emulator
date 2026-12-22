// SPDX-License-Identifier: CC0-1.0

//! WHO wrote each tag a repository publishes, and what that decides about a push aiming
//! another manifest at it.
//!
//! # The rule this module implements
//!
//! A repository's `imageTagMutability` governs the tags the ACCOUNT pushed. The tag Amazon ECR
//! wrote itself while populating a pull through cache is not yet one of them — that setting is
//! documented to stop ECR refreshing the cached tag, which is what hands the tag to the account
//! — so the first push of the account's naming such a tag is TAKEN: the manifest is stored, the
//! tag moves onto it, and the tag is the account's from then on, governed by the repository's
//! posture exactly as any tag it pushed itself. A later push naming that tag is therefore
//! refused wherever the posture holds it immutable.
//!
//! Each tag's origin is kept beside the tag index it describes
//! ([`Repo::registry_written_tags`]), and written by the SAME call that writes the tag — the
//! import that publishes a cached image ([`Repo::publish_registry_tag`]) and the push that
//! publishes the account's ([`Repo::publish_pushed_tag`]) — so no reader has to guess where a
//! tag came from.

use super::*;

impl Repo {
    /// Attach `tag` to `digest` as a tag THIS REGISTRY wrote: the tag a pull through cache
    /// publishes the image it just imported under, which no push of the account's has named.
    pub fn publish_registry_tag(&mut self, tag: &str, digest: &str) {
        self.move_tag(tag, digest);
        self.registry_written_tags.insert(tag.to_string());
    }

    /// Attach `tag` to `digest` as a tag the ACCOUNT pushed, whichever plane the push arrived
    /// on.
    ///
    /// The push takes the tag over: a tag this registry had written itself is the account's
    /// from here on, so the repository's tag mutability governs every later push naming it.
    pub fn publish_pushed_tag(&mut self, tag: &str, digest: &str) {
        self.move_tag(tag, digest);
        self.registry_written_tags.remove(tag);
    }

    /// Forget what is known about `tag`'s origin, for a tag that is no longer published —
    /// removing the image a tag points at removes the tag, and a tag nothing holds has no
    /// origin.
    pub fn forget_tag_origin(&mut self, tag: &str) {
        self.registry_written_tags.remove(tag);
    }

    /// Whether `tag` is one this registry wrote itself and no push of the account's has named
    /// yet.
    pub fn tag_is_registry_written(&self, tag: &str) -> bool {
        self.registry_written_tags.contains(tag)
    }

    /// Whether a push may aim another manifest at `tag`.
    ///
    /// The repository's tag mutability decides it ([`Repo::tag_is_mutable`]) for every tag the
    /// account itself pushed; a tag this registry wrote on the account's behalf is not yet the
    /// account's, so the first push naming it is taken whatever that posture says.
    pub fn tag_accepts_another_manifest(&self, tag: &str) -> bool {
        self.tag_is_mutable(tag) || self.tag_is_registry_written(tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region the repository below belongs to.
    const REGION: &str = "us-east-1";

    /// The digest the cache publishes its imported image under, in this module's own tests.
    const CACHED: &str = "sha256:aa";

    /// The digest the account's own push carries.
    const PUSHED: &str = "sha256:bb";

    /// A repository carrying the tag mutability `setting` and the exclusion filters `filters`.
    fn repository(setting: &str, filters: &[&str]) -> Repo {
        let mut repo = Repo::created(REGION, "team/app", SystemTime::UNIX_EPOCH);
        repo.image_tag_mutability = setting.to_string();
        repo.image_tag_mutability_exclusion_filters = filters
            .iter()
            .map(|filter| ImageTagMutabilityExclusionFilter {
                // The one filter type the member takes (smithy_query shape=
                // ImageTagMutabilityExclusionFilter, member=filterType).
                filter_type: "WILDCARD".to_string(),
                filter: (*filter).to_string(),
            })
            .collect();
        repo
    }

    #[test]
    fn a_tag_this_registry_wrote_takes_one_push_and_then_follows_the_posture() {
        // (case, the posture, its exclusion filters, the tag, whether the posture holds a tag
        // of the account's immutable)
        let cases: [(&str, &str, &[&str], &str, bool); 6] = [
            ("mutable", "MUTABLE", &[], "1.2", false),
            ("immutable", "IMMUTABLE", &[], "1.2", true),
            (
                "immutable with a filter covering the tag",
                "IMMUTABLE_WITH_EXCLUSION",
                &["snap-*"],
                "snap-7",
                false,
            ),
            (
                "immutable with a filter covering another tag",
                "IMMUTABLE_WITH_EXCLUSION",
                &["snap-*"],
                "release",
                true,
            ),
            (
                "mutable with a filter covering the tag",
                "MUTABLE_WITH_EXCLUSION",
                &["release"],
                "release",
                true,
            ),
            (
                "mutable with a filter covering another tag",
                "MUTABLE_WITH_EXCLUSION",
                &["release"],
                "nightly",
                false,
            ),
        ];

        for (case, setting, filters, tag, immutable) in cases {
            let mut repo = repository(setting, filters);
            // A tag nothing publishes yet is governed by the posture alone.
            assert_eq!(
                repo.tag_accepts_another_manifest(tag),
                !immutable,
                "case {case:?}: expected a tag of no origin to follow the posture (immutable = \
                 {immutable}), got {}",
                repo.tag_accepts_another_manifest(tag)
            );

            // The tag the cache publishes its imported image under takes one push of the
            // account's, whatever the posture says.
            repo.publish_registry_tag(tag, CACHED);
            assert!(
                repo.tag_is_registry_written(tag),
                "case {case:?}: the tag the registry wrote must be recorded as its own"
            );
            assert!(
                repo.tag_accepts_another_manifest(tag),
                "case {case:?}: expected the account's first push naming a tag this registry \
                 wrote to be taken under {setting}, got refused"
            );

            // That push takes the tag over, and the posture alone governs it from then on.
            repo.publish_pushed_tag(tag, PUSHED);
            assert_eq!(
                repo.digest_of_tag(tag).map(String::as_str),
                Some(PUSHED),
                "case {case:?}: the taken push must leave the tag on the manifest it aimed at, \
                 got {:?}",
                repo.digest_of_tag(tag)
            );
            assert!(
                !repo.tag_is_registry_written(tag),
                "case {case:?}: a tag the account has pushed is no longer the registry's"
            );
            assert_eq!(
                repo.tag_accepts_another_manifest(tag),
                !immutable,
                "case {case:?}: expected a later push naming the account's own tag to follow \
                 the posture (immutable = {immutable}), got {}",
                repo.tag_accepts_another_manifest(tag)
            );
        }
    }
}
