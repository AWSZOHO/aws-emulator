// SPDX-License-Identifier: CC0-1.0

//! Acquiring a role template's role again with OTHER replacement values, end to end over the
//! awsQuery wire.
//!
//! RULE: the role an acquisition asks for is the one the addressed template version creates
//! under the rendered name FROM THE VALUES IT RENDERS WITH — a role takes its configuration
//! "from the role template version that you specify" together with "the values that the
//! service substitutes into the role during creation"
//! (`AcquireRole$ReplacementValues`, `smithy_query(query="operation",
//! operation="AcquireRole")`). So an acquisition whose values are the ones the held role was
//! rendered with is satisfied by that role and creates nothing, while one that renders the
//! same name from OTHER values asks for a different role under a name the account already
//! holds: "the resulting role name conflicts with an existing role in the account"
//! (`NameConflictException`, HTTP 409, awsQuery code `NameConflict`), refused without
//! changing the rendering the account holds. Values that render ANOTHER name collide with
//! nothing and create the role they describe.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: whether the
//! template is one a SERVICE publishes or one the ACCOUNT recorded, which parameter the
//! second call changes, which rendered member that parameter feeds (the embedded policy's
//! document, the trust policy, the role's description), and how the value changes — another
//! single value, fewer values in a multi-valued parameter, or no value at all so the
//! template's published default fills it.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns; `acquire`, `seed` and
//! the account's own fixture template are the ones `tests/all/role_template_acquisition.rs`
//! owns, and the published ARNs the ones
//! `tests/all/published_role_template_acquisition.rs` owns.

use smithy_server_runtime::MultiServiceRouter;

use crate::published_role_template_acquisition::BACKUP_TEMPLATE_ARN;
use crate::role_template_acquisition::{acquire, seed, template, DEFAULT_MINOR_VERSION, TEMPLATE_ARN};
use crate::user_lifecycle::{
    account_id, call, document_element, element, elements, error_code, router_with_engine,
};

/// The ARN the Amazon RDS snapshot-export role template is published under, as
/// `PublishedRoleTemplate::arn` builds one:
/// `arn:aws:iam::aws:role-template/<managing service>/<name>:<major version>`.
///
/// SOURCE: `state::PUBLISHED_ROLE_TEMPLATES`, the catalog of the templates AWS services
/// publish.
const RDS_EXPORT_TEMPLATE_ARN: &str =
    "arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1";

/// The inline policy the RDS snapshot-export template embeds in the roles it creates.
const RDS_EXPORT_POLICY_NAME: &str = "RDSExportPolicy";

/// The message a conflict with the role the SAME template version rendered from other values
/// is refused with: the error class's whole fixed text, carrying no value of the request.
const CHANGED_VALUES_MESSAGE: &str =
    "A role with this name exists but was created with different parameters. Pass a unique \
     roleName to create a new role.";

/// One row: the template version two acquisitions address, the values each of them renders
/// it with, and the role that rendering lands on.
struct Rerendered {
    case: &'static str,
    template_arn: &'static str,
    /// Whether the row's template is one the ACCOUNT records before the first call, which is
    /// what the fixture template needs and a published one does not.
    recorded: bool,
    first_values: &'static [(&'static str, &'static [&'static str])],
    /// The values the SECOND call renders the same name from — differing from
    /// [`Self::first_values`] in exactly one parameter.
    changed_values: &'static [(&'static str, &'static [&'static str])],
    role_name: &'static str,
    /// The inline policy the template embeds under the rendered name, or `None` where it
    /// embeds none.
    inline_policy: Option<&'static str>,
}

/// The rows: the published RDS snapshot-export template (a changed bucket, which feeds the
/// embedded policy's resources), the published AWS Backup service-role template (a changed
/// source account, which feeds the trust policy), and the account's own fixture template
/// twice — a multi-valued parameter losing a value, and the same parameter dropped so the
/// template's published default fills it.
const ROWS: &[Rerendered] = &[
    Rerendered {
        case: "the published RDS snapshot-export template with another bucket",
        template_arn: RDS_EXPORT_TEMPLATE_ARN,
        recorded: false,
        first_values: &[
            ("RoleName", &["rds-s3-export-role"]),
            ("accountId", &["111122223333"]),
            ("bucketName", &["snapshots-first"]),
        ],
        changed_values: &[
            ("RoleName", &["rds-s3-export-role"]),
            ("accountId", &["111122223333"]),
            ("bucketName", &["snapshots-second"]),
        ],
        role_name: "rds-s3-export-role",
        inline_policy: Some(RDS_EXPORT_POLICY_NAME),
    },
    Rerendered {
        case: "the published AWS Backup service role with another source account",
        template_arn: BACKUP_TEMPLATE_ARN,
        recorded: false,
        first_values: &[
            ("RoleName", &["backup-default-service-role"]),
            ("accountId", &["111122223333"]),
        ],
        changed_values: &[
            ("RoleName", &["backup-default-service-role"]),
            ("accountId", &["444455556666"]),
        ],
        role_name: "backup-default-service-role",
        inline_policy: None,
    },
    Rerendered {
        case: "a template the account recorded, with one Region fewer",
        template_arn: TEMPLATE_ARN,
        recorded: true,
        first_values: &[("Team", &["Alpha"]), ("Regions", &["eu-west-1", "ap-south-1"])],
        changed_values: &[("Team", &["Alpha"]), ("Regions", &["eu-west-1"])],
        role_name: "Partner-Alpha-Deploy",
        inline_policy: Some("Alpha-drop"),
    },
    Rerendered {
        case: "a template the account recorded, with the optional parameter left to its default",
        template_arn: TEMPLATE_ARN,
        recorded: true,
        first_values: &[("Team", &["Alpha"]), ("Regions", &["eu-west-1"])],
        changed_values: &[("Team", &["Alpha"])],
        role_name: "Partner-Alpha-Deploy",
        inline_policy: Some("Alpha-drop"),
    },
];

