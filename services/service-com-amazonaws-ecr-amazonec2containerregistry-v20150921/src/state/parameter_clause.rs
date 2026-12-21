// SPDX-License-Identifier: CC0-1.0

//! The refusals this registry's OWN validation raises — a rule across members, and a
//! requirement on one member the model does not declare — each worded in the clause every
//! refused parameter of this service is stated in.
//!
//! ECR words every refused parameter `Invalid parameter at '<parameter>' failed to satisfy
//! constraint: '<constraint>'`, whichever validator decided it: the boundary walk over the
//! model's constraints ([`crate::service`], which words a violation's two halves) and a
//! handler checking a rule the model cannot express both state that one frame, so a caller
//! reads one form of refusal for an input ECR will not accept. The frame itself is
//! [`super::invalid_parameter_at`] / [`super::parameter_constraint`], written once there
//! and reached from here.
//!
//! What this module adds is the INNER SENTENCE of each such rule, and which member the
//! clause names for it. The rules themselves live where they are enforced
//! ([`super::check_exclusion_filters`], [`super::check_resource_tag_count`], the handler
//! that states a non-empty requirement on the identifier it takes, and the operations that
//! write an encryption configuration); only their wording is here, so two operations
//! enforcing one rule cannot word it differently.

use super::Fault;

/// The member a refusal of the encryption posture names: the structure the request carries
/// it in, which is the member whose VALUE AS A WHOLE is contradictory — the type and the
/// key only disagree together, so neither of them alone is the parameter at fault.
pub const ENCRYPTION_CONFIGURATION_PARAMETER: &str = "encryptionConfiguration";

/// The member a refusal of the exclusion filters names: the list the request carries,
/// which is what may not be there beside the setting it was sent with.
pub const EXCLUSION_FILTERS_PARAMETER: &str = "imageTagMutabilityExclusionFilters";

/// What a request whose `encryptionConfiguration` names an encryption type that encrypts
/// with Amazon S3-managed keys and a `kmsKey` beside it failed: the key does not belong to
/// that type.
///
/// `encryption_type` is the type the request named, so the sentence states the posture the
/// caller actually asked for rather than one spelled into the message.
fn encryption_key_not_for_type_constraint(encryption_type: &str) -> String {
    format!(
        "Invalid encryption configuration: Encryption key should not be set for \
         {encryption_type} encryption."
    )
}

/// The refusal of that request, for an operation that answers a [`Fault`]: the
/// configuration is the parameter at fault, and the constraint is the one above.
pub fn encryption_key_not_for_type(encryption_type: &str) -> Fault {
    super::invalid_parameter_at(
        ENCRYPTION_CONFIGURATION_PARAMETER,
        &encryption_key_not_for_type_constraint(encryption_type),
    )
}

/// The same refusal as TEXT, for an operation that carries it on a modelled error of its
/// own rather than on a [`Fault`] — the pairing [`super::parameter_constraint`] stands
/// beside [`super::invalid_parameter_at`] for, so neither form words the clause itself.
pub fn encryption_key_not_for_type_clause(encryption_type: &str) -> String {
    super::parameter_constraint(
        ENCRYPTION_CONFIGURATION_PARAMETER,
        &encryption_key_not_for_type_constraint(encryption_type),
    )
}

/// The encryption type a repository creation template may NOT name: the doubly-encrypted
/// KMS posture.
///
/// `EncryptionConfigurationForRepositoryCreationTemplate$encryptionType` targets the same
/// `EncryptionType` enum a repository's own configuration does — which carries this value —
/// but a TEMPLATE takes only the two the member is documented for ("If you use the `KMS`
/// encryption type […] If you use the `AES256` encryption type […]",
/// `smithy_query(query="shape",
/// shape="EncryptionConfigurationForRepositoryCreationTemplate")`), so a template naming
/// this one is refused and nothing is stored.
pub const DSSE_ENCRYPTION_TYPE: &str = "KMS_DSSE";

