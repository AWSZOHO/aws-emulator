// SPDX-License-Identifier: CC0-1.0

//! What a request's `RevisionLocation` has to carry before anything is done with
//! it: the one place a revision a request names is turned into the revision's
//! identity, or into the refusal it earns.
//!
//! The model holds ONE location per `revisionType`
//! (`smithy_query(query="shape",shape="RevisionLocation")`: s3Location,
//! gitHubLocation, string, appSpecContent), and the two INLINE forms carry the
//! document itself rather than naming it elsewhere: `appSpecContent` has
//! `content` beside "the SHA256 hash value of the revision content"
//! (`smithy_query(query="shape",shape="AppSpecContent")`), and the deprecated
//! `RawString` the `string` form uses has the same pair
//! (`smithy_query(query="shape",shape="RawString")`). An inline form that states
//! NEITHER of them hands the service no document at all, so the request carrying
//! it is refused where it is read — which is what divides a revision that is not
//! a revision from one whose content is merely WRONG. The latter IS a revision:
//! the request is accepted, and it is the DEPLOYMENT that fails on it once it
//! reads what the content declares (`super::appspec`).
//!
//! The S3 form, which names an OBJECT, has to address one: `bucket`, `key` and
//! `bundleType` say which bucket it is in, which key it is at and which form the
//! artifacts are packaged in (`smithy_query(query="shape",shape="S3Location")`),
//! so a location stating fewer than all three addresses no artifact and is
//! refused where it is read, exactly as an inline form stating nothing is.
//!
//! A part of the revision the request never STATED is a different refusal from
//! one it stated in a form this service cannot read: the revision's own
//! `revisionType`, and the location member that type names, are required parts,
//! so a request leaving either out is answered with the missing-required-input
//! refusal naming the part it left out, while a part that IS there and says too
//! little to address anything is answered with the malformed-revision refusal.
//!
//! Every operation taking a `revision` — the one that deploys it, the one that
//! registers it, and the two that read one back — asks here, so the same request
//! earns the same refusal whichever of them it was sent to.

use crate::ops::types::RevisionLocation;

/// Why a `RevisionLocation` names no revision, and therefore WHICH of the two
/// refusals the request earns: a required part the request never stated is
/// `RevisionRequiredException` (HTTP 400) and a part it did state in a form the
/// service cannot read is `InvalidRevisionException` (HTTP 400), both of which
/// every operation taking a revision models. [`is_part_missing`] tells them
/// apart and [`message`] carries the sentence each one answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The revision states no `revisionType`, so it says nothing about which
    /// member its location would be read from — and carries none either.
    LocationTypeMissing,
    /// `revisionType` names the member the location is read from and the
    /// revision does not carry it. The field is that member as the service names
    /// it in prose ([`location_member`]).
    LocationMissing(&'static str),
    /// The revision names no location the model holds: it carries no member that
    /// says where the revision is, under a `revisionType` that names none of
    /// them either.
    NoLocation,
    /// The revision is an inline one stating neither its content nor its digest.
    EmptyInlineContent,
    /// The revision is an inline one whose stated digest is not the digest of
    /// the content it carries, so it contradicts itself.
    ContentDigestMismatch,
    /// The revision names an S3 object without saying all of which bucket it is
    /// in, which key it is at and which form it is packaged in.
    IncompleteS3Location,
}

/// Whether `refusal` is a required PART of the revision the request never stated
/// — which is `RevisionRequiredException`, the missing-required-input refusal —
/// rather than a part it did state in a form this service cannot read, which is
/// `InvalidRevisionException`.
#[must_use]
pub fn is_part_missing(refusal: Refusal) -> bool {
    matches!(
        refusal,
        Refusal::LocationTypeMissing | Refusal::LocationMissing(_)
    )
}

/// What the request this revision arrived on DOES with it: the sentence an
/// inline revision carrying no document is refused with is the operation's own.
///
/// CodeDeploy words that refusal as the thing the call was going to do, and only
/// ONE call registers a revision — the operation whose whole purpose is
/// recording one against the application states that content cannot be empty
/// "when registering new revision". No other call was registering anything, so
/// the one that deploys a revision and the two that read one back all state the
/// revision's own fault instead: that its content and its digest may not BOTH be
/// empty. Every other refusal is about the revision alone and reads the same
/// whichever call read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    /// The call REGISTERS the revision: `RegisterApplicationRevision`.
    Registering,
    /// The call takes a revision to do something ELSE with it: the deployment
    /// that deploys one, `GetApplicationRevision` and the batch reader beside
    /// it.
    NotRegistering,
}

