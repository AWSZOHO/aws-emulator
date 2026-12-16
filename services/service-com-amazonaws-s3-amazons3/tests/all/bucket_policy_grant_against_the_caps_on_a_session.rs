// SPDX-License-Identifier: CC0-1.0

//! WHICH principal a bucket policy's grant names decides whether the CAPS on the credential
//! that signed still bound it.
//!
//! The rule under test: **the permissions boundary in force on an identity and the session
//! policies a credential's mint passed both bound what that IDENTITY may do, so they bound a
//! grant a bucket policy makes to an identity of the account as well — and the one grant
//! neither of them bounds is the one made to the PRINCIPAL THAT SIGNED, the ARN the request's
//! own credential speaks for.** So, for an assumed-role session whose role carries the grant
//! the call needs and whose caps withhold it:
//!
//! * a bucket policy naming the SESSION names the requester itself, so the read succeeds
//!   under a withholding permissions boundary and under a withholding session policy alike —
//!   "a permissions boundary does not limit the permissions granted to the entity by a
//!   resource-based policy that names it as a principal", and a session policy caps the
//!   identity's own documents in exactly the same way;
//! * a bucket policy naming the ROLE names another identity of the account rather than the
//!   requester, so the caps still bound that grant, and the refusal names whichever of them
//!   withheld it — the boundary or the session policy — because each needs a different fix;
//! * a bucket policy naming the ACCOUNT's root delegates to the account rather than granting
//!   at all ("you must also attach an identity-based policy"), so the request is left to the
//!   identity's own documents under the caps, and is refused naming the cap that withheld
//!   them.
//!
//! Every refusal is HTTP 403 `AccessDenied` carrying S3's one sentence, with the clause naming
//! the document that decided it.
//!
//! The rows span what the rule generalises over: WHICH level of the requester the bucket
//! policy names (the session, the role behind it, the account's root, the whole-element
//! wildcard, and the negated element that covers the requester without naming it at all),
//! WHICH cap withholds the identity's grant (a permissions boundary, a session policy) and —
//! for the level that escapes them — that it escapes BOTH. A statement covering the request by
//! the WILDCARD or by OMISSION is a grant like any other: it names this principal by nothing,
//! so it stays bounded. Everything else is identical across the rows: the same
//! bucket, the same object, the same role, the same inline grant on that role and the same
//! withholding document, so a row's outcome can only follow from the level its policy names.
//!
//! Every assertion drives real HTTP requests through a router holding S3 beside IAM and STS
//! over ONE shared engine ([`super::credential_scoped_authorization::Emulator`]): the role, its
//! inline grant, the managed policy the boundary names and the session are all made with those
//! services' own operations (`CreateRole` + `PutRolePolicy` + `CreatePolicy` +
//! `PutRolePermissionsBoundary` + `AssumeRole`), and each S3 request presents the session's own
//! access key id.

use serde_json::json;

use super::credential_scoped_authorization::{element, Emulator, ACCOUNT_KEY};

/// How long a session minted here lasts — comfortably longer than the suite's own run.
const SESSION_SECONDS: i32 = 3600;

/// The object every row reads, and what it holds.
const KEY: &str = "reports/held.csv";
const BODY: &[u8] = b"the object the bucket policy grants";

/// The action every row's documents are written over.
const GET_OBJECT: &str = "s3:GetObject";

/// The `PublicAccessBlockConfiguration` that turns every Block Public Access switch OFF, which
/// a bucket has to carry before it takes a policy reaching outside the account.
const PUBLIC_ACCESS_ALLOWED: &str = concat!(
    "<PublicAccessBlockConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
    "<BlockPublicAcls>false</BlockPublicAcls>",
    "<IgnorePublicAcls>false</IgnorePublicAcls>",
    "<BlockPublicPolicy>false</BlockPublicPolicy>",
    "<RestrictPublicBuckets>false</RestrictPublicBuckets>",
    "</PublicAccessBlockConfiguration>",
);

/// WHICH level of the requester a row's bucket policy names.
#[derive(Debug, Clone, Copy)]
enum Names {
    /// The assumed-role session itself — the ARN the credential speaks for.
    Session,
    /// The role behind that session: another identity of the account.
    Role,
    /// The account's root ARN, which delegates to the account.
    AccountRoot,
    /// Every principal there is, under the policy language's whole-element wildcard: a
    /// statement that names this principal by nothing.
    EveryPrincipal,
    /// Every principal EXCEPT another one, under `NotPrincipal`: the requester is covered by
    /// omission, so this statement names it by nothing either.
    EveryPrincipalBut,
}

/// WHICH cap withholds the grant the role's own inline policy makes.
#[derive(Debug, Clone, Copy)]
enum Withheld {
    /// A permissions boundary on the role that allows another action.
    Boundary,
    /// A session policy passed at the mint that allows another action.
    SessionPolicy,
}

