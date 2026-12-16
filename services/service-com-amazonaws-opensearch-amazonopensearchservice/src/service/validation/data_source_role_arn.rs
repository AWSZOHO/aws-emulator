// SPDX-License-Identifier: CC0-1.0

//! The surface a DATA SOURCE's IAM role ARN is held to, and the refusal of a value
//! outside it.
//!
//! Every operation that creates or updates a data source of this service carries the ARN of
//! the IAM role the data source is read under, inside the data-source type union
//! (`DataSourceType$S3GlueDataCatalog`, `DirectQueryDataSourceType$CloudWatchLog`,
//! `DirectQueryDataSourceType$SecurityLake`). The service validates that one value the same
//! way wherever it arrives, BEFORE it resolves the domain, the application or the data
//! source the rest of the request names — so a request whose role ARN it cannot accept is
//! answered about that ARN rather than about a resource it never got to look for.
//!
//! What the value is held to is the surface this API publishes for a data source's role ARN,
//! which is what `DirectQueryDataSourceRoleArn` declares
//! (`smithy_query(query="shape",shape="DirectQueryDataSourceRoleArn")`): a length of
//! [`FLOOR`]..[`CEILING`] and the whole-value expression [`PATTERN`], under which the role's
//! own name is at most 64 characters of the class IAM mints a role name from and the only
//! path admitted is the service-role path. The S3 Glue branch's member targets the wider
//! `RoleArn` shape (`@length(20, 2048)` with an expression that fixes only the ARN's opening
//! fields), which admits values this service does not: the surface a data source's role ARN
//! is validated against belongs to the ROLE rather than to the branch it arrives in, so it is
//! stated here once and applied to every branch.
//!
//! Two answers, decided by the value alone:
//!
//! * a value that cannot be READ as the ARN of an IAM role at all is refused with this
//!   service's one fixed sentence for that ([`INVALID_ROLE_ARN`]), with no constraint report
//!   beside it — not even for the other members of the same request, because the step that
//!   refused never got as far as them;
//! * a value that IS one, and is outside the published surface, earns the constraint report
//!   the boundary would have stated had the model declared that surface: one clause per
//!   requirement the value breaks, the EXPRESSION first and then the bound
//!   ([`in_expression_first_order`]), each ECHOING the ARN the request carried in full — the
//!   clauses of a surface this service states are not the clauses a WALK reported about one
//!   member, which is what [`super::members_stated_without_their_value`] reads, and a clause
//!   quotes the value it was sent rather than the framework's elision of a long one.
//!
//! The expression a clause QUOTES is this one as the model writes it, the whole-value pair
//! included — a role ARN's grammar is published as declared, which is why [`PATTERN`] is one
//! of the expressions [`super::PUBLISHED_AS_DECLARED`] names.
//!
//! The requirements are declared here as a model declares them — a `@length` trait and a
//! whole-value `@pattern` — and CHECKED by the framework's own validating walk over a shadow
//! input, so the clause a value earns here is worded by the one path every refusal of this
//! service is worded by ([`super::worded`]) and cannot drift from a clause the boundary
//! states for a member the model does constrain.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use ::aws_smithy_schema_server::constraints::{validate, LengthTrait, PatternTrait};
use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::std::sync::LazyLock;

use smithy_server_runtime::Refused;

/// This model's namespace, for the shadow shape ids below.
const NAMESPACE: &str = "com.amazonaws.opensearch";

/// The fewest characters a data source's role ARN may carry, as
/// `DirectQueryDataSourceRoleArn` declares it.
const FLOOR: i64 = 32;

/// The most it may carry, from the same shape.
const CEILING: i64 = 200;

/// The expression a data source's role ARN has to satisfy over its WHOLE value, as
/// `DirectQueryDataSourceRoleArn` declares it: an IAM role of any partition under a 12-digit
/// account, optionally on the service-role path, whose name is at most 64 characters of the
/// class a role name is minted from.
///
/// Declared with the whole-value pair the model writes it with, so the CHECK runs it as
/// written and a clause quotes it through this service's one `@pattern` rendering
/// ([`super::quoted_pattern`]).
pub(crate) const PATTERN: &str =
    r"^arn:aws[a-zA-Z-]*:iam::\d{12}:role(\/service-role)?\/[A-Za-z0-9+=,.@\-_]{1,64}$";