/// What a template whose `encryptionConfiguration` names that type failed: the posture is
/// not one a repository creation template supports.
///
/// The type is spelled from [`DSSE_ENCRYPTION_TYPE`], the value the rule is enforced
/// against, so the sentence and the rule cannot drift apart; nothing else of the request
/// reaches it.
fn dsse_encryption_constraint() -> String {
    format!("Invalid encryption configuration: {DSSE_ENCRYPTION_TYPE} encryption is not supported.")
}

/// The refusal of such a template, for an operation that answers a [`Fault`]: the
/// configuration is the parameter at fault, as it is for the key that does not belong to
/// its type, and the constraint is the one above.
pub fn dsse_encryption_not_supported() -> Fault {
    super::invalid_parameter_at(
        ENCRYPTION_CONFIGURATION_PARAMETER,
        &dsse_encryption_constraint(),
    )
}

/// The same refusal as TEXT, for an operation that carries it on a modelled error of its
/// own rather than on a [`Fault`]. See [`encryption_key_not_for_type_clause`].
pub fn dsse_encryption_not_supported_clause() -> String {
    super::parameter_constraint(
        ENCRYPTION_CONFIGURATION_PARAMETER,
        &dsse_encryption_constraint(),
    )
}

/// The refusal of a request that pairs exclusion filters with an `imageTagMutability`
/// setting that has no exclusion to apply: the filter list is the parameter at fault, and
/// the constraint names the setting it was sent beside.
///
/// `setting` is the setting the request named, so the sentence states the one the caller
/// asked for — `MUTABLE`, which excludes nothing from overwriting, or `IMMUTABLE`, which
/// excludes nothing from protection.
pub fn exclusion_filters_not_allowed(setting: &str) -> Fault {
    super::invalid_parameter_at(
        EXCLUSION_FILTERS_PARAMETER,
        &format!(
            "ImageTagMutabilityExclusionFilters are not allowed when imageTagMutability is \
             set as {setting}"
        ),
    )
}

/// The refusal of a request that names an `imageTagMutability` setting whose exclusion the
/// filter list has to spell and sends no filters with it: the list is again the parameter at
/// fault — it is the one the request had to carry — and the constraint names the setting it
/// was left out beside.
///
/// `setting` is the setting the request named, so the sentence states the caller's own
/// `*_WITH_EXCLUSION` mode rather than one spelled into the message.
pub fn exclusion_filters_required(setting: &str) -> Fault {
    super::invalid_parameter_at(
        EXCLUSION_FILTERS_PARAMETER,
        &format!(
            "ImageTagMutabilityExclusionFilters can't be null when imageTagMutability is \
             set as {setting}"
        ),
    )
}

/// The member a refusal of an EMPTY image identifier names: the identifier STRUCTURE the
/// request carries, named by the SHAPE it holds (`ImageIdentifier`, in the lower-camel
/// spelling a parameter is named in) rather than by the input member that carries it —
/// what is at fault is the identifier as a whole, neither of its two members being there
/// to blame.
pub const IMAGE_IDENTIFIER_PARAMETER: &str = "imageIdentifier";

/// What an image identifier carrying neither of its members failed: it has to carry
/// something. Fixed text — the identifier is empty, so there is nothing of the request to
/// state in it.
const IMAGE_IDENTIFIER_NOT_EMPTY_CONSTRAINT: &str = "must not be empty";

/// The refusal of a request whose image identifier carries neither an `imageDigest` nor an
/// `imageTag`, for an operation that states a NON-EMPTY requirement on the identifier it
/// takes: the identifier is the parameter at fault, and the constraint is the one above.
///
/// An operation that states no such requirement does not refuse the identifier at all — it
/// resolves it against the repository, where an identifier addressing nothing is the lookup
/// miss [`super::Repo::resolve_image`] reports.
pub fn image_identifier_must_not_be_empty() -> Fault {
    super::invalid_parameter_at(
        IMAGE_IDENTIFIER_PARAMETER,
        IMAGE_IDENTIFIER_NOT_EMPTY_CONSTRAINT,
    )
}

