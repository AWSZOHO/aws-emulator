// SPDX-License-Identifier: CC0-1.0

//! The SKILLS a harness invocation runs with: where each one keeps its instructions, whether
//! the harness's execution role may fetch them, and what was fetched.
//!
//! A skill is "a skill available to the agent", and `HarnessSkill` is a union of the four
//! places one keeps its instructions — a filesystem path of the runtime, an Amazon S3 URI, a
//! git repository, and the skills baked into the runtime itself (source:
//! `smithy_query(query="shape", shape="HarnessSkill,HarnessSkillS3Source")`). Exactly one of
//! them is somewhere this emulator reaches: the object store it holds itself. A skill stored
//! there is therefore FETCHED before the agent loop runs, and the instructions it holds go into
//! the prompt the turn is composed over, so a harness configured with a skill runs with what
//! that skill says rather than with a member nothing read. A skill naming any of the other
//! three is read and left unfetched: nothing here opens a git connection or reaches a
//! filesystem of a runtime that does not exist, so no instruction is invented for one.
//!
//! The fetch is made WITH THE HARNESS'S EXECUTION ROLE — "the IAM role that provides
//! permissions for the harness to access Amazon Web Services services" — so the permissions in
//! force on that role decide whether the agent gets the skill at all. The decision is the
//! tree's ONE reading of an Amazon S3 call made under a caller-supplied role
//! ([`::service_common::s3_object_authorization`]): the role's own documents are decided by the
//! service that HOLDS them and the bucket's policy by that crate's one evaluation of a policy
//! document, weighed together the way IAM weighs them within one account. A fetch those
//! documents do not allow is NOT made and the invocation is refused — an agent must not run
//! instructions it had no permission to fetch — rather than served a turn composed as if the
//! skill had been read.
//!
//! Only what was ANSWERED withholds a fetch. A harness whose execution role this emulator's IAM
//! holds nothing under, a bucket with no policy and an emulator with no IAM to ask establish
//! NOTHING, so the fetch stands: such a role is routinely provisioned out of band, and refusing
//! on evidence this emulator does not have would refuse an invocation AWS serves.
//!
//! The hop is the one in-process Amazon S3 client every emulated service reads an object
//! through ([`::service_common::s3_client`]): no socket is opened and no name is resolved.
//!
//! What one invocation may spend on this is bounded in every direction
//! ([`MAX_SKILLS_FETCHED`], [`MAX_SKILL_OBJECTS`], [`MAX_SKILL_OBJECT_BYTES`],
//! [`MAX_SKILL_BYTES`]), because the URIs, the objects under them and their sizes are all the
//! caller's own.
//!
//! Nothing here holds a store guard: every question is awaited.

use ::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

/// Amazon S3's own read of one object, which is the call fetching a skill makes, and so the
/// action each fetch is decided for. It is the permission `GetObject` itself names ("you must
/// have the `s3:GetObject` permission for this operation").
const SKILL_READ_ACTION: &str = "s3:GetObject";

/// The partition an Amazon S3 ARN of a skill's object carries when the harness's execution role
/// names none this emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// How many of an invocation's skills are fetched.
pub const MAX_SKILLS_FETCHED: usize = 16;

/// How many objects under ONE skill's URI are fetched.
pub const MAX_SKILL_OBJECTS: usize = 32;

/// How many bytes of ONE of those objects are read.
pub const MAX_SKILL_OBJECT_BYTES: usize = 256 * 1024;

/// How many bytes of skill instructions one invocation holds in total.
pub const MAX_SKILL_BYTES: usize = 1024 * 1024;

/// Where one configured skill keeps its instructions, read off either the invocation or the
/// stored harness and normalised to the one thing a fetch needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfiguredSkill {
    /// The skill's instructions stand in Amazon S3, under this `s3://bucket/prefix` URI.
    ObjectStore(String),
    /// The skill names somewhere this emulator does not reach: a filesystem path of the
    /// runtime, a git repository, or the skills baked into the runtime.
    Unreachable,
}

impl ConfiguredSkill {
    /// The skills a STORED HARNESS is configured with, in the order it holds them. The control
    /// plane declares the same four sources for its own copy of the shape, so the two readings
    /// agree member for member.
    pub fn of_harness(
        skills: &[control_plane::ops::types_local::harness_types::HarnessSkill],
    ) -> Vec<Self> {
        use control_plane::ops::types_local::harness_types::HarnessSkill as Configured;
        skills
            .iter()
            .map(|skill| match skill {
                Configured::S3(source) => Self::ObjectStore(source.uri.clone()),
                Configured::Path(_) | Configured::Git(_) | Configured::awsSkills(_) => {
                    Self::Unreachable
                }
            })
            .collect()
    }

    /// The skills an INVOCATION declared. `InvokeHarnessRequest$skills` "overrides the harness
    /// default", so an invocation that declares skills runs with exactly these.
    pub fn of_request(skills: &[crate::ops::types::HarnessSkill]) -> Vec<Self> {
        use crate::ops::types::HarnessSkill as Declared;
        skills
            .iter()
            .map(|skill| match skill {
                Declared::S3(source) => Self::ObjectStore(source.uri.clone()),
                Declared::Path(_) | Declared::Git(_) | Declared::awsSkills(_) => Self::Unreachable,
            })
            .collect()
    }
}