/// How this service states that a value a data source's role ARN was sent as cannot be read
/// as the ARN of an IAM role: one fixed sentence naming the value, and nothing else.
pub(crate) const INVALID_ROLE_ARN: &str = "Invalid Role Arn : ";

/// That sentence over `role_arn` — the value exactly as the request spelled it, which is the
/// only variable part.
pub(crate) fn invalid_role_arn(role_arn: &str) -> String {
    format!("{INVALID_ROLE_ARN}{role_arn}")
}

/// The published surface as a trait map, the way a model declares one.
static SURFACE: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(LengthTrait::new(Some(FLOOR), Some(CEILING))));
    traits.insert(Box::new(PatternTrait::new(PATTERN)));
    traits
});

/// The member path a clause is stated at for the S3 Glue branch of `DataSourceType`, as the
/// validation path spells a member inside a union inside the input.
const S3_GLUE_PATH: &str = "dataSourceType.s3GlueDataCatalog.roleArn";

/// The same for the CloudWatch Logs branch of `DirectQueryDataSourceType`.
const CLOUD_WATCH_PATH: &str = "dataSourceType.cloudWatchLog.roleArn";

/// The same for the Security Lake branch of `DirectQueryDataSourceType`.
const SECURITY_LAKE_PATH: &str = "dataSourceType.securityLake.roleArn";

/// The shadow member schemas the walk reads: one per branch, each named by the path its
/// clause is stated at and carrying the published surface.
static M_S3_GLUE: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.opensearch#StatedDataSourceRoleArn$dataSourceType.s3GlueDataCatalog.roleArn",
        NAMESPACE,
        S3_GLUE_PATH,
    ),
    ShapeType::String,
    S3_GLUE_PATH,
    0,
)
.with_traits(&SURFACE);

static M_CLOUD_WATCH: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.opensearch#StatedDataSourceRoleArn$dataSourceType.cloudWatchLog.roleArn",
        NAMESPACE,
        CLOUD_WATCH_PATH,
    ),
    ShapeType::String,
    CLOUD_WATCH_PATH,
    1,
)
.with_traits(&SURFACE);

static M_SECURITY_LAKE: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.opensearch#StatedDataSourceRoleArn$dataSourceType.securityLake.roleArn",
        NAMESPACE,
        SECURITY_LAKE_PATH,
    ),
    ShapeType::String,
    SECURITY_LAKE_PATH,
    2,
)
.with_traits(&SURFACE);

/// The root of the shadow input the walk is driven over. Its member list is empty on
/// purpose: the walk visits what [`StatedRoleArn`] WRITES, and a root struct schema carries
/// no member name, so it contributes no path segment.
static STATED_INPUT_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.opensearch#StatedDataSourceRoleArn",
        NAMESPACE,
        "StatedDataSourceRoleArn",
    ),
    ShapeType::Structure,
    &[],
);

/// Where a data source's role ARN arrives in the request body, and the member schema whose
/// path a clause about it is stated at.
///
/// The body pointers are the member names this `restJson1` model declares for the union and
/// its branches, so the table names no wire spelling of its own: a request names ONE branch,
/// and whichever branch it names is the one validated.
static BRANCHES: [(&str, &Schema); 3] = [
    ("/DataSourceType/S3GlueDataCatalog/RoleArn", &M_S3_GLUE),
    ("/DataSourceType/CloudWatchLog/RoleArn", &M_CLOUD_WATCH),
    ("/DataSourceType/SecurityLake/RoleArn", &M_SECURITY_LAKE),
];

/// One request's role ARN, written for the walk the way the codec writes a string member.
struct StatedRoleArn<'a> {
    member: &'static Schema,
    role_arn: &'a str,
}

impl SerializableStruct for StatedRoleArn<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(self.member, self.role_arn)?;
        Ok(())
    }
}

/// How this service refuses the role ARN `body` carries — `None` for a body carrying none,
/// and for one whose role ARN the published surface admits.
///
/// `body` is the request's bytes, read as the JSON object `restJson1` carries a data-source
/// create or update in; a body that is not one carries no member to validate, so it is left
/// to the boundary's own codec refusal.
pub(crate) fn refusal(body: &[u8]) -> Option<Refused> {
    let request = ::serde_json::from_slice::<::serde_json::Value>(body).ok()?;
    let (member, role_arn) = BRANCHES.iter().find_map(|(pointer, member)| {
        request
            .pointer(pointer)
            .and_then(::serde_json::Value::as_str)
            .map(|role_arn| (*member, role_arn))
    })?;
    stated(member, role_arn)
}