/// What a request whose image identifier carries a tag and a digest that name two
/// DIFFERENT stored images failed: the tag does not map to the digest it was sent with.
///
/// Entirely fixed text — neither the tag, nor the digest, nor the images they name reach
/// it — so every refusal of this class reads the same words, whichever operation resolved
/// the identifier.
const IMAGE_TAG_DIGEST_MISMATCH_CONSTRAINT: &str = "Given tag does not map to the given digest";

/// The refusal of a request whose image identifier contradicts itself that way: the pair
/// AS A WHOLE is what ECR will not accept, so the clause names no member of it and states
/// the constraint above.
///
/// The rule lives where an identifier is resolved ([`super::Repo::resolve_image`]); only
/// its wording is here.
pub fn image_tag_does_not_map_to_digest() -> Fault {
    Fault::InvalidParameter(super::bare_parameter_constraint(
        IMAGE_TAG_DIGEST_MISMATCH_CONSTRAINT,
    ))
}

/// The member a refusal of a malformed image DIGEST names: the member of the identifier
/// that CARRIES the digest, whichever input member carries the identifier — the value at
/// fault is the digest itself, so a caller is pointed at the field it has to fix rather
/// than at the structure or the list the request wrapped it in.
pub const IMAGE_DIGEST_PARAMETER: &str = "imageDigest";

/// The expression ECR PUBLISHES for the content digest an image is addressed by: the
/// `<algorithm>:<hex>` form, with the lengths each half may run to.
///
/// The model constrains this class not at all —
/// `smithy_query(query="shape", shape="ImageDigest")` gives a plain string with no
/// `@length` and no `@pattern` — so the grammar a refusal states is the one ECR'S OWN
/// validator holds for the class, which is the expression listed here. It admits exactly
/// the form [`super::is_layer_digest`] reads a content digest as.
pub const IMAGE_DIGEST_EXPRESSION: &str = "[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}";

/// The refusal of a request whose image identifier carries a digest that is not a content
/// digest at all: the digest member is the parameter at fault, and the constraint is the
/// expression ECR publishes for the class.
///
/// Nothing of the request reaches the sentence — the requirement is the grammar a digest
/// has to satisfy, not the one value that missed it — so a caller reads the same refusal
/// whatever it submitted, and reads the grammar itself.
pub fn image_digest_malformed() -> Fault {
    super::invalid_parameter_at(
        IMAGE_DIGEST_PARAMETER,
        &published_expression_constraint(IMAGE_DIGEST_EXPRESSION),
    )
}

/// The expression ECR PUBLISHES for the TAG an image is addressed by: the characters a tag
/// may be made of and the number of them it may run to.
///
/// The model constrains this class by length alone —
/// `smithy_query(query="shape", shape="ImageTag")` gives `@length(min: 1, max: 300)` and no
/// `@pattern` — so the grammar a refusal states is the one ECR'S OWN validator holds for the
/// class, which is the expression listed here: it carries that bound inline, so a tag longer
/// than the class admits and a tag carrying a character it does not are stated as the one
/// requirement.
pub const IMAGE_TAG_EXPRESSION: &str = "^[a-zA-Z0-9-_.]{1,300}$";

/// The requirement words ECR states a value outside the expression it polices for the
/// value's class with: what the value had to satisfy, named as an expression.
const EXPRESSION_REQUIREMENT: &str = "must satisfy regular expression";