/// Why an invocation cannot be served: the permissions in force on the harness's execution role
/// withhold a skill it is configured with, so the agent would be running instructions it had no
/// permission to fetch.
///
/// Carries the whole sentence; which modelled error it travels in is the operation's own choice
/// ([`crate::ops::invoke_harness`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillFetchWithheld {
    pub message: String,
}

/// Fetch the instructions of every skill `skills` names, as the execution role `role_arn`, and
/// answer them in the order the skills are configured in.
///
/// `region` is the Region the request was signed for, which is the Region of the object store
/// the URIs are read from. The answer is the text of the objects the fetch really read: a skill
/// this emulator does not reach contributes nothing, and so does a URI the object store holds
/// no object under.
///
/// `Err` only where the permissions in force WITHHELD a fetch, which refuses the invocation.
///
/// Call it with NO store guard held — it awaits.
pub async fn fetched_skill_instructions(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    skills: &[ConfiguredSkill],
) -> Result<Vec<String>, SkillFetchWithheld> {
    // A Region that is not a Region LABEL would re-point the authority of the endpoint URL the
    // client below carries, so nothing is asked of it and no skill is fetched.
    let Some(region) = ::service_common::arn::region_label(region) else {
        return Ok(Vec::new());
    };
    let mut fetched: Vec<String> = Vec::new();
    let mut budget = MAX_SKILL_BYTES;
    for skill in skills.iter().take(MAX_SKILLS_FETCHED) {
        let ConfiguredSkill::ObjectStore(uri) = skill else {
            continue;
        };
        let Some((bucket, prefix)) = ::service_common::s3_uri::bucket_and_prefix(uri) else {
            continue;
        };
        // Read ONCE per skill: the bucket's own policy is a property of the bucket rather than
        // of any one object under the URI.
        let bucket_policy = ::service_common::s3_object_authorization::bucket_policy_document(
            ctx.callback(),
            region,
            &bucket,
        )
        .await;
        let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
        let listed = client
            .list_objects_v2()
            .bucket(&bucket)
            .prefix(&prefix)
            .max_keys(i32::try_from(MAX_SKILL_OBJECTS).unwrap_or(i32::MAX))
            .send()
            .await;
        let keys: Vec<String> = match &listed {
            Ok(page) => page
                .contents()
                .iter()
                .filter_map(|object| object.key())
                .take(MAX_SKILL_OBJECTS)
                .map(str::to_string)
                .collect(),
            Err(failure) => {
                ::tracing::debug!(
                    uri = ?uri,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(failure),
                    "the objects of a harness skill could not be listed"
                );
                Vec::new()
            }
        };
        // The fetch reads each object the URI holds, so each one is decided for the role. A URI
        // the listing reported nothing under identifies no object to be granted, so only an
        // EXPLICIT deny covering the URI itself withholds it — an implicit deny there would
        // refuse a grant written per object.
        if keys.is_empty() {
            if explicitly_denied(ctx, region, role_arn, bucket_policy.as_deref(), uri).await {
                return Err(withheld(&bucket, &prefix));
            }
            continue;
        }
        for key in &keys {
            let resource = object_arn(role_arn, &bucket, key);
            if fetch_is_withheld(ctx, region, role_arn, bucket_policy.as_deref(), &resource).await {
                ::tracing::debug!(
                    uri = ?uri,
                    key = ?key,
                    "the permissions in force on a harness's execution role do not allow its \
                     skill to be fetched"
                );
                return Err(withheld(&bucket, key));
            }
            if budget == 0 {
                break;
            }
            let bound = budget.min(MAX_SKILL_OBJECT_BYTES);
            if let ::service_common::s3_object_read::ObjectRead::Served(bytes) =
                ::service_common::s3_object_read::read_object(
                    ctx.callback(),
                    region,
                    &bucket,
                    key,
                    None,
                    bound,
                )
                .await
            {
                budget = budget.saturating_sub(bytes.len());
                if let Ok(text) = String::from_utf8(bytes) {
                    fetched.push(text);
                }
            }
        }
    }
    Ok(fetched)
}

/// The sentence an invocation whose skill the permissions in force withheld is refused with.
///
/// The fetch is a read of one Amazon S3 OBJECT, so it is refused ABOUT that object, in the one
/// sentence this service words a withheld read of an object it was configured with
/// ([`super::s3_object_access_denied_message`]): the bucket and the key of the object the fetch
/// could not reach.
fn withheld(bucket: &str, key: &str) -> SkillFetchWithheld {
    SkillFetchWithheld {
        message: super::s3_object_access_denied_message(bucket, key),
    }
}

/// Whether the permissions in force WITHHOLD the read of `resource` as `role_arn`.
///
/// The same reading the recording a browser session delivers is decided by
/// ([`super::browser_recording`]): a call the role's documents and the bucket's policy together
/// do not ALLOW is withheld, and a call nothing was established about is not.
async fn fetch_is_withheld(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    bucket_policy: Option<&str>,
    resource: &str,
) -> bool {
    decided(ctx, region, role_arn, bucket_policy, resource)
        .await
        .is_some_and(|said| said != ::service_common::iam_authorization::Decision::Allowed)
}

