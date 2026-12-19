// SPDX-License-Identifier: CC0-1.0

//! The two CALLER-CHOSEN TEXTS a launch-template request carries — the NAME it names a
//! template by and the DESCRIPTION it gives a version — and the refusal EC2 words for a value
//! outside the rule each is held to.
//!
//! EC2 declares no error shapes at all, so the `<Code>` is the whole contract a client branches
//! on, and for these two inputs EC2 answers a code and a sentence of its OWN rather than a
//! model-constraint clause:
//!
//! * a launch template NAME outside the rule the modelled `LaunchTemplateName` publishes —
//!   `@length` 3..128 and `@pattern` `^[a-zA-Z0-9\(\)\.\-/_]+$`
//!   (`smithy_query(query="shape",shape="LaunchTemplateName")`) — is
//!   [`INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED`] with the one sentence that states that whole
//!   rule ([`INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED_MESSAGE`]), whichever half of it the name
//!   failed and whichever operation carried the name;
//! * a version DESCRIPTION longer than the modelled `VersionDescription` publishes (`@length`
//!   0..255, `smithy_query(query="shape",shape="VersionDescription")`) is EC2's
//!   [`INVALID_PARAMETER_VALUE`] with the sentence it words for that parameter
//!   ([`launch_template_version_description_too_long_message`]).
//!
//! Both are read from BOTH sides of dispatch, the way the AMI-name rule is
//! ([`super::is_image_name_member`]): the halves of either rule the MODEL declares are refused
//! by the framework's constraint walk before any handler runs, and the service words that
//! refusal here ([`crate::service::parameter_refusals`]), while
//! `CreateLaunchTemplate$LaunchTemplateName` — the one member of this model that names a
//! template to CREATE and targets a plain `String` with no constraints of its own
//! (`smithy_query(query="operation",operation="CreateLaunchTemplate")`) — is read by that
//! handler, which answers the same code and the same sentence. So a caller reads one refusal for
//! one rule whichever side of dispatch found the value.

use crate::scaffolded::Scaffolded;

use super::INVALID_PARAMETER_VALUE;

/// EC2's error code for a value that is no launch template NAME at all — one outside the
/// length bounds or the character set a name may carry — answered BEFORE the name is looked
/// up, the way [`super::INVALID_LAUNCH_TEMPLATE_ID_MALFORMED`] is answered ahead of resolving
/// an id, so an unreadable name is a different answer from
/// [`super::INVALID_LAUNCH_TEMPLATE_NAME_NOT_FOUND`] for a readable name no template carries.
pub const INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED: &str =
    "InvalidLaunchTemplateName.MalformedException";

/// EC2's sentence for that refusal: fixed text end to end, stating the bounds and the
/// characters a name may carry rather than echoing the name back.
///
/// ONE sentence for the WHOLE rule — the bounds it states are the modelled `@length`
/// ([`super::MIN_LAUNCH_TEMPLATE_NAME_CHARS`] to [`super::MAX_LAUNCH_TEMPLATE_NAME_CHARS`]) and
/// the characters it lists are the ones the modelled `@pattern` admits beside the letters and
/// digits ([`super::LAUNCH_TEMPLATE_NAME_PUNCTUATION`]) — so a name refused for its LENGTH and
/// one refused for its CHARACTERS are refused in the same words, as one rule to a caller.
pub const INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED_MESSAGE: &str =
    "A launch template name must be between 3 and 128 characters, and may contain letters, \
     numbers, and the following characters: - ( ) . / _.";

/// Refuse a value that is no launch template name at all: HTTP 400
/// [`INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED`], with the fixed sentence above.
pub fn invalid_launch_template_name_malformed<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED,
        400,
        INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED_MESSAGE,
    )
}

/// The member a request names ONE launch template by, as the constraint walk spells it (a
/// member names itself in lowerCamel).
const LAUNCH_TEMPLATE_NAME_MEMBER: &str = "launchTemplateName";

/// The member a request names SEVERAL launch templates by — the list
/// `DescribeLaunchTemplates$LaunchTemplateNames`, each element of which targets the same
/// modelled `LaunchTemplateName`
/// (`smithy_query(query="shape",shape="LaunchTemplateNameStringList")`).
const LAUNCH_TEMPLATE_NAMES_MEMBER: &str = "launchTemplateNames";

/// The segment the constraint walk puts in a path where it steps from a collection into one
/// element (`aws_smithy_schema_server::constraints::path`), beside the element's own 1-based
/// position — so an element of a list of names is reported under
/// `launchTemplateNames.1.member`.
const COLLECTION_STEP: &str = "member";

/// Whether the violation the constraint walk reported at `path` is about a launch template
/// NAME.
///
/// Every member of this model that carries a name for the service to RESOLVE or to REPORT a
/// template by targets the modelled `LaunchTemplateName` and is spelled `LaunchTemplateName`,
/// alone or as the element of a list of them — so the member the walk reports names the rule,
/// whichever operation carried it and however deeply the shape nests it. The one member spelled
/// that way which targets a plain `String` is `LaunchTemplateSpecification$LaunchTemplateName`,
/// which publishes no constraint at all, so the walk reports no violation for it and this is
/// never asked about it.
///
/// The path is read from its last NAMED segment, skipping the collection steps and element
/// positions the walk writes for a list ([`COLLECTION_STEP`]), so one name and an element of a
/// list of names are the same member to this reading.
pub fn is_launch_template_name_member(path: &str) -> bool {
    let member = path.split('.').rev().find(|segment| {
        !segment.is_empty()
            && *segment != COLLECTION_STEP
            && !segment.chars().all(|character| character.is_ascii_digit())
    });
    member.is_some_and(|member| {
        member == LAUNCH_TEMPLATE_NAME_MEMBER || member == LAUNCH_TEMPLATE_NAMES_MEMBER
    })
}

