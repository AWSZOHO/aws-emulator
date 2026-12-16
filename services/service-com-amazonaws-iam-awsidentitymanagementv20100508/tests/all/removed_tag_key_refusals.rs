// SPDX-License-Identifier: CC0-1.0

//! WHICH `TagKeys` lists an untag call refuses, and what it answers them with, end to end over
//! the awsQuery wire.
//!
//! RULE under test: the key list an `Untag*` call names the tags to REMOVE in is judged before
//! any state is read or written, by two rules that hold for every operation taking one —
//! every entry must name something, and no entry may address the namespace AWS reserves for
//! its own system tags. Either refusal is HTTP 400 with the error code the operation's
//! "invalid or out-of-range value … supplied for an input parameter" class renders
//! (`InvalidInput`), carries IAM's fixed sentence for its class, and removes nothing: the
//! resource addressed still holds exactly the tags it held. A key the resource does NOT hold
//! is not one of those refusals — "the tags with matching keys are removed" models no error
//! for a key that matches nothing — and neither is a key named twice, because one removal
//! asked for twice is the same removal.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: which
//! operation takes the list and how it addresses its resource (by entity name, by serial
//! number, by ARN), which kind of resource's tags the keys are for (a principal's and four
//! other resources'), the capitalisation of the reserved prefix, where the offending entry
//! sits in the list, and how long the list is. No single row is the specification.
//!
//! A SECOND rule, about the value those three MFA-device operations address a device by: the
//! serial "is the same as the ARN" for a virtual device, so a serial that cannot be read as a
//! device's ARN names no device that could exist and is answered with IAM's ARN rejection
//! NAMING the value, while a serial that IS such an ARN and simply names no held device is
//! answered with the device-absent sentence. Both are the modelled absence (HTTP 404
//! `NoSuchEntity`); the sentence is the only thing telling a caller "that is not an ARN" from
//! "that device is gone".
//!
//! The expectations are the LITERAL sentences, written out here rather than read from the
//! service's own constants, which cannot tell a wrong sentence from a right one. The awsQuery
//! harness (router, call, element, elements, error_code) is the one
//! `tests/all/user_lifecycle.rs` owns.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// The code the operation's own modelled client-input error renders on this wire:
/// `InvalidInputException` carries `awsQueryError` code `InvalidInput`.
const INPUT_REFUSAL_CODE: &str = "InvalidInput";

/// IAM's sentence for a `TagKeys` entry addressing the namespace AWS reserves.
const RESERVED_SENTENCE: &str = "The provided tag keys must not start with any case of \
     \"aws:\", e.g. \"AWS:\", \"Aws:\", etc. since they are reserved AWS system tag keys.";

/// IAM's sentence for a `TagKeys` entry that names nothing at all.
const EMPTY_SENTENCE: &str = "The provided tag keys must not be null/empty.";

/// A permission document the fixture managed policy carries. No assertion here is about it.
const SOME_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iam:ListUsers","Resource":"*"}]}"#;

/// The tags every fixture resource is created with, so a refused removal has something to
/// leave behind.
const HELD: &[(&str, &str)] = &[("env", "prod"), ("owner", "sre")];

/// A trust policy `CreateRole` accepts: the account's own principal.
fn trust_policy() -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{}:root"}},"Action":"sts:AssumeRole"}}]}}"#,
        account_id()
    )
}

/// One untag operation under test: the resource it removes tags from, how it is addressed,
/// and the listing a later caller reads that resource's tags back through.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// `UntagUser`, addressed by an entity name, on a PRINCIPAL's tags.
    User,
    /// `UntagRole`, addressed by an entity name, on a PRINCIPAL's tags.
    Role,
    /// `UntagInstanceProfile`, addressed by an entity name.
    InstanceProfile,
    /// `UntagPolicy`, addressed by the policy's ARN.
    Policy,
    /// `UntagMFADevice`, addressed by the device's serial number, which is its ARN.
    MfaDevice,
    /// `UntagOpenIDConnectProvider`, addressed by the provider's ARN.
    OpenIdConnectProvider,
}