/// Whether the permissions in force EXPLICITLY deny the read of the objects under `uri` as
/// `role_arn` — a statement that says no about them, rather than the absence of one that says
/// yes.
async fn explicitly_denied(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    bucket_policy: Option<&str>,
    uri: &str,
) -> bool {
    let Some((bucket, prefix)) = ::service_common::s3_uri::bucket_and_prefix(uri) else {
        return false;
    };
    let resource = object_arn(role_arn, &bucket, &format!("{prefix}*"));
    decided(ctx, region, role_arn, bucket_policy, &resource).await
        == Some(::service_common::iam_authorization::Decision::Denied)
}

/// What the two sides together say about reading `resource` as `role_arn`, and `None` when
/// nothing about it was established.
async fn decided(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    bucket_policy: Option<&str>,
    resource: &str,
) -> Option<::service_common::iam_authorization::Decision> {
    ::service_common::s3_object_authorization::call_decision(
        ctx.callback(),
        region,
        role_arn,
        // The spelling a bucket policy written to open a bucket to the SERVICE names the reader
        // by, beside the role's own ARN.
        &[control_plane::state::SERVICE_PRINCIPAL.to_string()],
        bucket_policy,
        SKILL_READ_ACTION,
        resource,
    )
    .await
}

/// The ARN of an object a fetch reads, in the partition the harness's execution role carries —
/// the resource a statement about this read names.
fn object_arn(role_arn: &str, bucket: &str, key: &str) -> String {
    let partition = ::service_common::arn::parse(role_arn)
        .map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!("arn:{partition}:s3:::{bucket}/{key}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        HarnessSkill, HarnessSkillAwsSkillsSource, HarnessSkillGitSource, HarnessSkillS3Source,
    };

    /// RULE: a skill is normalised to the one place a fetch can reach — the object store URI
    /// for an `s3` source, and nothing reachable for the three sources outside this process.
    ///
    /// The rows span every member of the union, so a source this emulator cannot reach is read
    /// and left unfetched rather than treated as an object.
    #[test]
    fn a_skill_is_normalised_to_where_a_fetch_can_reach_it() {
        let rows: &[(&str, HarnessSkill, ConfiguredSkill)] = &[
            (
                "an object store source",
                HarnessSkill::S3(HarnessSkillS3Source {
                    uri: "s3://skills/agent/".to_string(),
                }),
                ConfiguredSkill::ObjectStore("s3://skills/agent/".to_string()),
            ),
            (
                "a filesystem path of the runtime",
                HarnessSkill::Path("/opt/skills/agent".to_string()),
                ConfiguredSkill::Unreachable,
            ),
            (
                "a git repository",
                HarnessSkill::Git(HarnessSkillGitSource {
                    url: "https://example.invalid/skills.git".to_string(),
                    path: None,
                    auth: None,
                }),
                ConfiguredSkill::Unreachable,
            ),
            (
                "the skills baked into the runtime",
                HarnessSkill::awsSkills(HarnessSkillAwsSkillsSource { paths: None }),
                ConfiguredSkill::Unreachable,
            ),
        ];
        for (case, declared, expected) in rows {
            let read = ConfiguredSkill::of_request(::std::slice::from_ref(declared));
            assert_eq!(
                read,
                vec![expected.clone()],
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the object a fetch reads is named in the partition the harness's execution role
    /// carries, under the bucket and the key the fetch addresses.
    #[test]
    fn a_fetched_objects_arn_is_the_bucket_and_key_in_the_roles_partition() {
        for (role_arn, bucket, key, expected) in [
            (
                "arn:aws:iam::000000000000:role/HarnessRole",
                "skills",
                "agent/SKILL.md",
                "arn:aws:s3:::skills/agent/SKILL.md",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/HarnessRole",
                "skills",
                "agent/*",
                "arn:aws-us-gov:s3:::skills/agent/*",
            ),
            (
                "not-an-arn",
                "skills",
                "agent/SKILL.md",
                "arn:aws:s3:::skills/agent/SKILL.md",
            ),
        ] {
            let built = object_arn(role_arn, bucket, key);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{key:?}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// RULE: the refusal is about the OBJECT the fetch could not reach, in the one sentence this
    /// service words a withheld read of an object it was configured with.
    #[test]
    fn a_withheld_skill_refusal_names_the_object_the_fetch_could_not_reach() {
        for (bucket, key, expected) in [
            (
                "skills",
                "agent/SKILL.md",
                "Access denied to S3 object - bucket: skills, key: agent/SKILL.md",
            ),
            (
                "skills",
                "agent/",
                "Access denied to S3 object - bucket: skills, key: agent/",
            ),
        ] {
            let said = withheld(bucket, key).message;
            assert_eq!(
                said, expected,
                "case {bucket:?}/{key:?}: expected {expected:?}, got {said:?}"
            );
        }
    }
}
