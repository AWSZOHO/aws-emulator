// SPDX-License-Identifier: CC0-1.0

//! WHICH managed policy an ARN names, and when it names none because IAM's ARN parser
//! cannot read the identifier it carries.
//!
//! Every operation addressed by a `PolicyArn` has to decide whether two spellings of an ARN
//! are one policy: the store resolving the record, the catalog resolving a published entry,
//! the counts a reader derives, and the attachment sets an identity carries. The decision is
//! stated once here, so no two of them can read one ARN differently. The reading that comes
//! FIRST is stated here too ([`unreadable_policy_arn`]): a value whose identifier is outside
//! the length IAM publishes for a policy's path and friendly name is one that parser refuses,
//! so no operation carries it into a lookup.
//!
//! WHICH reading rejected a value is what a refusal of the member carries
//! ([`PolicyArnFormRefusal`]), because the class IAM answers it under follows from the
//! reading rather than from the operation: a value its ARN parser cannot read at all is the
//! query protocol's service-common validation fault, while an ARN that reads and names another
//! service or another resource type is the modelled invalid-input error of the operation that
//! was called.

#[allow(unused_imports)]
use super::*;

/// Whether `left` and `right` name the SAME managed policy.
///
/// IAM entity names "are not distinguished by case" ([`name_key`]), and a managed policy's
/// name is the LAST segment of its ARN, so an ARN spelling a policy's name in another case
/// names that policy — the name the account enforces uniqueness on is the name every reader
/// resolves by. Every other part of the ARN is compared as written: the partition, the
/// account that owns the policy, the resource type and the PATH it is filed under are part
/// of WHICH policy is named rather than of how it is spelled, which is why only the segment
/// after the last `/` is folded.
///
/// A value that is not a managed-policy ARN is not this question's business, so two such
/// values are compared literally: an operation taking a `PolicyArn` refuses a value it
/// cannot read as one before it asks.
pub fn same_policy_arn(left: &str, right: &str) -> bool {
    if parse_policy_arn(left).is_none() || parse_policy_arn(right).is_none() {
        return left == right;
    }
    match (left.rfind('/'), right.rfind('/')) {
        (Some(left_slash), Some(right_slash)) => {
            left[..=left_slash] == right[..=right_slash]
                && name_key(&left[left_slash + 1..]) == name_key(&right[right_slash + 1..])
        }
        _ => left == right,
    }
}

/// The ARN the attachment set `attached` holds for the policy `arn` names — the spelling the
/// attach that wrote it carried — or `None` when the set carries no attachment of it.
///
/// An attachment is held under the ARN the attach named, and `ListAttachedUserPolicies` and
/// its peers report it back as it was written; which POLICY it is, though, is
/// [`same_policy_arn`]'s question, so one policy can never be attached twice under two
/// spellings of its ARN.
pub fn attached_policy_arn<'a>(
    attached: &'a AttachedPolicyArns,
    arn: &str,
) -> Option<&'a String> {
    attached.iter().find(|held| same_policy_arn(held, arn))
}

/// Whether the attachment set `attached` carries the policy `arn` names, however the ARN it
/// was attached under is spelled ([`attached_policy_arn`]).
pub fn holds_policy_arn(attached: &AttachedPolicyArns, arn: &str) -> bool {
    attached_policy_arn(attached, arn).is_some()
}

/// The longest friendly NAME a managed policy's ARN can carry: "`PolicyName`
/// (policyNameType, len 1..128)" (`smithy_query(query="shape", shape="policyNameType")`),
/// which is the name the last segment of the ARN's resource states
/// ([`parse_policy_arn`]).
const MAX_POLICY_NAME_CHARACTERS: usize = 128;

/// The longest PATH a managed policy's ARN can carry, counted with the `/` that opens and
/// closes it: "`policyPathType`, len 1..512" (`smithy_query(query="shape",
/// shape="policyPathType")`), the form `/` by itself satisfies at its minimum.
const MAX_POLICY_PATH_CHARACTERS: usize = 512;