impl Target {
    /// Every target, so one table spans both tag surfaces and all three ways an untag call
    /// addresses its resource.
    const ALL: &'static [Self] = &[
        Self::User,
        Self::Role,
        Self::InstanceProfile,
        Self::Policy,
        Self::MfaDevice,
        Self::OpenIdConnectProvider,
    ];

    /// The awsQuery `Action` the row's refusal comes from.
    fn action(self) -> &'static str {
        match self {
            Self::User => "UntagUser",
            Self::Role => "UntagRole",
            Self::InstanceProfile => "UntagInstanceProfile",
            Self::Policy => "UntagPolicy",
            Self::MfaDevice => "UntagMFADevice",
            Self::OpenIdConnectProvider => "UntagOpenIDConnectProvider",
        }
    }

    /// The listing this resource's tags are read back through.
    fn listing(self) -> &'static str {
        match self {
            Self::User => "ListUserTags",
            Self::Role => "ListRoleTags",
            Self::InstanceProfile => "ListInstanceProfileTags",
            Self::Policy => "ListPolicyTags",
            Self::MfaDevice => "ListMFADeviceTags",
            Self::OpenIdConnectProvider => "ListOpenIDConnectProviderTags",
        }
    }

    /// The member the resource is addressed by, in both the untag call and its listing.
    fn member(self) -> &'static str {
        match self {
            Self::User => "UserName",
            Self::Role => "RoleName",
            Self::InstanceProfile => "InstanceProfileName",
            Self::Policy => "PolicyArn",
            Self::MfaDevice => "SerialNumber",
            Self::OpenIdConnectProvider => "OpenIDConnectProviderArn",
        }
    }

    /// Create the resource this row removes tags from, carrying [`HELD`], and answer the
    /// value its member is addressed by.
    async fn fixture(self, router: &MultiServiceRouter, name: &str) -> String {
        let tags = tag_parameters(HELD);
        let mut params: Vec<(String, String)> = Vec::new();
        let action = match self {
            Self::User => {
                params.push(owned("UserName", name));
                "CreateUser"
            }
            Self::Role => {
                params.push(owned("RoleName", name));
                params.push(owned("AssumeRolePolicyDocument", &trust_policy()));
                "CreateRole"
            }
            Self::InstanceProfile => {
                params.push(owned("InstanceProfileName", name));
                "CreateInstanceProfile"
            }
            Self::Policy => {
                params.push(owned("PolicyName", name));
                params.push(owned("PolicyDocument", SOME_DOCUMENT));
                "CreatePolicy"
            }
            Self::MfaDevice => {
                params.push(owned("VirtualMFADeviceName", name));
                "CreateVirtualMFADevice"
            }
            Self::OpenIdConnectProvider => {
                params.push(owned("Url", &format!("https://{name}.example.org")));
                "CreateOpenIDConnectProvider"
            }
        };
        params.extend(tags);
        let (status, body) = call(router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "the fixture {action} must succeed, got {status}: {body}"
        );
        match self {
            Self::User | Self::Role | Self::InstanceProfile => name.to_string(),
            Self::Policy => element(&body, "Arn"),
            Self::MfaDevice => element(&body, "SerialNumber"),
            Self::OpenIdConnectProvider => element(&body, "OpenIDConnectProviderArn"),
        }
    }
}

/// One key list a row supplies: the case it stands for, the keys in request order, and the
/// sentence IAM refuses it with (`None` when the list is one the service takes).
struct KeyList {
    case: &'static str,
    keys: &'static [&'static str],
    refusal: Option<&'static str>,
}

/// The key lists every target is driven with.
///
/// Rows span the reserved prefix in each capitalisation IAM's own sentence names and one it
/// does not (`aWs:`), the offending entry first, in the middle and last, a list of one and a
/// list of four, and the empty-entry rule beside it — plus the lists the rule ADMITS, which
/// is what makes the refusals above about the list rather than about the request's shape.
const LISTS: &[KeyList] = &[
    KeyList {
        case: "the only key, in the reserved namespace",
        keys: &["aws:cloudformation:stack-name"],
        refusal: Some(RESERVED_SENTENCE),
    },
    KeyList {
        case: "the reserved prefix in upper case",
        keys: &["AWS:created-by"],
        refusal: Some(RESERVED_SENTENCE),
    },
    KeyList {
        case: "the reserved prefix capitalised",
        keys: &["Aws:created-by"],
        refusal: Some(RESERVED_SENTENCE),
    },
    KeyList {
        case: "the reserved prefix in a mixed case the sentence does not name",
        keys: &["aWs:created-by"],
        refusal: Some(RESERVED_SENTENCE),
    },
    KeyList {
        case: "a reserved key first in a list of four",
        keys: &["aws:cost-centre", "env", "owner", "team"],
        refusal: Some(RESERVED_SENTENCE),
    },
    KeyList {
        case: "a reserved key last in a list of four",
        keys: &["env", "owner", "team", "aws:cost-centre"],
        refusal: Some(RESERVED_SENTENCE),
    },
    KeyList {
        case: "one key the resource holds",
        keys: &["env"],
        refusal: None,
    },
    KeyList {
        case: "a key the resource does not hold",
        keys: &["never-set-on-anything"],
        refusal: None,
    },
    KeyList {
        case: "one key named twice",
        keys: &["env", "env"],
        refusal: None,
    },
    KeyList {
        case: "a key whose text merely begins with the reserved word",
        keys: &["awsome"],
        refusal: None,
    },
];