/// The constraint ECR'S OWN validation states for such a value: the expression as ECR
/// publishes it, inside the clause's own quotes.
///
/// The one spelling of that sentence, so the boundary walk's refusal of a class the model
/// constrains (`crate::service`) and a handler's refusal of a class it constrains not at
/// all ([`image_digest_malformed`]) state one requirement one way.
pub fn published_expression_constraint(expression: &str) -> String {
    format!("{EXPRESSION_REQUIREMENT} '{expression}'")
}

/// The same constraint for a value class ECR states the expression of BARE: the expression
/// alone, with no quoting around it. Whether a class is stated that way belongs to the
/// class and is decided where the classes are listed (`crate::service`); only the sentence
/// is here.
pub fn bare_expression_constraint(expression: &str) -> String {
    format!("{EXPRESSION_REQUIREMENT} {expression}")
}

/// The member a refusal of a repository creation template's tags names: the list the
/// template carries the tags it hands every repository it creates in.
pub const RESOURCE_TAGS_PARAMETER: &str = "resourceTags";

/// What a `resourceTags` list carrying more tags than a repository may hold failed: the
/// number of tags it may not exceed, which is the limit a repository's tags are held to
/// ([`super::MAX_TAGS`], "The maximum number of tags that can be applied to a repository
/// is 50") — the clause names that limit and nothing of the request.
fn resource_tags_limit_constraint() -> String {
    format!("must not exceed {} resource tags", super::MAX_TAGS)
}

/// The refusal of a `resourceTags` list carrying more distinct tag keys than one repository
/// may hold: the list is the parameter at fault, and the constraint is the one above.
///
/// A template's `resourceTags` is refused as a PARAMETER of the template rather than as the
/// repository tag limit ([`super::check_tag_count`]): the call is creating no repository
/// yet, so what the caller has to fix is the list it sent. The rule itself — how the tags
/// are counted and where the count is judged — lives where it is enforced
/// ([`super::check_resource_tag_count`]).
pub fn too_many_resource_tags() -> Fault {
    super::invalid_parameter_at(RESOURCE_TAGS_PARAMETER, &resource_tags_limit_constraint())
}

/// The constraint ECR states for a member holding an ARN that is not one: the KIND of ARN
/// the member carries and the value that is not one, rather than an expression quoted back
/// at the caller.
///
/// The one wording of that sentence, so the boundary walk over a member's `@pattern`
/// ([`crate::service`]) and a handler judging a member the model gives no pattern state it
/// alike. `kind` is the kind of ARN in words (`custom role`, `signing profile`), which the
/// boundary walk derives from the member's own name.
pub fn malformed_arn_constraint(kind: &str, value: &str) -> String {
    format!("The {kind} ARN '{value}' must be well formed")
}

/// The sentence ECR refuses a member naming the IAM role IT IS TO ASSUME with, when the
/// value names no role: Amazon ECR assumes a ROLE, so an ARN naming anything else is no
/// value the member can hold.
///
/// Fixed text — nothing of the request reaches it — and one sentence for every member of
/// that kind: a pull through cache rule's `customRoleArn` and `upstreamRoleArn`, and the
/// `customRoleArn` a repository creation template carries for Amazon ECR to create its
/// repositories under.
pub const INVALID_ROLE_ARN_MESSAGE: &str = "Invalid role ARN supplied in request.";

/// What is wrong with `value` as a member naming the role Amazon ECR is to assume — the
/// sentence above — and `None` where there is nothing wrong with it.
///
/// A member that is absent, and one holding the empty value its `@length(0..2048)` admits,
/// names NO role rather than a bad one: Amazon ECR then "use[s] the service-linked role"
/// (`customRoleArn`), so there is nothing to refuse. Anything else has to be an IAM role ARN
/// of this account, which is the one reading of such a value this service takes
/// ([`is_iam_role_arn`]).
pub fn role_arn_defect(value: Option<&str>) -> Option<&'static str> {
    let value = value.filter(|role| !role.trim().is_empty())?;
    (!super::is_iam_role_arn(value)).then_some(INVALID_ROLE_ARN_MESSAGE)
}
