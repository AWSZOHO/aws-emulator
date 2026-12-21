// SPDX-License-Identifier: CC0-1.0

//! The sentences IAM refuses a value it cannot read as the ONE thing a member must name
//! with — an IAM identity, or the account a simulation's resources belong to.
//!
//! One concern, held in one place: the two questions every such member asks of its value —
//! whether it stands for a SET of names ([`names_no_single_entity`]) and whether it names an
//! identity that could exist at all ([`entity_arn_names_no_identity`]) — and the three
//! measured sentences the operations taking one state their refusal in, so no two of them
//! word the same refusal two ways.

#[allow(unused_imports)]
use super::*;

/// The characters an IAM policy element matches a SET of values with: "the IAM policy
/// language supports the `*` and `?` wildcards" — `*` standing for any run of characters
/// and `?` for a single one. A value carrying either names a set rather than one thing.
const WILDCARDS: [char; 2] = ['*', '?'];

/// Whether `value` stands for a SET of names rather than for one thing: whether it carries
/// a wildcard anywhere ([`WILDCARDS`]).
///
/// The question every member that must name ONE thing asks of its value, whatever KIND of
/// thing that is — the account a simulation's resources belong to
/// (`SimulatePrincipalPolicy$ResourceOwner`), or a resource a supplied resource-based
/// policy is attached to (`SimulatePrincipalPolicy$ResourcePolicy`, "each resource in the
/// simulation is treated as if it had this policy attached"). Asked HERE, once, so those
/// members cannot disagree about what names one thing.
pub fn names_no_single_entity(value: &str) -> bool {
    value.contains(WILDCARDS)
}

/// How the policy SIMULATOR refuses a value supplied for a member that must name one IAM
/// user, group or role and cannot be read as one: the fixed text `Invalid ARN provided in
/// the request: ` followed by the value the request supplied.
///
/// Measured wording, and it is the simulator's sentence for every value it cannot use for
/// such a member — whether nothing of the value reads as an ARN, the ARN names another
/// resource, or it names an identity past a published length
/// ([`entity_arn_names_no_identity`]) — so the operations reading a principal or a simulated
/// caller
/// (`SimulatePrincipalPolicy`, `SimulateCustomPolicy`,
/// `GetContextKeysForPrincipalPolicy`) cannot word that refusal two ways. The operations
/// outside that family word their own
/// ([`entity_arn_unsupported_message`]): IAM states this refusal per operation, and which
/// sentence a caller sees is part of the wire contract of the operation it called.
pub fn arn_not_provided_message(value: &str) -> String {
    format!("Invalid ARN provided in the request: {value}")
}

/// How IAM refuses a value for a member that must name ONE thing when the value stands for
/// a SET of names ([`names_no_single_entity`]): the fixed text `Invalid Entity Arn: ` and
/// ` does not clearly define entity type and name.` around the value the request supplied.
///
/// Measured wording: the refusal states that the value pins neither the type nor the name
/// of the one thing the member has to name.
pub fn entity_arn_not_one_entity_message(value: &str) -> String {
    format!("Invalid Entity Arn: {value} does not clearly define entity type and name.")
}

/// The longest friendly NAME the ARN of an IAM USER can carry: `userNameType`, len 1..64
/// (`smithy_query(query="shape", shape="userNameType")`), which is the name the last segment
/// of the ARN's resource states ([`parse_entity_arn`]).
const MAX_USER_NAME_CHARACTERS: usize = 64;

/// The longest friendly NAME the ARN of an IAM GROUP can carry: `groupNameType`, len 1..128
/// (`smithy_query(query="shape", shape="groupNameType")`).
const MAX_GROUP_NAME_CHARACTERS: usize = 128;

/// The longest PATH the ARN of an IAM identity can carry, counted with the `/` that opens and
/// closes it: `pathType`, len 1..512 (`smithy_query(query="shape", shape="pathType")`), the
/// form `/` by itself satisfies at its minimum.
const MAX_ENTITY_PATH_CHARACTERS: usize = 512;