/// The members of a role that identify it and that the rendering fills: what the first call,
/// a satisfied second call and every read afterwards must report the same values for.
const ROLE_MEMBERS: &[&str] = &[
    "RoleName",
    "RoleId",
    "Arn",
    "Path",
    "CreateDate",
    "Description",
    "TemplateArn",
    "TemplateMinorVersion",
];

/// One `GetRole` read, which must be served.
async fn get_role(router: &MultiServiceRouter, case: &str, role_name: &str) -> String {
    let (status, body) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the acquired role must be readable, got {status}: {body}"
    );
    body
}

/// The inline policy names a role holds, read over the wire.
async fn listed_inline_policies(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
) -> Vec<String> {
    let (status, body) = call(router, "ListRolePolicies", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role's inline policies must be listable, got {status}: {body}"
    );
    elements(&body, "member")
}

/// The document a role's inline policy carries, read over the wire and decoded.
async fn inline_policy_document(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    policy_name: &str,
) -> String {
    let (status, body) = call(
        router,
        "GetRolePolicy",
        &[("RoleName", role_name), ("PolicyName", policy_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the embedded policy must be readable, got {status}: {body}"
    );
    document_element(&body, "PolicyDocument")
}

/// Everything the account holds for one acquired role: the role as a read reports it, the
/// names of the policies embedded in it and the document of the one the template embedded.
async fn held_rendering(
    router: &MultiServiceRouter,
    case: &str,
    row: &Rerendered,
) -> (String, Vec<String>, Option<String>) {
    let read = get_role(router, case, row.role_name).await;
    let embedded = listed_inline_policies(router, case, row.role_name).await;
    let document = match row.inline_policy {
        Some(policy_name) => {
            Some(inline_policy_document(router, case, row.role_name, policy_name).await)
        }
        None => None,
    };
    (read, embedded, document)
}

/// RULE: an acquisition that renders a held role's name from OTHER values conflicts with that
/// role — HTTP 409 `NameConflict` carrying the error class's fixed text — and the rendering
/// the account holds is left exactly as the first acquisition made it: the same role id, the
/// same source template, the same embedded policy under the same name with the document the
/// FIRST values rendered.
#[tokio::test]
async fn a_reacquisition_with_changed_values_conflicts_and_keeps_the_first_rendering() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        if row.recorded {
            seed(&engine, row.template_arn, &template(DEFAULT_MINOR_VERSION));
        }

        let (status, first) =
            acquire(&router, None, row.template_arn, None, row.first_values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first acquisition must create the role, got {status}: {first}"
        );
        assert_eq!(
            element(&first, "RoleName"),
            row.role_name,
            "case {case:?}: expected the rendered role name {:?}, got {:?}",
            row.role_name,
            element(&first, "RoleName")
        );
        let before = held_rendering(&router, case, row).await;

        let (status, refused) =
            acquire(&router, None, row.template_arn, None, row.changed_values).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409 for a rendering from other values, got {status}: \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "NameConflict",
            "case {case:?}: expected NameConflict, got {:?}: {refused}",
            error_code(&refused)
        );
        assert_eq!(
            element(&refused, "Message"),
            CHANGED_VALUES_MESSAGE,
            "case {case:?}: expected the refusal to read {CHANGED_VALUES_MESSAGE:?}, got {:?}",
            element(&refused, "Message")
        );

        // The refused call changed nothing: the role, its embedded policies and the document
        // of the one the template embedded are what the first acquisition left.
        let after = held_rendering(&router, case, row).await;
        for member in ROLE_MEMBERS {
            assert_eq!(
                element(&after.0, member),
                element(&before.0, member),
                "case {case:?}: expected the refused call to leave {member} at {:?}, got {:?}",
                element(&before.0, member),
                element(&after.0, member)
            );
        }
        assert_eq!(
            document_element(&after.0, "AssumeRolePolicyDocument"),
            document_element(&before.0, "AssumeRolePolicyDocument"),
            "case {case:?}: expected the first rendering's trust policy {:?}, got {:?}",
            document_element(&before.0, "AssumeRolePolicyDocument"),
            document_element(&after.0, "AssumeRolePolicyDocument")
        );
        assert_eq!(
            after.1,
            before.1,
            "case {case:?}: expected the first rendering's inline policies {:?}, got {:?}",
            before.1,
            after.1
        );
        assert_eq!(
            after.2, before.2,
            "case {case:?}: expected the first rendering's policy document {:?}, got {:?}",
            before.2, after.2
        );

        // One role under that name, and the account's templates are untouched by either call.
        let (status, listed) = call(&router, "ListRoles", &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListRoles must succeed, got {status}: {listed}"
        );
        assert_eq!(
            elements(&listed, "RoleName")
                .iter()
                .filter(|name| *name == row.role_name)
                .count(),
            1,
            "case {case:?}: expected the account to hold one role under {:?}, got {:?}",
            row.role_name,
            elements(&listed, "RoleName")
        );
    }
}