/// The refusal of one role ARN at one member, or `None` for a value the surface admits.
fn stated(member: &'static Schema, role_arn: &str) -> Option<Refused> {
    // A value no IAM role ARN can be read out of is refused for that, and nothing else is
    // reported: the service resolves the ROLE before it reports on the input's constraints.
    if !::service_common::arn::IAM_ROLE.admits(role_arn) {
        return Some(Refused {
            code: super::VALIDATION_EXCEPTION.to_owned(),
            message: invalid_role_arn(role_arn),
        });
    }
    let input = StatedRoleArn { member, role_arn };
    let violations = validate(&input, &STATED_INPUT_SCHEMA);
    // The clause quotes the ARN the request carried IN FULL: the framework's own walk stores
    // a value past its echo ceiling already elided to a prefix plus a byte count, which is
    // wire text no AWS refusal carries — an AWS constraint clause quotes the value it was
    // sent. The fleet's one home for putting it back is called rather than restated, so the
    // bytes a clause of this service restores and the bytes a clause of any other restores
    // are held to the same ceilings (`::service_common::validation::MAX_RESTORED_ECHO` per
    // value, and a total per message), and no response is sized by the request.
    let violations = ::service_common::validation::with_submitted_values(
        violations,
        &input,
        &STATED_INPUT_SCHEMA,
    );
    super::published_surface_report(&in_expression_first_order(violations))
}