/// Whether `value` carries an IAM managed-policy ARN whose identifier is outside the length
/// IAM publishes for one — a friendly name past [`MAX_POLICY_NAME_CHARACTERS`] or a path past
/// [`MAX_POLICY_PATH_CHARACTERS`].
///
/// The whole value stays inside `arnType`'s own 20..2048 bound, which is why the model-level
/// walk admits it: that bound is about the ARN as a STRING, while this is about the resource
/// the ARN addresses. A policy is identified by its path and its friendly name, each with a
/// published length of its own, and an ARN stating an identifier longer than those lengths
/// names no policy that could ever exist — so it is not a policy that happens to be missing.
///
/// A value that is not a managed-policy ARN at all answers `false`: whether such a value is
/// an ARN, and whether the resource it names is one the member can address, are the readings
/// the operations do next, each with its own refusal.
pub fn policy_arn_identifier_past_published_length(value: &str) -> bool {
    parse_policy_arn(value).is_some_and(|parsed| {
        parsed.policy_name.chars().count() > MAX_POLICY_NAME_CHARACTERS
            || parsed.path.chars().count() > MAX_POLICY_PATH_CHARACTERS
    })
}

/// How an operation addressed by a `PolicyArn` refuses a value whose identifier IAM's ARN
/// parser cannot read ([`policy_arn_identifier_past_published_length`]), or `None` when the
/// value is one it can.
///
/// The parser's own statement: the sentence states the ARN it managed to read between two
/// fixed halves, and there is no reading, so the slot renders empty ([`ARN_UNPARSEABLE`]).
/// It is the FIRST of the readings every operation taking the member makes, and a value no
/// parser could read is the class IAM answers with the query protocol's service-common
/// validation fault ([`PolicyArnFormRefusal::Unreadable`]).
///
/// ONE statement for the whole family, reached by every operation that resolves a
/// `PolicyArn`, so the parsing step cannot word its refusal one way for an attach and another
/// way for a read, and none of them can leave it out.
pub fn unreadable_policy_arn(value: &str) -> Option<PolicyArnFormRefusal> {
    policy_arn_identifier_past_published_length(value)
        .then(|| PolicyArnFormRefusal::Unreadable(ARN_UNPARSEABLE.to_string()))
}

/// WHICH refusal the FORM of a value supplied for a member that must name a managed policy
/// earns it — the reading that rejected the value, which is what decides the CLASS the
/// operation answers it under, carrying the sentence that reading states.
///
/// IAM takes such a member in two readings, and answers them as two different classes. A value
/// its ARN parser cannot read at all — not an ARN ([`is_arn`]), or an identifier past the
/// length IAM publishes for a policy ([`unreadable_policy_arn`]) — never reaches the service's
/// own vocabulary at all, and is refused with the query protocol's service-common validation
/// fault ([`crate::scaffolded::Scaffolded::validation_error`], `<Code>ValidationError</Code>`).
/// A value that IS an ARN and merely names another service or another resource type reached
/// IAM's own reading of the member and failed it, which is the modelled "invalid or
/// out-of-range value … supplied for an input parameter" of the operation that was called
/// (`InvalidInputException`, whose `awsQueryError` renders `<Code>InvalidInput</Code>`).
///
/// The operations that must decide a policy's ATTACHABILITY read the value before anything
/// else can be said about it, and answer BOTH readings as the validation fault
/// ([`PolicyArnFormRefusal::validation_fault`]); every other operation taking the member
/// answers each reading in its own class ([`PolicyArnFormRefusal::answered`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyArnFormRefusal {
    /// The value is one IAM's ARN parser cannot read, carrying the sentence that reading
    /// states.
    Unreadable(String),
    /// The value is an ARN naming another service or another resource type, carrying the
    /// sentence that reading states.
    OtherResource(String),
}

impl PolicyArnFormRefusal {
    /// The sentence IAM states this refusal in, whichever class answers it.
    pub fn message(self) -> String {
        match self {
            Self::Unreadable(message) | Self::OtherResource(message) => message,
        }
    }