/// RULE, the other half: an acquisition rendering the held role's name from the SAME values
/// asks for the role the account already holds, so it answers with that role — the same role
/// id and the same rendering — and creates nothing.
#[tokio::test]
async fn a_reacquisition_with_the_same_values_is_satisfied_by_the_held_role() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        if row.recorded {
            seed(&engine, row.template_arn, &template(DEFAULT_MINOR_VERSION));
        }

        let (status, first) =
            acquire(&router, None, row.template_arn, None, row.first_values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first acquisition must create the role, got {status}: {first}"
        );
        let before = held_rendering(&router, case, row).await;

        let (status, second) =
            acquire(&router, None, row.template_arn, None, row.first_values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a second acquisition with the same values must be satisfied by the \
             held role, got {status}: {second}"
        );
        for member in ROLE_MEMBERS {
            assert_eq!(
                element(&second, member),
                element(&first, member),
                "case {case:?}: expected the held role's {member} {:?}, got {:?}",
                element(&first, member),
                element(&second, member)
            );
        }

        let after = held_rendering(&router, case, row).await;
        assert_eq!(
            element(&after.0, "RoleId"),
            element(&before.0, "RoleId"),
            "case {case:?}: expected the held role id {:?}, got {:?}",
            element(&before.0, "RoleId"),
            element(&after.0, "RoleId")
        );
        assert_eq!(
            after.1,
            before.1,
            "case {case:?}: expected the one set of inline policies {:?}, got {:?}",
            before.1,
            after.1
        );
        assert_eq!(
            after.2, before.2,
            "case {case:?}: expected the first rendering's policy document {:?}, got {:?}",
            before.2, after.2
        );
    }
}

/// RULE, the boundary: values that render ANOTHER name collide with nothing, so an
/// acquisition changing the value the NAME is rendered from creates the second role it
/// describes beside the first.
#[tokio::test]
async fn changed_values_that_render_another_name_create_another_role() {
    /// One row: the two acquisitions' values and the two names they render.
    struct Renamed {
        case: &'static str,
        template_arn: &'static str,
        recorded: bool,
        first_values: &'static [(&'static str, &'static [&'static str])],
        other_values: &'static [(&'static str, &'static [&'static str])],
        first_name: &'static str,
        other_name: &'static str,
    }

    // Rows: the published template whose name parameter also feeds its embedded policy, and
    // the account's own template whose name parameter feeds its path.
    let rows: &[Renamed] = &[
        Renamed {
            case: "the published RDS snapshot-export template under another role name",
            template_arn: RDS_EXPORT_TEMPLATE_ARN,
            recorded: false,
            first_values: &[
                ("RoleName", &["rds-s3-export-role"]),
                ("accountId", &["111122223333"]),
                ("bucketName", &["snapshots-first"]),
            ],
            other_values: &[
                ("RoleName", &["rds-s3-export-role-2"]),
                ("accountId", &["111122223333"]),
                ("bucketName", &["snapshots-second"]),
            ],
            first_name: "rds-s3-export-role",
            other_name: "rds-s3-export-role-2",
        },
        Renamed {
            case: "a template the account recorded, for another team",
            template_arn: TEMPLATE_ARN,
            recorded: true,
            first_values: &[("Team", &["Alpha"])],
            other_values: &[("Team", &["Beta"])],
            first_name: "Partner-Alpha-Deploy",
            other_name: "Partner-Beta-Deploy",
        },
    ];

    for Renamed {
        case,
        template_arn,
        recorded,
        first_values,
        other_values,
        first_name,
        other_name,
    } in rows
    {
        let (router, engine) = router_with_engine();
        if *recorded {
            seed(&engine, template_arn, &template(DEFAULT_MINOR_VERSION));
        }

        let (status, first) = acquire(&router, None, template_arn, None, first_values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first acquisition must create the role, got {status}: {first}"
        );
        let (status, other) = acquire(&router, None, template_arn, None, other_values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a rendering landing on another name must create that role, got \
             {status}: {other}"
        );
        assert_eq!(
            element(&other, "RoleName"),
            *other_name,
            "case {case:?}: expected the second rendering's name {other_name:?}, got {:?}",
            element(&other, "RoleName")
        );
        assert_ne!(
            element(&other, "RoleId"),
            element(&first, "RoleId"),
            "case {case:?}: expected a role of its own, got the first role's id {:?}",
            element(&first, "RoleId")
        );

        // Both roles are held, each readable under its own name.
        for role_name in [first_name, other_name] {
            let read = get_role(&router, case, role_name).await;
            assert_eq!(
                element(&read, "RoleName"),
                *role_name,
                "case {case:?}: expected {role_name:?} to be held, got {:?}",
                element(&read, "RoleName")
            );
        }
    }
}