/// RULE over every (operation, refused list) pair: HTTP 400 `InvalidInput` carrying IAM's
/// sentence for the class, and the addressed resource still holding every tag it held.
#[tokio::test]
async fn a_key_list_the_service_cannot_take_is_refused_before_anything_is_removed() {
    let router = router();

    for (row, target) in Target::ALL.iter().enumerate() {
        let addressed = target
            .fixture(&router, &format!("refused-keys-{row}"))
            .await;
        for list in LISTS.iter().filter(|list| list.refusal.is_some()) {
            let expected = list.refusal.expect("a refused row");
            let case = format!("{} refusing {}", target.action(), list.case);
            let mut params = vec![owned(target.member(), &addressed)];
            params.extend(key_parameters(list.keys));
            let (status, body) = call(&router, target.action(), &borrowed(&params)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, INPUT_REFUSAL_CODE,
                "case {case:?}: expected {INPUT_REFUSAL_CODE}, got {code:?}: {body}"
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );

            // Nothing was removed: the resource still reports both held keys.
            assert_eq!(
                held_keys(&router, *target, &addressed).await,
                vec!["env".to_string(), "owner".to_string()],
                "case {case:?}: a refused removal must leave the held set alone"
            );
        }
    }
}

/// RULE: an untag call that provides no tag key at all — a list with no entry in it, which
/// the query protocol spells as the member's own name with nothing after it — names nothing to
/// remove and is refused with IAM's sentence for that class, removing nothing. (A list whose
/// ENTRY carries no text never reaches this reading: `tagKeyType` publishes a minimum length
/// of 1 and a pattern that admits no empty string, so the constraint walk answers it first.)
#[tokio::test]
async fn a_call_providing_no_tag_key_at_all_is_refused() {
    let router = router();

    for (row, target) in Target::ALL.iter().enumerate() {
        let addressed = target.fixture(&router, &format!("no-keys-{row}")).await;
        let case = format!("{} with an empty key list", target.action());
        let (status, body) = call(
            &router,
            target.action(),
            &[(target.member(), addressed.as_str()), ("TagKeys", "")],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, INPUT_REFUSAL_CODE,
            "case {case:?}: expected {INPUT_REFUSAL_CODE}, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, EMPTY_SENTENCE,
            "case {case:?}: expected {EMPTY_SENTENCE:?}, got {message:?}"
        );
        assert_eq!(
            held_keys(&router, *target, &addressed).await,
            vec!["env".to_string(), "owner".to_string()],
            "case {case:?}: a refused removal must leave the held set alone"
        );
    }
}

/// RULE's control: a key list the rules ADMIT is served by every one of those operations —
/// including a key the resource does not hold and a key named twice, neither of which the
/// removal models an error for — so what the refusals above answer is the list and not the
/// shape of the request.
#[tokio::test]
async fn an_admissible_key_list_removes_exactly_the_keys_it_names() {
    let router = router();

    for (row, target) in Target::ALL.iter().enumerate() {
        for (column, list) in LISTS
            .iter()
            .enumerate()
            .filter(|(_, list)| list.refusal.is_none())
        {
            let addressed = target
                .fixture(&router, &format!("served-keys-{row}-{column}"))
                .await;
            let case = format!("{} serving {}", target.action(), list.case);
            let mut params = vec![owned(target.member(), &addressed)];
            params.extend(key_parameters(list.keys));
            let (status, body) = call(&router, target.action(), &borrowed(&params)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status}: {body}"
            );

            // What is left is exactly the held keys the request did not name.
            let expected: Vec<String> = HELD
                .iter()
                .map(|(key, _)| (*key).to_string())
                .filter(|key| !list.keys.contains(&key.as_str()))
                .collect();
            assert_eq!(
                held_keys(&router, *target, &addressed).await,
                expected,
                "case {case:?}: expected the remaining keys {expected:?}"
            );
        }
    }
}