impl Withheld {
    /// The reason clause the refusal of a capped grant carries: the cap that withheld it.
    fn reason(self) -> String {
        match self {
            Self::Boundary => format!("because no permissions boundary allows the {GET_OBJECT} action"),
            Self::SessionPolicy => {
                format!("because no session policy allows the {GET_OBJECT} action")
            }
        }
    }
}

/// One row: the case, the level the bucket policy names, the cap in force, and whether the
/// read succeeds.
struct Row {
    case: &'static str,
    names: Names,
    withheld: Withheld,
    allowed: bool,
}

/// The rows of the table (see the module docs).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bucket policy naming the session, under a permissions boundary",
            names: Names::Session,
            withheld: Withheld::Boundary,
            allowed: true,
        },
        Row {
            case: "a bucket policy naming the session, under a session policy",
            names: Names::Session,
            withheld: Withheld::SessionPolicy,
            allowed: true,
        },
        Row {
            case: "a bucket policy naming the role, under a permissions boundary",
            names: Names::Role,
            withheld: Withheld::Boundary,
            allowed: false,
        },
        Row {
            case: "a bucket policy naming the role, under a session policy",
            names: Names::Role,
            withheld: Withheld::SessionPolicy,
            allowed: false,
        },
        Row {
            case: "a bucket policy naming the account's root, under a permissions boundary",
            names: Names::AccountRoot,
            withheld: Withheld::Boundary,
            allowed: false,
        },
        Row {
            case: "a bucket policy naming the account's root, under a session policy",
            names: Names::AccountRoot,
            withheld: Withheld::SessionPolicy,
            allowed: false,
        },
        Row {
            case: "a bucket policy naming every principal, under a permissions boundary",
            names: Names::EveryPrincipal,
            withheld: Withheld::Boundary,
            allowed: false,
        },
        Row {
            case: "a bucket policy naming every principal, under a session policy",
            names: Names::EveryPrincipal,
            withheld: Withheld::SessionPolicy,
            allowed: false,
        },
        Row {
            case: "a bucket policy excepting another principal, under a permissions boundary",
            names: Names::EveryPrincipalBut,
            withheld: Withheld::Boundary,
            allowed: false,
        },
        Row {
            case: "a bucket policy excepting another principal, under a session policy",
            names: Names::EveryPrincipalBut,
            withheld: Withheld::SessionPolicy,
            allowed: false,
        },
    ]
}