/// RULE: a role template that EMBEDS an inline policy — "a list of inline policy templates
/// that the service embeds in roles that you create from this template"
/// (`RoleTemplateVersion$InlinePolicyTemplates`) — creates a role carrying that policy, with
/// its name and its document rendered from the acquisition's values, and a template that
/// embeds none creates a role carrying none.
///
/// Rows are the published templates whose embedded policies differ: the RDS snapshot-export
/// template, whose permissions name the bucket the request supplies, and the two entries that
/// grant their role AWS-managed policies instead.
#[tokio::test]
async fn a_published_template_embeds_the_policies_it_publishes() {
    const BUCKET: &str = "rds-snapshot-exports";

    /// One row: the published template, the values it is acquired with, the rendered role's
    /// name and path, and the embedded policies the role must hold, by name and document.
    struct Embedded {
        case: &'static str,
        template_arn: &'static str,
        values: &'static [(&'static str, &'static [&'static str])],
        role_name: &'static str,
        path: &'static str,
        embedded: &'static [(&'static str, &'static str)],
    }

    let rows: &[Embedded] = &[
        Embedded {
            case: "the RDS snapshot-export template, whose policy names the bucket supplied",
            template_arn: RDS_EXPORT_TEMPLATE_ARN,
            values: &[
                ("RoleName", &["rds-s3-export-role"]),
                ("accountId", &["111122223333"]),
                ("bucketName", &[BUCKET]),
            ],
            role_name: "rds-s3-export-role",
            path: "/service-role/",
            embedded: &[(
                RDS_EXPORT_POLICY_NAME,
                // The resources the rendering produces: the bucket the request named and
                // everything in it.
                r#"{"Version":"2012-10-17","Statement":[{"Sid":"ExportPolicy","Effect":"Allow","Action":["s3:PutObject*","s3:ListBucket","s3:GetObject*","s3:DeleteObject*","s3:GetBucketLocation"],"Resource":["arn:aws:s3:::rds-snapshot-exports","arn:aws:s3:::rds-snapshot-exports/*"]}]}"#,
            )],
        },
        Embedded {
            case: "the AWS Backup service role, which embeds no policy",
            template_arn: BACKUP_TEMPLATE_ARN,
            values: &[
                ("RoleName", &["backup-default-service-role"]),
                ("accountId", &["111122223333"]),
            ],
            role_name: "backup-default-service-role",
            path: "/service-role/",
            embedded: &[],
        },
    ];

    for Embedded {
        case,
        template_arn,
        values,
        role_name,
        path,
        embedded,
    } in rows
    {
        let (router, _engine) = router_with_engine();

        let (status, created) = acquire(&router, None, template_arn, None, values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the published template to create a role, got {status}: \
             {created}"
        );
        assert_eq!(
            element(&created, "Arn"),
            format!("arn:aws:iam::{}:role{path}{role_name}", account_id()),
            "case {case:?}: expected the role's ARN at the template's path, got {:?}",
            element(&created, "Arn")
        );

        let held = listed_inline_policies(&router, case, role_name).await;
        let expected: Vec<String> = embedded
            .iter()
            .map(|(policy_name, _)| (*policy_name).to_string())
            .collect();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the template's embedded policies {expected:?}, got {held:?}"
        );
        for (policy_name, document) in *embedded {
            let reported = inline_policy_document(&router, case, role_name, policy_name).await;
            assert_eq!(
                reported, *document,
                "case {case:?}: expected the rendered document {document:?}, got {reported:?}"
            );
        }
    }
}
