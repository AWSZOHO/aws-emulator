// SPDX-License-Identifier: CC0-1.0

//! The MANIFEST DIGEST the gallery publishes a release of one of its mirrored images under,
//! for the releases this emulator holds that digest of.
//!
//! # Why a published release's digest is a fact about the image
//!
//! A pull resolves a reference to a MANIFEST, and the digest of that manifest is the identity
//! of the image the puller got — which is why a compute service reports it for the image a
//! container ran. For an image somebody PUSHED to a registry this emulator serves, that digest
//! is the one the push minted over the manifest it carried, so the store holds it. The images
//! this gallery publishes itself are not pushed here at all ([`super`]): they are published by
//! their own publisher and pulled by every account, and this emulator holds neither their
//! layers nor their manifests — no outbound connection fetches them — so the digest such a
//! release resolves to is a published fact about that release, exactly as the repository
//! catalogue and the tag lists beside it are ([`super::published_catalogue`]).
//!
//! What is stated here is therefore one digest per RELEASE this emulator holds it of, and the
//! release is the pair that identifies a manifest: the repository the mirror publishes, as the
//! mirror spells it, and the tag the release is published under. Two tags of one repository are
//! two manifests with a digest each, so knowing one says nothing about the other, and a release
//! no digest is held for keeps the identifier this gallery composes for it instead — the digest
//! of the manifest it publishes for the release ([`super::release_manifest`]), which keeps the
//! modelled form and every property a digest has to have (stable across reads, equal for every
//! spelling of one release, distinct between releases) without claiming to be the published
//! image's own.
//!
//! Reporting one image's digest for another is a value every comparison a client makes with it
//! gets wrong — a deployment pinned to a digest, a release gate comparing a running container's
//! digest against the one the registry published, a provenance record — which is why a digest
//! is held against the exact release it belongs to and against nothing else.

use super::DOCKER_OFFICIAL_IMAGES_ALIAS;

/// The `latest` channel of the BusyBox official image, as the gallery's mirror publishes it.
const BUSYBOX_LATEST_TAG: &str = "latest";

/// The digest the manifest of that release carries.
///
/// SOURCE: the digest the gallery publishes for that release — the value a pull of it resolves
/// to and every reader of a container running it reports, as recorded. It is a property of the
/// published image: content-addressed over the manifest's own bytes, so it is neither
/// account-specific nor derived from any request, and it is the same in every Region the
/// release is served from.
const BUSYBOX_LATEST_DIGEST: &str =
    "sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4";

/// The repository the mirror publishes the BusyBox official image as, as the MIRROR spells it
/// — the `library/` namespace those images live in ([`super::OFFICIAL_IMAGES_NAMESPACE`]),
/// which is the one spelling every reference to the release resolves through
/// ([`super::official_image`] for the two a reference may carry).
const BUSYBOX_REPOSITORY: &str = "library/busybox";

/// Each release this emulator holds the PUBLISHED manifest digest of: the registry alias the
/// mirror publishes it under, the repository as the mirror spells it, the tag the release is
/// published under, and that manifest's digest.
///
/// Keyed by the release rather than by a reference, so every spelling of one release — the
/// gallery's own alias for the mirror, the registry it is mirrored from with or without that
/// registry's namespace, and a reference that names no tag and so asks for the moving channel —
/// reports the one digest, and no other release of the same repository is answered with it.
const PUBLISHED_RELEASE_DIGESTS: &[(&str, &str, &str, &str)] = &[(
    DOCKER_OFFICIAL_IMAGES_ALIAS,
    BUSYBOX_REPOSITORY,
    BUSYBOX_LATEST_TAG,
    BUSYBOX_LATEST_DIGEST,
)];

/// The published manifest digest of the release `image_tag` of the repository
/// `repository_name` of the registry `registry_alias` — the repository as the publisher spells
/// it — and `None` for every release no digest is held for, whose digest is then this
/// gallery's own identifier for it ([`super::release_digest`]).
///
/// The repository and the tag are matched in FULL: a repository whose name merely carries the
/// same segment, and another tag of the very same repository, are each a different image with a
/// manifest and a digest of its own.
///
/// A READ of the published facts alone: it takes no store and changes nothing.
pub(super) fn published_release_digest(
    registry_alias: &str,
    repository_name: &str,
    image_tag: &str,
) -> Option<&'static str> {
    PUBLISHED_RELEASE_DIGESTS
        .iter()
        .find(|(alias, repository, tag, _)| {
            *alias == registry_alias && *repository == repository_name && *tag == image_tag
        })
        .map(|(_, _, _, digest)| *digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The digest the `latest` channel of that image is published under, written out here
    /// rather than read from the record under test, so this test states the expectation
    /// independently of the value the record holds.
    const PUBLISHED: &str = "sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4";

    /// Every release a digest is held for is one the catalogue beside it PUBLISHES, spelled
    /// exactly as that catalogue spells the repository and under a tag its entry carries — so
    /// an entry here and the releases the gallery serves cannot drift apart, which would hold a
    /// digest for a release no reference ever resolves to.
    #[test]
    fn every_release_a_digest_is_held_for_is_one_the_catalogue_publishes() {
        for (alias, repository, tag, _) in PUBLISHED_RELEASE_DIGESTS {
            let entry = super::super::published_repository(alias, repository).unwrap_or_else(|| {
                panic!("case {alias}/{repository}: expected the catalogue to hold that repository")
            });
            assert!(
                entry.image_tags.contains(tag),
                "case {alias}/{repository}:{tag}: expected the entry to publish that release, \
                 it carries {:?}",
                entry.image_tags
            );
        }
    }

    /// RULE: a published digest is held for ONE release — one registry alias, one repository
    /// spelling and one tag — so that release is answered with it and every other release is
    /// answered by nothing here.
    #[test]
    fn only_the_release_a_published_digest_is_held_for_is_answered_with_it() {
        // The rows differ along what the rule generalises over: the tag, the repository, the
        // repository's namespace and the registry alias.
        let rows: [(&str, &str, &str, &str, Option<&str>); 7] = [
            (
                "the release the digest is held for",
                DOCKER_OFFICIAL_IMAGES_ALIAS,
                BUSYBOX_REPOSITORY,
                "latest",
                Some(PUBLISHED),
            ),
            (
                "another release of the same repository",
                DOCKER_OFFICIAL_IMAGES_ALIAS,
                BUSYBOX_REPOSITORY,
                "1.36",
                None,
            ),
            (
                "a release of the same repository under a variant tag",
                DOCKER_OFFICIAL_IMAGES_ALIAS,
                BUSYBOX_REPOSITORY,
                "latest-musl",
                None,
            ),
            (
                "the same tag of another mirrored repository",
                DOCKER_OFFICIAL_IMAGES_ALIAS,
                "library/nginx",
                "latest",
                None,
            ),
            (
                "the same tag of a repository whose name carries the same segment",
                DOCKER_OFFICIAL_IMAGES_ALIAS,
                "library/busybox-extras",
                "latest",
                None,
            ),
            (
                "the repository spelled without the namespace it is published in",
                DOCKER_OFFICIAL_IMAGES_ALIAS,
                "busybox",
                "latest",
                None,
            ),
            (
                "the same repository and tag under another registry alias",
                "someone",
                BUSYBOX_REPOSITORY,
                "latest",
                None,
            ),
        ];
        for (case, alias, repository, tag, expected) in rows {
            let answered = published_release_digest(alias, repository, tag);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?} for {alias}/{repository}:{tag}, got \
                 {answered:?}"
            );
        }
    }
}