    /// This refusal in the error channel of an operation that answers its OWN modelled
    /// invalid-input shape for an ARN naming another resource, given that shape's constructor.
    ///
    /// Every reader and writer of a `PolicyArn` but the attachability family: a value the ARN
    /// parser could not read is the service-common validation fault, while an ARN that reads
    /// and names another service or resource type is the operation's modelled client-input
    /// error, which is the code those operations' recorded refusals carry.
    pub fn answered<E>(
        self,
        invalid_input: impl FnOnce(String) -> E,
    ) -> crate::scaffolded::Scaffolded<E> {
        match self {
            Self::Unreadable(message) => crate::scaffolded::Scaffolded::validation_error(message),
            Self::OtherResource(message) => {
                crate::scaffolded::Scaffolded::Modeled(invalid_input(message))
            }
        }
    }

    /// This refusal in the error channel of an operation of the ATTACHABILITY family — the
    /// ones modelling `PolicyNotAttachableException` and the members naming a policy to BOUND
    /// an identity with — which answer every reading of the member with the query protocol's
    /// service-common validation fault.
    pub fn validation_fault<E>(self) -> crate::scaffolded::Scaffolded<E> {
        crate::scaffolded::Scaffolded::validation_error(self.message())
    }
}

/// WHICH sentence an operation reading a managed-policy ARN states a value it cannot read as
/// one in — the one thing those refusals differ in across the operations taking the member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyArnWording {
    /// The operations that must decide whether the ARN names an ATTACHABLE policy — the ones
    /// modelling `PolicyNotAttachableException`, which read the value before anything else
    /// can be said about it — NAME the value ([`arn_not_valid`]) whichever reading rejected
    /// it. The members that name a POLICY to bound an identity with
    /// (`CreateUser$PermissionsBoundary` and its peers) are worded the same way.
    NamesTheValue,
    /// Every other reader hands a value it cannot read as an ARN at all to IAM's generic ARN
    /// parser, whose refusal quotes nothing of it ([`ARN_UNPARSEABLE`]); a value that IS an
    /// ARN and names another service or resource type is named all the same.
    GenericParser,
}

/// WHICH managed policy `value` names, or the refusal the FORM of the member earns it.
///
/// Every reading of that form, in the order IAM decides them: an identifier past the length
/// IAM publishes for a policy ([`unreadable_policy_arn`]), a value that is not an ARN at all
/// ([`is_arn`]) and an ARN naming another service or another resource type
/// ([`parse_policy_arn`]) are each a value whose form the member cannot take. WHICH of them
/// rejected the value is what the refusal carries ([`PolicyArnFormRefusal`]), because the
/// class the operation answers it under follows from the reading; only the SENTENCE goes by
/// the operation (`wording`).
///
/// ONE decision for the whole family, so no two operations taking the member can read a
/// wrong ARN form differently, and the operation that goes on to read the policy's path or
/// its friendly name out of the ARN reads the parts this one already took.
pub fn read_policy_arn(
    value: &str,
    wording: PolicyArnWording,
) -> Result<PolicyArn, PolicyArnFormRefusal> {
    if let Some(refusal) = unreadable_policy_arn(value) {
        return Err(refusal);
    }
    parse_policy_arn(value).ok_or_else(|| {
        if is_arn(value) {
            PolicyArnFormRefusal::OtherResource(arn_not_valid(value))
        } else if wording == PolicyArnWording::NamesTheValue {
            PolicyArnFormRefusal::Unreadable(arn_not_valid(value))
        } else {
            PolicyArnFormRefusal::Unreadable(ARN_UNPARSEABLE.to_string())
        }
    })
}