/// The member a launch-template write describes its new version with, as the constraint walk
/// spells it.
const VERSION_DESCRIPTION_MEMBER: &str = "versionDescription";

/// The input shapes whose `VersionDescription` describes a launch template VERSION: the two
/// writes that create one (`smithy_query(query="operation",operation="CreateLaunchTemplate")`,
/// `…="CreateLaunchTemplateVersion"`). Keyed to the INPUT SHAPE because a member of the same
/// name on another operation would describe something else entirely — the same key
/// [`super::is_image_name_member`] reads for an AMI name.
pub const LAUNCH_TEMPLATE_VERSION_DESCRIPTION_INPUT_SHAPES: &[&str] = &[
    "CreateLaunchTemplateRequest",
    "CreateLaunchTemplateVersionRequest",
];

/// Whether the violation the constraint walk reported at `path`, reading `input_shape`, is
/// about a launch template version's DESCRIPTION.
///
/// A refusal given before any input shape was read (`None`) is not one, so such a refusal keeps
/// the framework's own answer rather than taking another request's.
pub fn is_launch_template_version_description_member(input_shape: Option<&str>, path: &str) -> bool {
    path == VERSION_DESCRIPTION_MEMBER
        && input_shape
            .is_some_and(|shape| LAUNCH_TEMPLATE_VERSION_DESCRIPTION_INPUT_SHAPES.contains(&shape))
}

/// EC2's sentence for a version description longer than one may be: fixed text stating the
/// ceiling, echoing no part of the description back.
///
/// `maximum` is the member's own `@length` maximum, as the constraint walk reports it, and the
/// sentence states the first length that is too long — one past it — so an operation whose
/// member published another ceiling would be refused with its own.
pub fn launch_template_version_description_too_long_message(maximum: i64) -> String {
    format!(
        "Launch template version description must be less than {} characters.",
        maximum.saturating_add(1)
    )
}

/// Refuse a launch template version description longer than `maximum` characters: HTTP 400
/// [`INVALID_PARAMETER_VALUE`] with the sentence above — the answer a handler that reads the
/// member itself gives, so neither side of dispatch can word it differently.
pub fn invalid_launch_template_version_description<E>(maximum: i64) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER_VALUE,
        400,
        launch_template_version_description_too_long_message(maximum),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member the constraint walk reports names the launch-template NAME rule
    /// wherever a name appears — on its own, inside a nested shape, or as an element of a list
    /// of names — and names nothing else.
    #[test]
    fn a_launch_template_name_is_recognised_wherever_it_appears() {
        // (case, the path the walk reports, whether it is a launch template name)
        let cases: &[(&str, &str, bool)] = &[
            ("the member on its own", "launchTemplateName", true),
            (
                "the member inside a nested specification",
                "launchTemplateConfigs.1.member.launchTemplateSpecification.launchTemplateName",
                true,
            ),
            (
                "an element of a list of names",
                "launchTemplateNames.1.member",
                true,
            ),
            (
                "an element far down a list of names",
                "launchTemplateNames.17.member",
                true,
            ),
            ("the template's id", "launchTemplateId", false),
            ("a version's description", "versionDescription", false),
            ("a tag value", "tagSpecifications.1.member.tags.1.member.value", false),
            ("no member at all", "", false),
        ];
        for (case, path, expected) in cases {
            let actual = is_launch_template_name_member(path);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_launch_template_name_member({path:?}) to be \
                 {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the ceiling EC2's sentence states is the first length too long for the member —
    /// one past the `@length` maximum the walk reports — so the sentence follows the model
    /// rather than a number written into it.
    #[test]
    fn the_description_sentence_states_the_first_length_it_refuses() {
        // (case, the maximum the violation reported, the ceiling the sentence must state)
        let cases: &[(&str, i64, &str)] = &[
            ("the modelled maximum", 255, "256"),
            ("a smaller ceiling", 10, "11"),
        ];
        for (case, maximum, ceiling) in cases {
            let message = launch_template_version_description_too_long_message(*maximum);
            let expected =
                format!("Launch template version description must be less than {ceiling} characters.");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: the description member is read as a launch template version's only on the writes
    /// that create one.
    #[test]
    fn the_description_member_is_keyed_to_the_writes_that_create_a_version() {
        // (case, the input shape being read, the path, whether it is a version description)
        let cases: &[(&str, Option<&str>, &str, bool)] = &[
            (
                "the template create",
                Some("CreateLaunchTemplateRequest"),
                "versionDescription",
                true,
            ),
            (
                "the version create",
                Some("CreateLaunchTemplateVersionRequest"),
                "versionDescription",
                true,
            ),
            (
                "another operation's member of the same name",
                Some("DescribeLaunchTemplateVersionsRequest"),
                "versionDescription",
                false,
            ),
            (
                "no input shape read yet",
                None,
                "versionDescription",
                false,
            ),
            (
                "another member of the create",
                Some("CreateLaunchTemplateRequest"),
                "launchTemplateName",
                false,
            ),
        ];
        for (case, input_shape, path, expected) in cases {
            let actual = is_launch_template_version_description_member(*input_shape, path);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_launch_template_version_description_member\
                 ({input_shape:?}, {path:?}) to be {expected:?}, got {actual:?}"
            );
        }
    }
}