/// The sentence `refusal` is answered with for a request of `intent`. The only
/// variable part is the name of the absent member, which is the service's own
/// prose for it and not a value the caller sent, so a client matches the
/// sentence rather than parsing it.
#[must_use]
pub fn message(refusal: Refusal, intent: Intent) -> String {
    match refusal {
        // The absent part named as the service names it: `revisionType` targets
        // `RevisionLocationType`
        // (`smithy_query(query="shape",shape="RevisionLocation")`), which this
        // sentence spells out in prose.
        Refusal::LocationTypeMissing => "Revision location type must be specified".to_string(),
        Refusal::LocationMissing(part) => format!("{part} must be specified"),
        Refusal::NoLocation => "The revision was specified in an invalid format: it names no S3, \
                                GitHub, string or AppSpec content location"
            .to_string(),
        // CodeDeploy's own sentences for an inline revision that carries no
        // document, in its own spelling ("can not", two words; "can't", one
        // contraction), each stating what the call it was sent to was going to do
        // with the revision — see [`Intent`]. The sentence for a call that was
        // not registering names BOTH members of the inline pair, because either
        // one of them alone would have satisfied the service.
        Refusal::EmptyInlineContent => match intent {
            Intent::Registering => "Content can not be empty when registering new revision",
            Intent::NotRegistering => {
                "Content and Sha256 value of the string can't both be empty"
            }
        }
        .to_string(),
        // An inline revision carries "the SHA256 hash value of the revision
        // content" beside that content
        // (`smithy_query(query="shape",shape="RawString")`), so the two have to
        // agree. The sentence is CodeDeploy's own for that disagreement, fixed
        // text naming the raw string the inline document is read as — whichever
        // inline member carried it — and quoting nothing the caller sent.
        Refusal::ContentDigestMismatch => {
            "sha256 value of the String doesn't match the content sha256 value".to_string()
        }
        Refusal::IncompleteS3Location => "Bucket, Key and BundleType must be specified".to_string(),
    }
}

/// The member of the revision a `revision_type` value names, as the service
/// names it in prose, and whether the revision CARRIES that member.
///
/// The model holds one location per `revisionType`
/// (`smithy_query(query="shape",shape="RevisionLocation")`: s3Location,
/// gitHubLocation, string, appSpecContent) and `RevisionLocationType`
/// (`smithy_query(query="shape",shape="RevisionLocationType")`: S3 | GitHub |
/// String | AppSpecContent) is the set of values that select one, so every value
/// a request can carry names exactly one member. `None` for a value outside that
/// set, which names no member to read — the boundary validator refuses one
/// before any handler runs.
fn location_member(revision: &RevisionLocation, revision_type: &str) -> Option<(&'static str, bool)> {
    match revision_type {
        "S3" => Some(("S3Location", revision.s3_location.is_some())),
        "GitHub" => Some(("GitHubLocation", revision.git_hub_location.is_some())),
        "String" => Some(("String", revision.string.is_some())),
        "AppSpecContent" => Some(("AppSpecContent", revision.app_spec_content.is_some())),
        _ => None,
    }
}

/// The identity of the revision `revision` names ([`super::revision_key`]), or
/// why it names none.
///
/// The form that IDENTIFIES the revision is the one asked about: a revision
/// naming an artifact elsewhere carries no inline document to be empty, and an
/// inline member beside such a location is not what that revision is read from.
pub fn key(revision: &RevisionLocation) -> Result<String, Refusal> {
    // Which PART of the revision the request left out is read FIRST, because an
    // absent part and a part that cannot be read are two different refusals:
    // `revisionType` says which member the location is read from, so a revision
    // stating neither it nor any location states no type at all, and a type
    // naming a member the revision does not carry leaves that member absent
    // rather than unreadable. A revision that states no type but DOES name a
    // location is read off the member it names, which is the member its identity
    // is cut from ([`super::revision_key`]).
    match revision.revision_type.as_deref() {
        Some(revision_type) => {
            if let Some((part, false)) = location_member(revision, revision_type) {
                return Err(Refusal::LocationMissing(part));
            }
        }
        None if super::revision_key(revision).is_none() => {
            return Err(Refusal::LocationTypeMissing);
        }
        None => {}
    }
    if let Some(s3) = revision.s3_location.as_ref() {
        // An S3 revision is an OBJECT, and all three of `bucket`, `key` and
        // `bundleType` are what say which object and how it is read
        // (`smithy_query(query="shape",shape="S3Location")`): the bucket it is
        // in, the key it is at, and the file type the artifacts are packaged in,
        // which is how the bundle is unpacked ([`super::revision_bundle`]). A
        // location missing any of them addresses no artifact, so it is refused
        // here rather than taken for a revision — the same reading every
        // operation taking a revision gets.
        if !states(s3.bucket.as_deref())
            || !states(s3.key.as_deref())
            || !states(s3.bundle_type.as_deref())
        {
            return Err(Refusal::IncompleteS3Location);
        }
    } else if revision.git_hub_location.is_none() {
        // The inline forms in the precedence `super::revision_key` reads them in,
        // so the member asked about is the member the identity is cut from.
        let inline = revision
            .string
            .as_ref()
            .map(|raw| (raw.content.as_deref(), raw.sha256.as_deref()))
            .or_else(|| {
                revision
                    .app_spec_content
                    .as_ref()
                    .map(|spec| (spec.content.as_deref(), spec.sha256.as_deref()))
            });
        if let Some((content, sha256)) = inline {
            if !states(content) && !states(sha256) {
                return Err(Refusal::EmptyInlineContent);
            }
            // The revision carries the document AND the digest of it, so the two
            // are checked against each other BEFORE the revision is resolved
            // against anything: a revision whose digest is not the digest of its
            // content describes no revision at all, which is a different fact
            // from "the account registered no such revision".
            if let (Some(content), Some(sha256)) = (content, stated(sha256)) {
                if !super::content_digest(content).eq_ignore_ascii_case(sha256) {
                    return Err(Refusal::ContentDigestMismatch);
                }
            }
        }
    }
    super::revision_key(revision).ok_or(Refusal::NoLocation)
}