/// [`read_policy_arn`] for an operation that needs only the refusal: `None` when `value`
/// reads as a managed policy's ARN, the refusal its form earns it otherwise.
pub fn policy_arn_form_refusal(
    value: &str,
    wording: PolicyArnWording,
) -> Option<PolicyArnFormRefusal> {
    read_policy_arn(value, wording).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a managed-policy ARN's identifier is its path and friendly name, each inside the
    /// length IAM publishes for one; a value past either published length is one the ARN
    /// parser cannot read, whatever else about the ARN is well formed.
    #[test]
    fn an_identifier_past_a_published_length_cannot_be_read() {
        let account = ::engine::emulator_account_id();
        // Rows: where the over-long part sits (the name, the name under a path, the path
        // itself), each against the longest value the published length admits.
        let name_of = |characters: usize| {
            format!("arn:aws:iam::{account}:policy/{}", "n".repeat(characters))
        };
        let under_a_path = |characters: usize| {
            format!("arn:aws:iam::{account}:policy/team/{}", "n".repeat(characters))
        };
        // A path of `characters` counted with its opening and closing `/`, under which the
        // name is the shortest the model admits.
        let path_of = |characters: usize| {
            format!(
                "arn:aws:iam::{account}:policy/{}/n",
                "p".repeat(characters - 2)
            )
        };
        let rows: Vec<(String, String, bool)> = vec![
            (
                "a name at the published maximum".to_string(),
                name_of(MAX_POLICY_NAME_CHARACTERS),
                false,
            ),
            (
                "a name one past the published maximum".to_string(),
                name_of(MAX_POLICY_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a name under a path, one past the published maximum".to_string(),
                under_a_path(MAX_POLICY_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a path at the published maximum".to_string(),
                path_of(MAX_POLICY_PATH_CHARACTERS),
                false,
            ),
            (
                "a path one past the published maximum".to_string(),
                path_of(MAX_POLICY_PATH_CHARACTERS + 1),
                true,
            ),
            (
                "a value that is no ARN at all".to_string(),
                "n".repeat(MAX_POLICY_NAME_CHARACTERS + 1),
                false,
            ),
            (
                "an ARN naming another resource type, past the policy name's length"
                    .to_string(),
                format!(
                    "arn:aws:iam::{account}:role/{}",
                    "n".repeat(MAX_POLICY_NAME_CHARACTERS + 1)
                ),
                false,
            ),
        ];
        for (case, value, unreadable) in rows {
            assert_eq!(
                policy_arn_identifier_past_published_length(&value),
                unreadable,
                "case {case:?}: expected unreadable: {unreadable}, got the opposite for a value \
                 of {} characters",
                value.chars().count()
            );
            let refusal = unreadable_policy_arn(&value);
            assert_eq!(
                refusal,
                unreadable.then(|| PolicyArnFormRefusal::Unreadable(ARN_UNPARSEABLE.to_string())),
                "case {case:?}: the refusal must follow the reading"
            );
        }
    }

    /// RULE: which reading rejected the value decides the class the refusal is answered
    /// under — a value IAM's ARN parser cannot read is its own class, while an ARN that reads
    /// and names another service or another resource type is the one the operation's modelled
    /// client-input error classifies.
    #[test]
    fn the_reading_that_rejected_the_value_decides_the_class() {
        let account = ::engine::emulator_account_id();
        // Rows: how the value misses the form, the value, and the reading that rejects it.
        let rows: Vec<(&str, String, PolicyArnFormRefusal)> = vec![
            (
                "no `arn:` frame at all",
                "this-is-not-an-arn-at-all".to_string(),
                PolicyArnFormRefusal::Unreadable(ARN_UNPARSEABLE.to_string()),
            ),
            (
                "an identifier past the published length",
                format!("arn:aws:iam::{account}:policy/{}", "n".repeat(129)),
                PolicyArnFormRefusal::Unreadable(ARN_UNPARSEABLE.to_string()),
            ),
            (
                "an IAM ARN naming another resource type",
                format!("arn:aws:iam::{account}:role/not-a-policy"),
                PolicyArnFormRefusal::OtherResource(arn_not_valid(&format!(
                    "arn:aws:iam::{account}:role/not-a-policy"
                ))),
            ),
            (
                "another service's ARN",
                "arn:aws:s3:::a-bucket-named-here".to_string(),
                PolicyArnFormRefusal::OtherResource(arn_not_valid(
                    "arn:aws:s3:::a-bucket-named-here",
                )),
            ),
        ];
        for (case, value, expected) in rows {
            let refusal = policy_arn_form_refusal(&value, PolicyArnWording::GenericParser);
            assert_eq!(
                refusal,
                Some(expected.clone()),
                "case {case:?}: expected {expected:?} for {value:?}"
            );
        }

        // The ARN of a policy the account could hold is read rather than refused.
        let readable = format!("arn:aws:iam::{account}:policy/team/ReadOnly");
        assert!(
            policy_arn_form_refusal(&readable, PolicyArnWording::GenericParser).is_none(),
            "a managed policy's own ARN must be read, got a refusal for {readable:?}"
        );
    }
}