/// The longest friendly name an identity of `kind` can be held under, each from the shape
/// the model declares that kind's name as ([`MAX_USER_NAME_CHARACTERS`],
/// [`MAX_GROUP_NAME_CHARACTERS`], [`MAX_ROLE_NAME_CHARACTERS`]). The three differ, so the
/// length an ARN's identifier is read against is the one published for the kind the ARN
/// names.
fn max_entity_name_characters(kind: EntityKind) -> usize {
    match kind {
        EntityKind::User => MAX_USER_NAME_CHARACTERS,
        EntityKind::Group => MAX_GROUP_NAME_CHARACTERS,
        EntityKind::Role => MAX_ROLE_NAME_CHARACTERS,
    }
}

/// Whether `value` carries an IAM identity's ARN whose IDENTIFIER is outside the length IAM
/// publishes for the kind of identity it names — a friendly name past
/// [`max_entity_name_characters`] or a path past [`MAX_ENTITY_PATH_CHARACTERS`].
///
/// An ARN's own member bound (`arnType`, 20..2048) is about the ARN as a STRING; this is about
/// the identity the ARN addresses, which is held under a path and a friendly name with
/// published lengths of their own — so an ARN stating a longer one names no identity that
/// could ever exist, and is not an identity that happens to be missing. Such a value is one
/// IAM's ARN parser cannot read, which is the FIRST reading an operation taking the member
/// makes and the one whose refusal quotes nothing of the value ([`ARN_UNPARSEABLE`]); exactly
/// the reading a managed policy's ARN ([`policy_arn_identifier_past_published_length`]) and a
/// role template's ([`role_template_arn_identity_past_published_length`]) are taken by before
/// any lookup.
///
/// A value that is not an identity's ARN at all answers `false`: whether such a value is an
/// ARN, and whether the resource it names is one the member can address, are the readings the
/// operations do next, each with its own refusal.
pub fn entity_arn_identifier_past_published_length(value: &str) -> bool {
    parse_entity_arn(value).is_some_and(|parsed| {
        parsed.name.chars().count() > max_entity_name_characters(parsed.kind)
            || parsed.path.chars().count() > MAX_ENTITY_PATH_CHARACTERS
    })
}

/// Whether `value` names NO ONE IAM identity: it cannot be read as a user's, a group's or a
/// role's ARN at all ([`parse_entity_arn`]), or it states an identifier past the length IAM
/// publishes for the kind of identity it names
/// ([`entity_arn_identifier_past_published_length`]).
///
/// The question every member that must name one identity asks of its value, after the one
/// about a value standing for a SET of names ([`names_no_single_entity`]). It answers `true`
/// for BOTH readings of the member, so an operation whose refusal is worded differently by
/// which reading rejected the value asks that reading first.
pub fn entity_arn_names_no_identity(value: &str) -> bool {
    parse_entity_arn(value).is_none() || entity_arn_identifier_past_published_length(value)
}