/// `violations` in the order this surface's clauses are stated: the EXPRESSION first, then
/// the length bound the value is outside of.
///
/// The validating walk reports a leaf's length before its expression, and the refusals
/// recorded for this member state the expression first — a role ARN both past the bound and
/// outside the grammar is told what a role ARN looks like, then how long one may be. A STABLE
/// sort on one key, so two clauses this key cannot separate stay as the walk collected them.
fn in_expression_first_order(mut violations: Vec<Violation>) -> Vec<Violation> {
    violations.sort_by_key(|violation| {
        usize::from(!matches!(violation.kind, ViolationKind::Pattern(_)))
    });
    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A role ARN the published surface admits, so nothing about it is refused.
    const ADMITTED: &str = "arn:aws:iam::123456789012:role/OpenSearchDirectQuery";

    /// RULE: a value that cannot be read as the ARN of an IAM role is refused with the one
    /// fixed sentence, whichever branch carried it and whatever else is wrong with it.
    #[test]
    fn an_unreadable_role_arn_is_refused_with_the_fixed_sentence() {
        // (case, the value sent). The rows differ in WHY the value is no role ARN.
        let rows = [
            ("no account field", "arn:aws:iam::role/not-a-role-arn-at-all"),
            ("too short to carry the fields", "arn:aws:iam::role/x"),
            (
                "an IAM user rather than a role",
                "arn:aws:iam::123456789012:user/not-a-role",
            ),
            (
                "another vendor's resource",
                "arn:aws:es:us-east-1:123456789012:domain/not-a-role",
            ),
            ("no ARN at all", "OpenSearchDirectQueryRole"),
        ];
        for (case, value) in rows {
            for member in [&M_S3_GLUE, &M_CLOUD_WATCH, &M_SECURITY_LAKE] {
                let answer = stated(member, value).unwrap_or_else(|| {
                    panic!("case {case:?}: expected a refusal of {value:?}, got none")
                });
                let expected = format!("Invalid Role Arn : {value}");
                assert_eq!(
                    answer.message, expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answer.message
                );
            }
        }
    }

    /// RULE: a readable role ARN outside the published surface earns the constraint report,
    /// one clause per requirement it breaks — the expression first, then the bound — each
    /// echoing the ARN the request carried in full.
    #[test]
    fn a_readable_role_arn_outside_the_surface_earns_the_constraint_report() {
        let long_path = format!(
            "arn:aws:iam::000000000000:role/{}",
            "sim2real-probe/".repeat(12)
        );
        let long_name = format!("arn:aws:iam::000000000000:role/{}", "a".repeat(65));
        let ceiling = "Member must have length less than or equal to 200";
        // The expression is quoted as this service PUBLISHES it, which for a role ARN's
        // grammar is the whole-value expression the model declares, anchors and all
        // (`super::PUBLISHED_AS_DECLARED`).
        let expression = format!("Member must satisfy regular expression pattern: {PATTERN}");

        // (case, the value sent, the clauses the report states in order)
        let rows: Vec<(&str, String, Vec<String>)> = vec![
            (
                "past the ceiling and outside the expression",
                long_path.clone(),
                vec![expression.clone(), ceiling.to_owned()],
            ),
            (
                "inside the ceiling, outside the expression",
                long_name.clone(),
                vec![expression.clone()],
            ),
            (
                // Past the framework's own 256-byte echo ceiling, so what this row pins is
                // that the clause still quotes the whole ARN.
                "far past the ceiling, longer than the framework echoes",
                format!(
                    "arn:aws:iam::000000000000:role/{}",
                    "sim2real-probe/".repeat(134)
                ),
                vec![expression.clone(), ceiling.to_owned()],
            ),
        ];

        for (case, value, requirements) in rows {
            let answer =
                stated(&M_S3_GLUE, &value).unwrap_or_else(|| panic!("case {case:?}: no refusal"));
            let clauses: Vec<String> = requirements
                .iter()
                .map(|requirement| {
                    format!(
                        "Value '{value}' at 'dataSourceType.s3GlueDataCatalog.roleArn' failed to \
                         satisfy constraint: {requirement}"
                    )
                })
                .collect();
            let expected = match clauses.len() {
                1 => format!("1 validation error detected: {}", clauses[0]),
                n => format!("{n} validation errors detected: {}", clauses.join("; ")),
            };
            assert_eq!(
                answer.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message
            );
        }
    }

    /// RULE: a role ARN the surface admits is refused nothing, on every branch.
    #[test]
    fn a_role_arn_the_surface_admits_is_not_refused() {
        // The admitted value, and the service-role path the expression admits beside it.
        let admitted = [
            ADMITTED,
            "arn:aws:iam::123456789012:role/service-role/OpenSearchRole",
        ];
        for member in [&M_S3_GLUE, &M_CLOUD_WATCH, &M_SECURITY_LAKE] {
            for value in admitted {
                let refusal = stated(member, value);
                assert!(
                    refusal.is_none(),
                    "case {value:?}: expected no refusal, got {:?}",
                    refusal.map(|refused| refused.message)
                );
            }
        }
    }

    /// RULE: the body pointer a branch is read at is the one the request carries, so a
    /// request naming a branch is validated and one naming none is passed over.
    #[test]
    fn the_role_arn_is_read_out_of_the_branch_the_request_names() {
        let unreadable = "arn:aws:iam::role/x";
        // (case, the body, whether a refusal is expected)
        let rows = [
            (
                "the S3 Glue branch",
                format!(
                    r#"{{"Name":"probe_source","DataSourceType":{{"S3GlueDataCatalog":{{"RoleArn":"{unreadable}"}}}}}}"#
                ),
                true,
            ),
            (
                "the CloudWatch Logs branch",
                format!(
                    r#"{{"DataSourceName":"probe_source","DataSourceType":{{"CloudWatchLog":{{"RoleArn":"{unreadable}"}}}}}}"#
                ),
                true,
            ),
            (
                "the Security Lake branch",
                format!(
                    r#"{{"DataSourceName":"probe_source","DataSourceType":{{"SecurityLake":{{"RoleArn":"{unreadable}"}}}}}}"#
                ),
                true,
            ),
            (
                "a role ARN the surface admits",
                format!(
                    r#"{{"Name":"probe_source","DataSourceType":{{"S3GlueDataCatalog":{{"RoleArn":"{ADMITTED}"}}}}}}"#
                ),
                false,
            ),
            (
                "a body carrying no data source type",
                r#"{"Name":"probe_source"}"#.to_owned(),
                false,
            ),
            ("a body that is not an object", "[]".to_owned(), false),
        ];
        for (case, body, refused) in rows {
            assert_eq!(
                refusal(body.as_bytes()).is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {:?}",
                refusal(body.as_bytes()).map(|answer| answer.message)
            );
        }
    }
}