/// RULE: the three operations addressing a virtual MFA device by its serial number read that
/// serial as the device's ARN, so a value that is not one names no device that could exist
/// and is answered with IAM's ARN rejection NAMING the value, while a serial that IS a device
/// ARN and names no held device is answered with the device-absent sentence. Both are the
/// modelled absence, HTTP 404 `NoSuchEntity`.
#[tokio::test]
async fn a_serial_that_is_no_device_arn_is_answered_on_the_value() {
    let router = router();
    let account = account_id();

    // Rows span the ways a serial misses the form of a device's ARN — no `arn:` frame at
    // all, a hardware device's own serial, an ARN of another IAM resource type, an ARN of
    // another service, an `mfa` ARN with no name after its path — against the two that READ
    // as one: an `mfa` ARN the account never held, and one under another path. Each
    // satisfies `serialNumberType` (len 9..256, pattern `^[\w+=/:,.@-]+$`), so the HANDLER
    // is what answers.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a value with no arn: frame at all",
            "not-an-arn-at-all".to_string(),
            arn_not_valid("not-an-arn-at-all"),
        ),
        (
            "a hardware device's own serial",
            "GAHT12345678".to_string(),
            arn_not_valid("GAHT12345678"),
        ),
        (
            "an IAM ARN naming another resource type",
            format!("arn:aws:iam::{account}:user/not-a-device"),
            arn_not_valid(&format!("arn:aws:iam::{account}:user/not-a-device")),
        ),
        (
            "another service's ARN",
            "arn:aws:sns:us-east-1:123456789012:mfa/topic".to_string(),
            arn_not_valid("arn:aws:sns:us-east-1:123456789012:mfa/topic"),
        ),
        (
            "an mfa ARN with no name after its path",
            format!("arn:aws:iam::{account}:mfa/team/"),
            arn_not_valid(&format!("arn:aws:iam::{account}:mfa/team/")),
        ),
        (
            "an mfa ARN the account never held",
            format!("arn:aws:iam::{account}:mfa/never-created"),
            device_absent(&format!("arn:aws:iam::{account}:mfa/never-created")),
        ),
        (
            "an mfa ARN under another path",
            format!("arn:aws:iam::{account}:mfa/elsewhere/never-created"),
            device_absent(&format!(
                "arn:aws:iam::{account}:mfa/elsewhere/never-created"
            )),
        ),
    ];

    for (case, serial, expected) in rows {
        for action in ["TagMFADevice", "UntagMFADevice", "ListMFADeviceTags"] {
            let mut params = vec![owned("SerialNumber", &serial)];
            match action {
                "TagMFADevice" => params.extend(tag_parameters(&[("owner", "ops")])),
                "UntagMFADevice" => params.extend(key_parameters(&["owner"])),
                _ => {}
            }
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            let case = format!("{action} with {case}");
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404, got {status}: {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "NoSuchEntity",
                "case {case:?}: expected NoSuchEntity, got {code:?}: {body}"
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The control: a device the account DOES hold is addressed by the same member and its
    // tags are served, so the refusals above are about the value rather than about the
    // member.
    let serial = Target::MfaDevice
        .fixture(&router, "held-device-for-serial-rows")
        .await;
    assert_eq!(
        held_keys(&router, Target::MfaDevice, &serial).await,
        vec!["env".to_string(), "owner".to_string()],
        "the held device's tags must be served through the same member"
    );
}

/// IAM's ARN rejection for a value supplied where a device's ARN belongs.
fn arn_not_valid(serial_number: &str) -> String {
    format!("Invalid ARN: {serial_number}.")
}

/// IAM's device-absent sentence, for a serial that READS as a device's ARN.
fn device_absent(serial_number: &str) -> String {
    format!("MFA Device with serial number {serial_number} does not exist.")
}

/// The tag keys the addressed resource holds, in the order its listing reports them.
async fn held_keys(router: &MultiServiceRouter, target: Target, addressed: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        target.listing(),
        &[(target.member(), addressed)],
    )
    .await;
    assert_eq!(
        status, 200,
        "{} must be served, got {status}: {body}",
        target.listing()
    );
    elements(&body, "Key")
}

/// One owned form parameter.
fn owned(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// The parameters as the harness takes them.
fn borrowed(params: &[(String, String)]) -> Vec<(&str, &str)> {
    params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// The `TagKeys.member.N` parameters for `keys`, as the query protocol flattens a key list.
fn key_parameters(keys: &[&str]) -> Vec<(String, String)> {
    keys.iter()
        .enumerate()
        .map(|(at, key)| (format!("TagKeys.member.{}", at + 1), (*key).to_string()))
        .collect()
}

/// The `Tags.member.N.{Key,Value}` parameters for `tags`.
fn tag_parameters(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .enumerate()
        .flat_map(|(at, (key, value))| {
            [
                (format!("Tags.member.{}.Key", at + 1), (*key).to_string()),
                (format!("Tags.member.{}.Value", at + 1), (*value).to_string()),
            ]
        })
        .collect()
}