/// How `ListPoliciesGrantingServiceAccess` refuses an `Arn` naming no identity whose
/// policies it could list: the fixed text `Invalid Entity Arn: ` and ` is not supported.`
/// around the value the request supplied.
///
/// Measured wording, and this operation's own: see [`arn_not_provided_message`] for the
/// sentence the simulator's members carry instead.
pub fn entity_arn_unsupported_message(value: &str) -> String {
    format!("Invalid Entity Arn: {value} is not supported.")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An identity ARN of this account, under `path`, naming an identity of `kind` whose
    /// friendly name is `characters` long.
    fn entity_arn(kind: EntityKind, path: &str, characters: usize) -> String {
        format!(
            "arn:aws:iam::{}:{}{path}{}",
            ::engine::emulator_account_id(),
            kind.resource_type(),
            "n".repeat(characters)
        )
    }

    /// RULE: the two readings a member taking an identity's ARN makes are separate questions —
    /// an identifier past a published length is one the ARN PARSER cannot read, while a value
    /// that is no identity ARN at all answers only the question about naming an identity, so an
    /// operation worded by which reading rejected the value can tell them apart.
    #[test]
    fn an_over_long_identifier_is_told_from_a_value_that_is_no_identity_arn() {
        let account = ::engine::emulator_account_id();
        // Rows: the value, whether its IDENTIFIER is past a published length, and whether it
        // names no identity — spanning a name past its length, a path past its length, a value
        // that is no ARN, an ARN of another resource type, and one that reads as an identity.
        let rows: Vec<(&str, String, bool, bool)> = vec![
            (
                "a user name one past the published maximum",
                entity_arn(EntityKind::User, "/", MAX_USER_NAME_CHARACTERS + 1),
                true,
                true,
            ),
            (
                "a path one past the published maximum",
                entity_arn(
                    EntityKind::User,
                    &format!("/{}/", "p".repeat(MAX_ENTITY_PATH_CHARACTERS - 1)),
                    1,
                ),
                true,
                true,
            ),
            (
                "a value that is no ARN at all",
                "not-an-arn-but-long-enough".to_string(),
                false,
                true,
            ),
            (
                "an ARN naming another resource type",
                format!("arn:aws:iam::{account}:policy/readable"),
                false,
                true,
            ),
            (
                "an identity's own ARN",
                entity_arn(EntityKind::Role, "/", MAX_ROLE_NAME_CHARACTERS),
                false,
                false,
            ),
        ];
        for (case, value, past_a_length, names_no_identity) in rows {
            assert_eq!(
                entity_arn_identifier_past_published_length(&value),
                past_a_length,
                "case {case:?}: expected past_a_published_length: {past_a_length}, got the \
                 opposite"
            );
            assert_eq!(
                entity_arn_names_no_identity(&value),
                names_no_identity,
                "case {case:?}: expected names_no_identity: {names_no_identity}, got the opposite"
            );
        }
    }

    /// RULE: an identity ARN's identifier is its path and its friendly name, each inside the
    /// length IAM publishes for the KIND of identity it names; a value past either published
    /// length names no identity that could exist, whatever else about the ARN is well formed.
    #[test]
    fn an_identifier_past_a_published_length_names_no_identity() {
        // Rows: each identity kind at its own published name length and one past it (the
        // three lengths differ, which is what makes the kind part of the reading), a name
        // under a path, the path itself at and past its published length, and the two values
        // this reading answers `true` for on their own — a value that is no ARN and an ARN
        // naming another resource type.
        let path_of = |characters: usize| format!("/{}/", "p".repeat(characters - 2));
        let rows: Vec<(String, String, bool)> = vec![
            (
                "a user name at the published maximum".to_string(),
                entity_arn(EntityKind::User, "/", MAX_USER_NAME_CHARACTERS),
                false,
            ),
            (
                "a user name one past the published maximum".to_string(),
                entity_arn(EntityKind::User, "/", MAX_USER_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a user name far past the published maximum".to_string(),
                entity_arn(EntityKind::User, "/", MAX_USER_NAME_CHARACTERS * 30),
                true,
            ),
            (
                "a group name at the published maximum".to_string(),
                entity_arn(EntityKind::Group, "/", MAX_GROUP_NAME_CHARACTERS),
                false,
            ),
            (
                "a group name one past the published maximum".to_string(),
                entity_arn(EntityKind::Group, "/", MAX_GROUP_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a role name at the published maximum".to_string(),
                entity_arn(EntityKind::Role, "/", MAX_ROLE_NAME_CHARACTERS),
                false,
            ),
            (
                "a role name one past the published maximum".to_string(),
                entity_arn(EntityKind::Role, "/", MAX_ROLE_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a role name past the GROUP maximum but inside its own".to_string(),
                entity_arn(EntityKind::Group, "/", MAX_ROLE_NAME_CHARACTERS + 1),
                false,
            ),
            (
                "a user name under a path, one past the published maximum".to_string(),
                entity_arn(EntityKind::User, "/eng/west/", MAX_USER_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a path at the published maximum".to_string(),
                entity_arn(EntityKind::User, &path_of(MAX_ENTITY_PATH_CHARACTERS), 1),
                false,
            ),
            (
                "a path one past the published maximum".to_string(),
                entity_arn(EntityKind::User, &path_of(MAX_ENTITY_PATH_CHARACTERS + 1), 1),
                true,
            ),
            (
                "a value that is no ARN at all".to_string(),
                "n".repeat(MAX_USER_NAME_CHARACTERS),
                true,
            ),
            (
                "an ARN naming another resource type".to_string(),
                format!(
                    "arn:aws:iam::{}:policy/readable",
                    ::engine::emulator_account_id()
                ),
                true,
            ),
        ];
        for (case, value, names_no_identity) in rows {
            assert_eq!(
                entity_arn_names_no_identity(&value),
                names_no_identity,
                "case {case:?}: expected names_no_identity: {names_no_identity}, got the \
                 opposite for a value of {} characters",
                value.chars().count()
            );
        }
    }
}