/// Whether an inline revision's member STATES something: a member the request
/// left out and one it sent empty both state nothing, while any content at all
/// — content that is not a usable AppSpec included — is something the
/// deployment can go and read.
fn states(member: Option<&str>) -> bool {
    member.is_some_and(|value| !value.is_empty())
}

/// `digest` when the request STATED one, trimmed: a member that is absent, or
/// carries only whitespace, declares no digest for the content to be checked
/// against. The same reading [`super::revision_digest`] fills the member by.
fn stated(digest: Option<&str>) -> Option<&str> {
    digest.map(str::trim).filter(|digest| !digest.is_empty())
}

#[cfg(test)]
mod tests {
    //! Which revisions [`key`] identifies and which it refuses, over the forms
    //! the model holds. The same rule is asserted end to end, through the
    //! operations a client calls, in `tests/all/application_revisions.rs`.

    use super::*;
    use crate::ops::types::{AppSpecContent, GitHubLocation, RawString, S3Location};

    /// An `AppSpecContent` revision carrying `content` and `sha256` exactly as a
    /// request spelled them.
    fn app_spec(content: Option<&str>, sha256: Option<&str>) -> RevisionLocation {
        RevisionLocation {
            revision_type: Some("AppSpecContent".to_string()),
            app_spec_content: Some(AppSpecContent {
                content: content.map(str::to_string),
                sha256: sha256.map(str::to_string),
            }),
            ..Default::default()
        }
    }

