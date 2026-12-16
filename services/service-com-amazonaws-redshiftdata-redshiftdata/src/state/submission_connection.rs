// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION one submission runs on: the data warehouse it addresses, the
//! database it opens there, and the identity it authenticates as.
//!
//! Every operation of this service that reaches a database resolves the same
//! connection members — `ClusterIdentifier`/`WorkgroupName`/`SessionId`,
//! `Database`, and one of the two authorization methods (`DbUser` for temporary
//! credentials, `SecretArn` for Secrets Manager) — so they are read once, here,
//! rather than per operation.

use super::*;

/// The connection members of a submit request, as the wire carried them.
///
/// `ExecuteStatement` and `BatchExecuteStatement` document the SAME
/// authorization combinations, so both resolve them here rather than each
/// deciding for itself.
#[derive(Debug, Default, Clone, Copy)]
pub struct ConnectionRequest<'a> {
    /// `ClusterIdentifier`: a provisioned cluster.
    pub cluster_identifier: Option<&'a String>,
    /// `WorkgroupName`: a serverless workgroup.
    pub workgroup_name: Option<&'a String>,
    /// `SessionId`: a session a previous statement opened.
    pub session_id: Option<&'a String>,
    /// `Database`.
    pub database: Option<&'a String>,
    /// `DbUser`: temporary-credentials authorization.
    pub db_user: Option<&'a String>,
    /// `SecretArn`: Secrets Manager authorization.
    pub secret_arn: Option<&'a String>,
}

/// The data warehouse, database and authorization method a submission runs
/// under.
#[derive(Debug)]
pub struct Connection {
    /// The cluster or workgroup.
    pub target: ConnectionTarget,
    /// The database name.
    pub database: String,
    /// `DbUser`, when authenticating with temporary credentials.
    pub db_user: Option<String>,
    /// `SecretArn`, when authenticating with Secrets Manager.
    pub secret_arn: Option<String>,
}

/// Why a request's connection members do not name exactly one data warehouse,
/// one database and one authorization method.
///
/// The two target faults are kept apart although the service answers both with
/// the same sentence: they are different requests — one selects nothing, the
/// other selects two endpoints — so a reader of this enum can tell them apart
/// even though the refusal does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadConnection {
    /// The request names NO compute target at all: no warehouse and no session.
    NoTarget,
    /// The request names more than one compute target at once, so which endpoint
    /// it addresses is not decided — unless none of the targets it named exists
    /// in the Region, in which case there is no endpoint for it at all and that
    /// is what the service reports
    /// ([`warehouse::names_only_absent_targets`](crate::state::warehouse::names_only_absent_targets)).
    SeveralTargets,
    /// No warehouse, but a `SessionId`: the warehouse and database this
    /// request runs against are the ones its SESSION was opened with, so they
    /// are resolved from the session store
    /// ([`ComAmazonawsRedshiftdataRedshiftdataState::session_connection`])
    /// rather than from the request.
    SessionOnly,
    /// No database.
    NoDatabase,
    /// Two authorization methods at once.
    BothAuthMethods,
}

impl BadConnection {
    /// What is wrong with the request, as a `ValidationException` message.
    /// [`BadConnection::SessionOnly`] is NOT a malformed request, so its text
    /// says what is missing from the emulator instead.
    ///
    /// `selectors` are the compute-target selectors the CALLING operation
    /// accepts, which is the only part of the target-selection sentence that
    /// differs between operations ([`TargetSelectors`]).
    pub fn message(self, selectors: TargetSelectors) -> String {
        match self {
            // Nothing the request named could resolve to an endpoint, so there
            // is nothing but the SELECTION to report: the canonical sentence,
            // which is also what naming two warehouses gets.
            Self::NoTarget | Self::SeveralTargets => selectors.one_target_message(),
            Self::SessionOnly => {
                "SessionId does not name a live session: the warehouse and database a statement \
                 runs against are the ones its session was opened with"
                    .to_string()
            }
            Self::NoDatabase => "Database is required".to_string(),
            Self::BothAuthMethods => {
                "DbUser and SecretArn cannot both be supplied: DbUser authenticates with \
                 temporary credentials and SecretArn with Secrets Manager"
                    .to_string()
            }
        }
    }

}