/// RULE: a bucket policy's grant to the principal that signed escapes both caps on the
/// identity behind it, and a grant to any other level of that requester does not (see the
/// module docs).
#[tokio::test]
async fn a_bucket_policy_grant_escapes_the_caps_only_where_it_names_the_requester() {
    let account = engine::emulator_account_id();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let bucket = format!("grant-against-the-caps-{index}");
        let role = format!("grant-against-the-caps-{index}");

        // The bucket and the object, written by the account's own credential.
        let created = emulator
            .s3(ACCOUNT_KEY, "PUT", &format!("/{bucket}"), b"")
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must be created, got {} with {}",
            created.status, created.body
        );
        let written = emulator
            .s3(ACCOUNT_KEY, "PUT", &format!("/{bucket}/{KEY}"), BODY)
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the object must be stored, got {} with {}",
            written.status, written.body
        );

        // The role, which this account may assume, carrying the grant the read needs.
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let (status, body) = emulator
            .query(
                ACCOUNT_KEY,
                "iam",
                "2010-05-08",
                "CreateRole",
                &[
                    ("RoleName", role.clone()),
                    ("AssumeRolePolicyDocument", trust),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the role must be created, got {status} {body}"
        );
        let role_arn = element(&body, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole must answer the Arn, got {body}"));
        let grant = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": GET_OBJECT,
                "Resource": format!("arn:aws:s3:::{bucket}/*"),
            }],
        })
        .to_string();
        let (status, body) = emulator
            .query(
                ACCOUNT_KEY,
                "iam",
                "2010-05-08",
                "PutRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyName", "inline".to_string()),
                    ("PolicyDocument", grant),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the role's inline grant must be stored, got {status} {body}"
        );

        // The cap: a document about ANOTHER action, so it withholds the grant above without
        // denying it explicitly — which is what makes the refusal name the cap rather than a
        // deny.
        let elsewhere = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:ListBucket",
                "Resource": "*",
            }],
        })
        .to_string();
        let mut scope = None;
        match row.withheld {
            Withheld::Boundary => {
                let (status, body) = emulator
                    .query(
                        ACCOUNT_KEY,
                        "iam",
                        "2010-05-08",
                        "CreatePolicy",
                        &[
                            ("PolicyName", format!("ceiling-{index}")),
                            ("PolicyDocument", elsewhere.clone()),
                        ],
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the ceiling policy must be created, got {status} {body}"
                );
                let ceiling = element(&body, "Arn").unwrap_or_else(|| {
                    panic!("case {case:?}: CreatePolicy must answer the Arn, got {body}")
                });
                let (status, body) = emulator
                    .query(
                        ACCOUNT_KEY,
                        "iam",
                        "2010-05-08",
                        "PutRolePermissionsBoundary",
                        &[
                            ("RoleName", role.clone()),
                            ("PermissionsBoundary", ceiling),
                        ],
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the boundary must be attached, got {status} {body}"
                );
            }
            Withheld::SessionPolicy => scope = Some(elsewhere.clone()),
        }

        // The session the read is made as, minted by STS's own `AssumeRole`.
        let mut params = vec![
            ("RoleArn", role_arn.clone()),
            ("RoleSessionName", "capped".to_string()),
            ("DurationSeconds", SESSION_SECONDS.to_string()),
        ];
        if let Some(scope) = &scope {
            params.push(("Policy", scope.clone()));
        }
        let (status, body) = emulator
            .query(ACCOUNT_KEY, "sts", "2011-06-15", "AssumeRole", &params)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the session must be minted, got {status} {body}"
        );
        let key = element(&body, "AccessKeyId")
            .unwrap_or_else(|| panic!("case {case:?}: AssumeRole must answer an AccessKeyId"));
        let session_arn = element(&body, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: AssumeRole must answer the session Arn"));

        // The bucket's own policy, naming the level this row is about. A row about the two
        // elements that name this principal by NOTHING writes the same grant under the
        // whole-element wildcard and under the negated element.
        let (element, principal) = match row.names {
            Names::Session => ("Principal", json!({"AWS": session_arn.clone()})),
            Names::Role => ("Principal", json!({"AWS": role_arn.clone()})),
            Names::AccountRoot => (
                "Principal",
                json!({"AWS": format!("arn:aws:iam::{account}:root")}),
            ),
            Names::EveryPrincipal => ("Principal", json!("*")),
            Names::EveryPrincipalBut => (
                "NotPrincipal",
                // A principal of ANOTHER account, which this account is not the authority on
                // and a resource policy may therefore name.
                json!({"AWS": "arn:aws:iam::210987654321:root"}),
            ),
        };
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                element: principal.clone(),
                "Action": GET_OBJECT,
                "Resource": format!("arn:aws:s3:::{bucket}/*"),
            }],
        })
        .to_string();
        // A statement covering a principal of another account is a PUBLIC policy, and every
        // bucket is created with Block Public Access on, so the guardrail is lifted for the
        // rows that write one — exactly as a client of real S3 must
        // (`PutPublicAccessBlock` with every switch off).
        if matches!(row.names, Names::EveryPrincipal | Names::EveryPrincipalBut) {
            let lifted = emulator
                .s3(
                    ACCOUNT_KEY,
                    "PUT",
                    &format!("/{bucket}?publicAccessBlock"),
                    PUBLIC_ACCESS_ALLOWED.as_bytes(),
                )
                .await;
            assert_eq!(
                lifted.status, 200,
                "case {case:?}: Block Public Access must be liftable, got {} with {}",
                lifted.status, lifted.body
            );
        }
        let stored = emulator
            .s3(
                ACCOUNT_KEY,
                "PUT",
                &format!("/{bucket}?policy"),
                document.as_bytes(),
            )
            .await;
        assert_eq!(
            stored.status, 204,
            "case {case:?}: the bucket policy naming {principal} must be stored, got {} with {}",
            stored.status, stored.body
        );

        let read = emulator
            .s3(&key, "GET", &format!("/{bucket}/{KEY}"), b"")
            .await;
        if row.allowed {
            assert_eq!(
                (read.status, read.body.as_str()),
                (200, "the object the bucket policy grants"),
                "case {case:?}: a grant naming {principal} must stand under the cap, got {} with \
                 {}",
                read.status,
                read.body
            );
        } else {
            assert_eq!(
                read.status, 403,
                "case {case:?}: a grant naming {principal} must stay capped, got {} with {}",
                read.status, read.body
            );
            assert_eq!(
                read.error_code(),
                "AccessDenied",
                "case {case:?}: the refusal must be S3's own class, got {}",
                read.body
            );
            let expected = format!(
                "User: {session_arn} is not authorized to perform: {GET_OBJECT} on resource: \
                 \"arn:aws:s3:::{bucket}/{KEY}\" {}",
                row.withheld.reason()
            );
            assert_eq!(
                read.error_message(),
                expected,
                "case {case:?}: the refusal must name the cap that withheld the grant, got {:?}",
                read.error_message()
            );
        }
    }
}