    /// The deprecated `string` form of the same pair.
    fn raw_string(content: Option<&str>, sha256: Option<&str>) -> RevisionLocation {
        RevisionLocation {
            revision_type: Some("String".to_string()),
            string: Some(RawString {
                content: content.map(str::to_string),
                sha256: sha256.map(str::to_string),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_inline_revision_stating_nothing_is_refused_and_any_content_is_not() {
        // Rows differ along WHICH inline form carries the pair and what the pair
        // states: nothing at all, an empty member, each member alone, and
        // content that is present but not a usable AppSpec.
        let cases: &[(&str, RevisionLocation, Option<Refusal>)] = &[
            (
                "an AppSpecContent stating neither member",
                app_spec(None, None),
                Some(Refusal::EmptyInlineContent),
            ),
            (
                "an AppSpecContent whose content is empty",
                app_spec(Some(""), None),
                Some(Refusal::EmptyInlineContent),
            ),
            (
                "an AppSpecContent whose content and digest are both empty",
                app_spec(Some(""), Some("")),
                Some(Refusal::EmptyInlineContent),
            ),
            (
                "an AppSpecContent carrying content",
                app_spec(Some("version: 0.0\n"), None),
                None,
            ),
            (
                "an AppSpecContent carrying content that is not an AppSpec",
                app_spec(Some("not-an-appspec"), None),
                None,
            ),
            (
                "an AppSpecContent carrying only a digest",
                app_spec(
                    None,
                    Some("4355a46b19d348dc2f57c046f8ef63d4538ebb936000f3c9ee954a27460dd865"),
                ),
                None,
            ),
            (
                "a string revision stating neither member",
                raw_string(None, None),
                Some(Refusal::EmptyInlineContent),
            ),
            (
                "a string revision whose content is empty",
                raw_string(Some(""), None),
                Some(Refusal::EmptyInlineContent),
            ),
            (
                "a string revision carrying content",
                raw_string(Some("version: 0.0\n"), None),
                None,
            ),
            (
                "no location at all",
                RevisionLocation::default(),
                Some(Refusal::LocationTypeMissing),
            ),
            (
                // Unreachable through the boundary, which refuses a
                // `revisionType` outside `RevisionLocationType`'s set before any
                // handler runs; stated so a value that names no member of the
                // revision is still refused here.
                "a revisionType the model does not hold, and nothing else",
                RevisionLocation {
                    revision_type: Some("Elsewhere".to_string()),
                    ..Default::default()
                },
                Some(Refusal::NoLocation),
            ),
            (
                "an S3 location addressing an object, which carries no inline document",
                RevisionLocation {
                    revision_type: Some("S3".to_string()),
                    s3_location: Some(S3Location {
                        bucket: Some("artifacts".to_string()),
                        key: Some("app.zip".to_string()),
                        bundle_type: Some("zip".to_string()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                None,
            ),
            (
                "a GitHub location beside an empty inline member",
                RevisionLocation {
                    revision_type: Some("GitHub".to_string()),
                    git_hub_location: Some(GitHubLocation {
                        repository: Some("acct/repo".to_string()),
                        commit_id: Some("0123456789abcdef".to_string()),
                    }),
                    app_spec_content: Some(AppSpecContent::default()),
                    ..Default::default()
                },
                None,
            ),
        ];

        for (case, revision, expected) in cases {
            let answered = key(revision).err();
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// An `S3Location` carrying exactly the members the row names.
    fn s3(
        bucket: Option<&str>,
        key: Option<&str>,
        bundle_type: Option<&str>,
    ) -> RevisionLocation {
        RevisionLocation {
            revision_type: Some("S3".to_string()),
            s3_location: Some(S3Location {
                bucket: bucket.map(str::to_string),
                key: key.map(str::to_string),
                bundle_type: bundle_type.map(str::to_string),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_s3_revision_that_addresses_no_object_is_refused() {
        // Rows differ along WHICH of the three members addressing the object the
        // location leaves out, and along whether it was omitted or sent empty;
        // the bundle types are `BundleType`'s own values
        // (`smithy_query(query="shape",shape="BundleType")`: tar | tgz | zip |
        // YAML | JSON).
        let cases: &[(&str, RevisionLocation, Option<Refusal>)] = &[
            (
                "all three members",
                s3(Some("artifacts"), Some("prod/app.zip"), Some("zip")),
                None,
            ),
            (
                "all three, the bundle a YAML document",
                s3(Some("artifacts"), Some("prod/appspec.yaml"), Some("YAML")),
                None,
            ),
            (
                "no bundle type",
                s3(Some("artifacts"), Some("prod/app.zip"), None),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                // Unreachable through the boundary, which refuses a value outside
                // `BundleType`'s set before any handler runs; stated so a member
                // the boundary stops bounding is still refused here.
                "an empty bundle type",
                s3(Some("artifacts"), Some("prod/app.zip"), Some("")),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                "no key",
                s3(Some("artifacts"), None, Some("tgz")),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                "an empty key",
                s3(Some("artifacts"), Some(""), Some("tgz")),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                "no bucket",
                s3(None, Some("prod/app.tar"), Some("tar")),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                "an empty bucket",
                s3(Some(""), Some("prod/app.tar"), Some("tar")),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                "the bucket alone",
                s3(Some("artifacts"), None, None),
                Some(Refusal::IncompleteS3Location),
            ),
            (
                "an S3 location stating nothing at all",
                s3(None, None, None),
                Some(Refusal::IncompleteS3Location),
            ),
        ];

        for (case, revision, expected) in cases {
            let answered = key(revision).err();
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// A revision carrying `revision_type` and the location members the row
    /// names, built so a row can state a type whose member is absent.
    fn typed(revision_type: &str, location: RevisionLocation) -> RevisionLocation {
        RevisionLocation {
            revision_type: Some(revision_type.to_string()),
            ..location
        }
    }

    #[test]
    fn a_revision_part_the_request_never_stated_is_a_missing_part_not_a_malformed_one() {
        // Rows differ along WHICH required part the revision leaves out — the
        // type itself, or the location member each of `RevisionLocationType`'s
        // own values names (`smithy_query(query="shape",
        // shape="RevisionLocationType")`: S3 | GitHub | String | AppSpecContent)
        // — and along the part being absent rather than unreadable: the last
        // rows state the member and are therefore judged on what it says.
        let cases: &[(&str, RevisionLocation, Refusal, bool)] = &[
            (
                "a revision stating nothing at all",
                RevisionLocation::default(),
                Refusal::LocationTypeMissing,
                true,
            ),
            (
                "an S3 revision carrying no s3Location",
                typed("S3", RevisionLocation::default()),
                Refusal::LocationMissing("S3Location"),
                true,
            ),
            (
                "a GitHub revision carrying no gitHubLocation",
                typed("GitHub", RevisionLocation::default()),
                Refusal::LocationMissing("GitHubLocation"),
                true,
            ),
            (
                "a String revision carrying no string",
                typed("String", RevisionLocation::default()),
                Refusal::LocationMissing("String"),
                true,
            ),
            (
                "an AppSpecContent revision carrying no appSpecContent",
                typed("AppSpecContent", RevisionLocation::default()),
                Refusal::LocationMissing("AppSpecContent"),
                true,
            ),
            (
                // The type names the member the location is read from, so a
                // revision carrying another member states nothing under the
                // type it declared.
                "an S3 revision carrying only an appSpecContent",
                typed(
                    "S3",
                    RevisionLocation {
                        app_spec_content: Some(AppSpecContent {
                            content: Some("version: 0.0\n".to_string()),
                            sha256: None,
                        }),
                        ..Default::default()
                    },
                ),
                Refusal::LocationMissing("S3Location"),
                true,
            ),
            (
                "an S3 revision whose s3Location addresses no object",
                s3(Some("artifacts"), None, None),
                Refusal::IncompleteS3Location,
                false,
            ),
            (
                "an AppSpecContent revision whose content and digest are both absent",
                app_spec(None, None),
                Refusal::EmptyInlineContent,
                false,
            ),
        ];

        for (case, revision, expected, missing) in cases {
            let answered = key(revision).err();
            assert_eq!(
                answered.as_ref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            let classified = is_part_missing(*expected);
            assert_eq!(
                classified, *missing,
                "case {case:?}: expected a missing part to be {missing}, got {classified}"
            );
        }
    }

    #[test]
    fn the_refusals_carry_their_own_sentence() {
        // The sentence for an inline revision that states nothing is the one the
        // CALL's own intent words it as; every other refusal is about the
        // revision alone and reads the same either way.
        let registering = message(Refusal::EmptyInlineContent, Intent::Registering);
        assert_eq!(
            registering, "Content can not be empty when registering new revision",
            "case the empty inline revision registered: expected the sentence for registering \
             one, got {registering:?}"
        );
        let other = message(Refusal::EmptyInlineContent, Intent::NotRegistering);
        assert_eq!(
            other, "Content and Sha256 value of the string can't both be empty",
            "case the empty inline revision on a call that registers nothing: expected the \
             sentence naming both members, got {other:?}"
        );
        let mismatched = message(Refusal::ContentDigestMismatch, Intent::NotRegistering);
        assert_eq!(
            mismatched, "sha256 value of the String doesn't match the content sha256 value",
            "case the inline revision whose digest is not its content's: expected the sentence \
             for that disagreement, got {mismatched:?}"
        );
        assert_eq!(
            message(Refusal::ContentDigestMismatch, Intent::Registering),
            mismatched,
            "case the digest disagreement: one sentence whichever call read the revision, got \
             {mismatched:?}"
        );
        for intent in [Intent::Registering, Intent::NotRegistering] {
            let no_location = message(Refusal::NoLocation, intent);
            assert_ne!(
                no_location, registering,
                "case the two refusals under {intent:?}: each states its own cause, got \
                 {no_location:?}"
            );
            let incomplete = message(Refusal::IncompleteS3Location, intent);
            assert_eq!(
                incomplete, "Bucket, Key and BundleType must be specified",
                "case the S3 location addressing no object under {intent:?}: expected the \
                 sentence naming the three members, got {incomplete:?}"
            );
            // Each absent part is named by the sentence, so a caller learns which
            // part to state rather than only that the revision was not read.
            let no_type = message(Refusal::LocationTypeMissing, intent);
            assert_eq!(
                no_type, "Revision location type must be specified",
                "case the revision stating no type under {intent:?}: expected the sentence \
                 naming the type, got {no_type:?}"
            );
            for part in ["S3Location", "GitHubLocation", "String", "AppSpecContent"] {
                let absent = message(Refusal::LocationMissing(part), intent);
                assert_eq!(
                    absent,
                    format!("{part} must be specified"),
                    "case the absent {part} under {intent:?}: expected the sentence naming it, \
                     got {absent:?}"
                );
            }
        }
    }
}