impl ConnectionRequest<'_> {
    /// Resolve the one data warehouse, database and authorization method the
    /// documented combinations name.
    ///
    /// A statement runs against ONE target. The service enumerates the targets
    /// the CALLING operation accepts in the one sentence it refuses a bad
    /// selection with — a provisioned cluster (`ClusterIdentifier`), a
    /// serverless workgroup (`WorkgroupName`), and, where that operation models
    /// them, a Glue resource or a session a previous statement opened
    /// (`SessionId`) — so a request that names two of them does not decide
    /// which endpoint it addresses ([`BadConnection::SeveralTargets`]), and one
    /// that names none of them selects nothing ([`BadConnection::NoTarget`]);
    /// both carry that message ([`TargetSelectors::one_target_message`]). Every
    /// documented authorization combination then
    /// supplies the database; `SecretArn` selects Secrets Manager authorization
    /// and `DbUser` temporary credentials, which are alternatives, so supplying
    /// both names two methods for one submission.
    ///
    /// The session-reuse form, where the single target is the `SessionId`,
    /// carries its connection on the SESSION: it is reported as
    /// [`BadConnection::SessionOnly`], which a handler resolves against the
    /// session store
    /// ([`ComAmazonawsRedshiftdataRedshiftdataState::session_connection`])
    /// before deciding anything — only a `SessionId` that names no live session
    /// is a request this cannot serve.
    pub fn resolve(self) -> Result<Connection, BadConnection> {
        let cluster = non_empty(self.cluster_identifier);
        let workgroup = non_empty(self.workgroup_name);
        let session = non_empty(self.session_id);
        // ONE target, counted over every target the service's own message
        // enumerates: a provisioned cluster, a serverless workgroup and a
        // session a previous statement opened are each an endpoint of their own,
        // so a request naming two of them does not decide which it addresses and
        // one naming none of them selects nothing.
        let selected = [cluster.is_some(), workgroup.is_some(), session.is_some()]
            .into_iter()
            .filter(|named| *named)
            .count();
        if selected > 1 {
            return Err(BadConnection::SeveralTargets);
        }
        if selected == 0 {
            return Err(BadConnection::NoTarget);
        }
        let target = match (cluster, workgroup) {
            (Some(cluster), None) => ConnectionTarget::Cluster(cluster),
            (None, Some(workgroup)) => ConnectionTarget::Workgroup(workgroup),
            // The one remaining selection is the session, whose connection the
            // session store holds rather than the request.
            _ => return Err(BadConnection::SessionOnly),
        };
        let Some(database) = non_empty(self.database) else {
            return Err(BadConnection::NoDatabase);
        };
        let db_user = non_empty(self.db_user);
        let secret_arn = non_empty(self.secret_arn);
        if db_user.is_some() && secret_arn.is_some() {
            return Err(BadConnection::BothAuthMethods);
        }
        Ok(Connection {
            target,
            database,
            // A submission that names NEITHER method authenticates with the
            // temporary credentials of the identity it was signed with, and the
            // database user it then runs as is derived from that identity rather
            // than carried by the request ([`caller_database_user`]) — so the
            // statement reports the user it really ran as even though its
            // submission named none.
            db_user: match (db_user, &secret_arn) {
                (Some(named), _) => Some(named),
                (None, None) => Some(caller_database_user()),
                (None, Some(_secret)) => None,
            },
            secret_arn,
        })
    }

}

/// The database user a submission that names no authorization method of its own
/// runs as: the one the IAM identity it was signed with is mapped to.
///
/// "The database user name is derived from the IAM identity. For example,
/// arn:iam::123456789012:user:foo has the database user name IAM:foo"
/// (`smithy_query(query="doc", operation="ExecuteStatement")`) — which is why such
/// a submission reports a `DbUser` it never sent. The identity is the one this
/// emulator reports as the caller ([`statement_events::submitting_principal`], the
/// same principal a statement's event names), and the mapping onto a database user
/// is the one Amazon Redshift's own control plane mints credentials for
/// ([`service_common::redshift_database_users`]), so the two cannot disagree about
/// which database principal a statement belongs to.
pub fn caller_database_user() -> String {
    ::service_common::redshift_database_users::iam_identity_db_user(
        &statement_events::submitting_principal(),
    )
}

/// The cluster-local principal a submission that names the database user
/// `db_user` connects as.
///
/// A submission authenticating with temporary credentials as a named database
/// user connects with a credential minted for that user, and such a credential
/// logs on as that user's IAM identity — "the database user name is derived from
/// the IAM identity. For example, arn:iam::123456789012:user:foo has the database
/// user name IAM:foo" (`smithy_query(query="doc", operation="ExecuteStatement")`).
/// So the identity is the one prefix every IAM identity logs on under, joined to
/// the name the request carried; a `DbUser` that already carries that prefix
/// names the same identity rather than a second one.
#[must_use]
pub fn connecting_identity(db_user: &str) -> String {
    format!("{PREFIX}{}", bare_database_user(db_user))
}

/// The prefix a database user of an IAM identity carries, under which a
/// temporary credential logs on.
const PREFIX: &str = ::service_common::redshift_database_users::IAM_IDENTITY_DB_USER_PREFIX;

/// The name a `DbUser` carries without the prefix a credential logs on under, so
/// the user the request names and the identity that logs on as it are one
/// database user rather than two.
fn bare_database_user(db_user: &str) -> &str {
    db_user.strip_prefix(PREFIX).unwrap_or(db_user)
}

/// What a connection attempt is ENDED with when the database the submission
/// names holds no user for the identity it authenticates as.
///
/// The Data API accepts the submission and reports this as the statement's
/// `Error`, exactly as it reports a connection to a database the warehouse has
/// none of ([`warehouse::absent_database_message`]): the backend the connection
/// was asked of is what answers, and it answers with the fatal line it ends the
/// attempt on, naming the identity it has no user for.
#[must_use]
pub fn absent_database_user_message(identity: &str) -> String {
    format!("FATAL: user \"{identity}\" does not exist")
}

/// Whether the database `database` of `target` decides that it holds NO database
/// user for the `DbUser` a submission names — and, when it does, the fatal line
/// the connection attempt is ended with.
///
/// A `DbUser` authenticates with a credential for a database user of the
/// warehouse, and `GetClusterCredentials$DbUser` states what happens when there
/// is no such user: "the command succeeds but the connection attempt will fail
/// because the user doesn't exist in the database". So the user is resolved
/// against the warehouse's own catalogue of database users — the admin user it
/// was created with, and every user a connection presenting an auto-create
/// credential has created since
/// ([`database_principals::Principals::users`]) — under either name one database
/// user is known by: the name the warehouse's control plane created it as, and
/// the IAM identity that logs on as it.
///
/// NOTHING is decided from silence, the rule the rest of this service follows for
/// a warehouse whose owner could not be asked ([`warehouse::TargetFacts`]): a
/// database this emulator holds no catalogue of users for — one no control plane
/// published its users into, which is every warehouse whose owner is not mounted
/// beside this service — says nothing about any user, so the submission is served
/// as it is today. A database whose catalogue did not answer while an execution
/// held it decides nothing either.
pub async fn absent_database_user<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsRedshiftdataRedshiftdataState>,
    target: &ConnectionTarget,
    database: &str,
    db_user: Option<&str>,
) -> Option<String> {
    let db_user = db_user.filter(|named| !named.is_empty())?;
    // A reporting read never OPENS a database: the catalogue is the one this
    // emulator already holds, and a database nothing has opened holds no
    // catalogue of users to judge against.
    let handle = state.lock().open_database(target, database)?;
    // The lock guarding a database is held for a whole execution, so the read
    // runs on the blocking pool under the same budget a catalog read runs under
    // rather than pinning an async worker behind a slow statement.
    let budget = catalog_request_budget(engine);
    let held = ::tokio::time::timeout(
        budget,
        ::tokio::task::spawn_blocking(move || {
            handle
                .lock()
                .unwrap_or_else(::std::sync::PoisonError::into_inner)
                .principals
                .users()
        }),
    )
    .await;
    let Ok(Ok(held)) = held else {
        return None;
    };
    if held.is_empty() {
        return None;
    }
    let bare = bare_database_user(db_user);
    let identity = connecting_identity(db_user);
    let holds_user = held.iter().any(|user| {
        user.name.eq_ignore_ascii_case(bare) || user.name.eq_ignore_ascii_case(&identity)
    });
    (!holds_user).then(|| absent_database_user_message(&identity))
}
