// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for, ON THE
//! RESOURCE it asks for — the authorization step taken in front of every operation, before
//! anything is read or written.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what a
//! handler would do, so a caller whose identity-based policies do not grant the action on
//! the resource the request implies — or that an explicit `Deny` covers — is told it is not
//! authorized rather than told anything about that resource, and the call performs nothing.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same record `sts:GetCallerIdentity`
//!    answers from, so the principal a refusal blames is the one the caller reads back for
//!    the credentials it signed with), else the IAM user that owns the long-term key, else
//!    the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN matching does. The
//! lookups stay in this crate because hoisting them into `service-common` would make every
//! service that depends on that crate link the IAM and STS service crates.
//!
//! ## The action and the resource
//!
//! The ACTION is `<signing name>:<OperationName>` — this service's `arnNamespace`, which is
//! also its `sigv4Name` (`smithy_query(query="service_info")`) — read off the request's own
//! resolved identity rather than restated here, so one statement scoped to this service's
//! actions covers every operation of it and nothing outside it.
//!
//! The RESOURCE is the one the REQUEST implies ([`judged_resources`]), and it is what a
//! statement's `Resource` element is matched against — matching the action alone would widen
//! every least-privilege grant this service's resources can be scoped to:
//!
//! * the resource the request NAMES: the ARN it carries at a member bound to one
//!   ([`RESOURCE_ARN_MEMBERS`]), or the ARN this service mints over the identifier it carries
//!   at a member bound to one ([`IDENTIFIER_MEMBERS`]). A request naming SEVERAL (a list
//!   member, or two members of different kinds) implies each of them, and every one has to be
//!   allowed — a selection is authorized for each resource it selects;
//! * for a request that names NONE and whose operation addresses one resource TYPE
//!   ([`ADDRESSED_RESOURCE_TYPE`]), every resource of that type: the account-wide
//!   `…:<type>/*` ARN. An unscoped listing is a call over all of them, so a statement scoped
//!   to one resource of the type does not cover it, while a statement over the type does;
//! * [`ANY_RESOURCE`] for everything else — a request whose operation addresses no resource
//!   of this service (the Region's location catalog, the account's agreements), and a request
//!   whose document this layer cannot read.
//!
//! A request judged against [`ANY_RESOURCE`] names no resource the decision can be scoped to,
//! so for it the GRANT question is the weaker one `iam_authorization` states for a gate that
//! does not know the resource ARN ([`::service_common::iam_authorization::identity_may_allow_action`]):
//! whether any readable `Allow` covers the action at all. Refusing those on the resource
//! element instead would deny calls AWS permits. The DENY question is always decided against
//! the resource, so a `Deny` scoped to an ARN a request does carry still refuses it.
//!
//! Taking the resource from the REQUEST rather than from a stored record is what keeps the
//! decision independent of whether that resource exists, which is also what keeps a refused
//! call from telling an unauthorized caller whether it does.
//!
//! ## The refusal
//!
//! `AccessDeniedException` at HTTP 400, worded as IAM words an authorization failure: the
//! principal, the action and the clause naming which of IAM's rules withheld the grant. It is
//! the AUTHORIZATION layer's answer rather than one of this service's modelled errors — the
//! model declares only `DirectConnectClientException` and `DirectConnectServerException` on
//! every operation (`smithy_query(query="digest")`) — which is why it is rendered in this
//! service's own error envelope beside the handlers rather than returned by one.
//!
//! The sentence states NO resource clause: the recorded refusal of this service carries the
//! principal, the action and the clause and nothing else, so one sentence answers every
//! request it refuses rather than this layer inventing a clause for the resources it derived.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)
//!
//! Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
//! session expiries the clock has already made due; that write is owed at the same instant
//! whether or not anybody called, which is why a REPORTING operation of this service takes
//! this decision too.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The resource IAM writes for a request that addresses no resource of this service.
pub const ANY_RESOURCE: &str = "*";

/// The wire error code this gate's refusal carries.
///
/// Recorded behaviour: the refusal of an unauthorized Direct Connect call is an HTTP 400
/// whose body names `AccessDeniedException`, a shape no operation of this model declares (see
/// the module docs). The STATUS is the one this service's own pre-dispatch envelope carries
/// for a refusal, which is that 400 — rather than the 403 some services answer — and a client
/// branches on both the code and the status.
pub const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The input members this model binds an ARN of a resource of this service to, and so the
/// members a judged resource is read from VERBATIM.
///
/// Source: `smithy_query(query="operation",operation="TagResource,UntagResource,
/// DescribeTags")` — `resourceArn` on the two tag writes and `resourceArns` on the tag read,
/// the only inputs of this model that carry an ARN of this service. A list member implies one
/// resource per element (see the module docs).
const RESOURCE_ARN_MEMBERS: &[&str] = &["resourceArn", "resourceArns"];

/// The input members this model binds a resource IDENTIFIER to, each paired with the ARN
/// resource path of the kind it identifies — the `<path>/<id>` portion of the ARN this
/// service mints for that resource.
///
/// Source: the inputs of this model's operations
/// (`smithy_query(query="operation",operation="DescribeConnections,DeleteConnection,
/// DescribeVirtualInterfaces,DeleteVirtualInterface,DescribeLags,DeleteLag,
/// DescribeDirectConnectGateways,DeleteDirectConnectGateway,GetResiliencyGroup,
/// UpdateConnectionsBillingMode,AssociateConnectionsToResiliencyGroup")`), each mapped to the
/// resource path this crate already builds that resource's ARN under, so no ARN form is
/// spelled twice. An interconnect is addressed as a connection, because an interconnect's id
/// is a `dxcon-` id and its ARN carries the connection path.
const IDENTIFIER_MEMBERS: &[(&str, &str)] = &[
    ("connectionId", crate::state::CONNECTION_ARN_PATH),
    ("connectionIds", crate::state::CONNECTION_ARN_PATH),
    ("interconnectId", crate::state::CONNECTION_ARN_PATH),
    ("parentConnectionId", crate::state::CONNECTION_ARN_PATH),
    ("lagId", crate::state::LAG_ARN_PATH),
    ("virtualInterfaceId", crate::state::VIRTUAL_INTERFACE_ARN_PATH),
    (
        "directConnectGatewayId",
        crate::state::DIRECT_CONNECT_GATEWAY_ARN_PATH,
    ),
    (
        "resiliencyGroupId",
        crate::state::resiliency_groups::RESILIENCY_GROUP_ARN_PATH,
    ),
];

/// The ARN resource path an identifier names by its own PREFIX, for the resource kinds of this
/// service whose ids carry one.
///
/// Several members of this model admit an id of more than one kind — "the ID of the dedicated
/// connection (dxcon-xxxx), interconnect (dxcon-xxxx), or LAG (dxlag-xxxx)"
/// (`smithy_query(query="doc",shape="AssociateMacSecKeyRequest",member="connectionId")`) — so
/// which resource such a value names is read off the value rather than off the member it stood
/// at, and [`IDENTIFIER_MEMBERS`] answers only for an id carrying no prefix of this service (a
/// Direct Connect gateway's, which is an opaque UUID).
const IDENTIFIER_PREFIXES: &[(&str, &str)] = &[
    ("dxcon-", crate::state::CONNECTION_ARN_PATH),
    ("dxlag-", crate::state::LAG_ARN_PATH),
    ("dxvif-", crate::state::VIRTUAL_INTERFACE_ARN_PATH),
    (
        "dxrg-",
        crate::state::resiliency_groups::RESILIENCY_GROUP_ARN_PATH,
    ),
];

/// The resource TYPE each operation addresses when its request names no resource of its own,
/// as the ARN resource path of that type.
///
/// Source: the input of each operation (`smithy_query(query="operation",operation=…)`), whose
/// selector member is OPTIONAL — these are the listings of one resource kind, which a request
/// may make over all of them. An operation absent from this table and naming no resource
/// addresses none of this service's resources (the Region's location catalog, the account's
/// customer agreements) or mints one that does not exist yet (a create), and is judged against
/// [`ANY_RESOURCE`].
const ADDRESSED_RESOURCE_TYPE: &[(&str, &str)] = &[
    ("DescribeConnections", crate::state::CONNECTION_ARN_PATH),
    ("DescribeInterconnects", crate::state::CONNECTION_ARN_PATH),
    ("DescribeHostedConnections", crate::state::CONNECTION_ARN_PATH),
    (
        "DescribeConnectionsOnInterconnect",
        crate::state::CONNECTION_ARN_PATH,
    ),
    ("DescribeLags", crate::state::LAG_ARN_PATH),
    (
        "DescribeVirtualInterfaces",
        crate::state::VIRTUAL_INTERFACE_ARN_PATH,
    ),
    (
        "DescribeDirectConnectGateways",
        crate::state::DIRECT_CONNECT_GATEWAY_ARN_PATH,
    ),
    (
        "DescribeDirectConnectGatewayAssociations",
        crate::state::DIRECT_CONNECT_GATEWAY_ARN_PATH,
    ),
    (
        "DescribeDirectConnectGatewayAssociationProposals",
        crate::state::DIRECT_CONNECT_GATEWAY_ARN_PATH,
    ),
    (
        "DescribeDirectConnectGatewayAttachments",
        crate::state::DIRECT_CONNECT_GATEWAY_ARN_PATH,
    ),
    (
        "ListResiliencyGroups",
        crate::state::resiliency_groups::RESILIENCY_GROUP_ARN_PATH,
    ),
    (
        "ListResiliencyGroupAssociations",
        crate::state::resiliency_groups::RESILIENCY_GROUP_ARN_PATH,
    ),
];

/// One refused request: the sentence IAM states the refusal with, and nothing else — the
/// status and the error shape are this module's constants.
#[derive(Debug, Clone)]
pub struct Denial {
    /// What the caller is told: who was refused, which action, and which of IAM's rules
    /// refused it.
    pub message: String,
}

/// How many distinct resources ONE request is judged against.
///
/// A request names its resources in a list member the caller sizes, so the work the decision
/// costs grows with that list and is bounded here, where the set is built. The ceiling is the
/// longest list of resources any input of this model declares — `ConnectionIdList` is
/// `@length(min: 1, max: 200)` (`smithy_query(query="shape",shape="ConnectionIdList")`) — so
/// every call this service will serve is judged resource by resource, and only a call past
/// every such bound (a `ResourceArnList`, which carries no `@length` and which the store's
/// own `MAX_RESOURCES_PER_CALL` refuses far below this ceiling) is judged the wider way
/// [`judged_resources`] states.
const MAX_JUDGED_RESOURCES: usize = 200;

/// This service's IAM action prefix: the signing name the request's own resolved identity
/// carries, which is this service's `arnNamespace` and `sigv4Name` alike.
#[must_use]
pub fn action_prefix<'ctx>(ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>) -> &'ctx str {
    ctx.identity().signing_name()
}

/// Every resource this request is judged against ([the module docs](self)): the resources it
/// NAMES, else every resource of the type its operation addresses, else [`ANY_RESOURCE`].
///
/// `region` is the Region the request was signed for, which is the Region segment of an ARN
/// this service mints for a regional resource; a gateway and a resiliency group are global, so
/// their ARNs carry no Region, exactly as the builders of those ARNs in this crate write them.
/// `body` is the request's own document, which is where an awsJson request carries every
/// member — a body this layer cannot read as an object names no resource to it.
///
/// A request naming more resources than [`MAX_JUDGED_RESOURCES`] is judged against every
/// resource of each TYPE it named instead — one decision per type rather than per resource,
/// which is the WIDER resource and so never admits a call judging each would refuse.
#[must_use]
pub fn judged_resources(region: &str, operation: &str, body: &[u8]) -> Vec<String> {
    let named = named_resources(region, body);
    if named.len() > MAX_JUDGED_RESOURCES {
        return resource_types_of(&named)
            .into_iter()
            .map(|(region, path)| resource_arn(&region, &path, ANY_RESOURCE))
            .collect();
    }
    if !named.is_empty() {
        return named;
    }
    match resource_path_of(ADDRESSED_RESOURCE_TYPE, operation) {
        // Every resource of the type: the ARN whose identifier is IAM's own any-run wildcard,
        // which a statement over the type matches and a statement scoped to one resource of it
        // does not.
        Some(path) => vec![resource_arn(region, path, ANY_RESOURCE)],
        None => vec![ANY_RESOURCE.to_string()],
    }
}

/// The resources the request's document NAMES: each ARN it carries at a member bound to one,
/// and the ARN of each identifier it carries at a member bound to one.
///
/// A member standing at one of those names in a document whose operation does not declare it
/// is a member the codec discards, which is why each is read as the resource it identifies
/// rather than as a resource of some other kind: the two tables are keyed by the member name
/// the MODEL gives that kind, and no operation of this model names two kinds with one member.
fn named_resources(region: &str, body: &[u8]) -> Vec<String> {
    let Ok(::serde_json::Value::Object(document)) = ::serde_json::from_slice(body) else {
        return Vec::new();
    };
    let mut resources = Vec::new();
    for (member, value) in &document {
        if RESOURCE_ARN_MEMBERS.contains(&member.as_str()) {
            resources.extend(
                strings(value)
                    .into_iter()
                    .filter(|value| {
                        ::service_common::arn::is_resource_arn_of(
                            value,
                            crate::state::DIRECT_CONNECT_ARN_NAMESPACE,
                        )
                    })
                    .map(str::to_string),
            );
        }
        if let Some(path) = resource_path_of(IDENTIFIER_MEMBERS, member) {
            resources.extend(
                strings(value)
                    .into_iter()
                    .filter(|identifier| !identifier.is_empty())
                    .map(|identifier| {
                        // The kind the id itself names, where it carries a prefix of this
                        // service, else the kind the member it stood at is bound to.
                        let path = identifier_prefix_path(identifier).unwrap_or(path);
                        resource_arn(region, path, identifier)
                    }),
            );
        }
    }
    resources.sort();
    resources.dedup();
    resources
}

/// The strings a document member holds: the one it is, or each element of the list it is.
fn strings(value: &::serde_json::Value) -> Vec<&str> {
    match value {
        ::serde_json::Value::String(value) => vec![value.as_str()],
        ::serde_json::Value::Array(values) => {
            values.iter().filter_map(::serde_json::Value::as_str).collect()
        }
        _ => Vec::new(),
    }
}

/// The ARN resource path `table` pairs with `key`, or `None` for a key it does not name.
fn resource_path_of(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(named, _)| *named == key)
        .map(|(_, path)| *path)
}

/// The `(Region, resource path)` of each resource kind `resources` names, read back off the
/// ARNs themselves so the Region a resource of that kind carries is the one its own ARN
/// carried.
fn resource_types_of(resources: &[String]) -> Vec<(String, String)> {
    let mut kinds: Vec<(String, String)> = resources
        .iter()
        .filter_map(|resource| {
            let arn = ::service_common::arn::parse(resource)?;
            let (path, _) = arn.resource.split_once('/')?;
            Some((arn.region.to_string(), path.to_string()))
        })
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

/// The ARN resource path the identifier `identifier` names by its own prefix
/// ([`IDENTIFIER_PREFIXES`]), or `None` for one carrying no prefix of this service.
fn identifier_prefix_path(identifier: &str) -> Option<&'static str> {
    IDENTIFIER_PREFIXES
        .iter()
        .find(|(prefix, _)| identifier.starts_with(prefix))
        .map(|(_, path)| *path)
}

/// The ARN of the resource `identifier` of the kind whose resource path is `path`.
///
/// A Direct Connect gateway and a resiliency group are global — "a Direct Connect gateway is
/// global and visible in any Amazon Web Services Region after it is created" — so their ARNs
/// carry no Region, which is what the builders of those ARNs in [`crate::state`] write and
/// what this has to write too for a statement naming one to match.
fn resource_arn(region: &str, path: &str, identifier: &str) -> String {
    let region = if is_global(path) { "" } else { region };
    ::emulator_server::emulator_arn(
        crate::state::DIRECT_CONNECT_ARN_NAMESPACE,
        region,
        &format!("{path}/{identifier}"),
    )
}

/// Whether the resource kind whose resource path is `path` is global, so its ARN carries no
/// Region.
fn is_global(path: &str) -> bool {
    path == crate::state::DIRECT_CONNECT_GATEWAY_ARN_PATH
        || path == crate::state::resiliency_groups::RESILIENCY_GROUP_ARN_PATH
}

/// Authorize this request, where `operation` is the operation's own name (the routing key the
/// request named) and `resources` every resource it is judged against ([`judged_resources`]).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the refusal otherwise. Taken BEFORE the operation runs, so a refused request
/// reads and writes nothing.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resources: &[String],
) -> Result<(), Denial> {
    let action = iam::iam_action(action_prefix(ctx), operation);
    let caller = caller(engine, ctx);
    let documents = iam::prepare_documents(&caller.documents);
    let boundary = caller
        .boundary
        .as_ref()
        .map(|boundary| iam::prepare_documents(::std::slice::from_ref(boundary)));
    // EVERY resource the request selects has to be allowed: a request over several resources
    // is authorized for each of them, so one the documents do not cover refuses the call.
    for resource in resources {
        decide(&caller, &documents, boundary.as_deref(), &action, resource)?;
    }
    Ok(())
}

/// IAM's decision about ONE `(action, resource)` pair, from the documents in force on the
/// caller: `Ok(())` where they permit it, the refusal naming which rule withheld the grant
/// otherwise.
fn decide(
    caller: &Caller,
    documents: &[iam::PreparedDocument],
    boundary: Option<&[iam::PreparedDocument]>,
    action: &str,
    resource: &str,
) -> Result<(), Denial> {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision below rests on the action and the resource.
    let request = iam::Request::new(action, resource, &caller.principals);
    let identity_said = iam::identity_decision_prepared(documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            action,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted = iam::is_allowed(identity_said, Decision::NotStated)
        || may_allow(documents, action, resource)
        || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            action,
            &iam::no_identity_policy_allows(action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = boundary {
        let reason = match iam::identity_decision_prepared(boundary, &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => {
                if may_allow(boundary, action, resource) {
                    return Ok(());
                }
                iam::no_permissions_boundary_allows(action)
            }
        };
        return Err(not_authorized(&caller.arn, action, &reason));
    }
    Ok(())
}

/// Whether `documents` could allow `action` at all, asked only for a request judged against
/// [`ANY_RESOURCE`] — one that implies no resource of this service, and so may still be about
/// a resource a statement is scoped to (see the module docs).
///
/// A request that DOES imply one is decided against that ARN alone, where the resource element
/// is what AWS matches it on.
fn may_allow(documents: &[iam::PreparedDocument], action: &str, resource: &str) -> bool {
    resource == ANY_RESOURCE && iam::identity_may_allow_action(documents, action)
}

/// The refusal IAM states an authorization failure with: who was refused, which action, and
/// which of IAM's rules refused it. Every value in it comes from the request and from the
/// stored policies — the principal from the credential the request presented, the action from
/// the operation it named.
///
/// The sentence is the shared one for a call that addresses no single resource
/// ([`::service_common::iam_authorization::not_authorized_to_perform_action`]) plus the clause
/// naming the rule, so this service and the others that reach the same decision word it alike
/// (see the module docs for why no resource clause).
fn not_authorized(principal: &str, action: &str, reason: &str) -> Denial {
    Denial {
        message: format!(
            "{} {reason}",
            iam::not_authorized_to_perform_action(principal, action)
        ),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The key
        // id it presented is NOT quoted back — this module echoes no value of the request —
        // and in the assembled emulator the layer that authenticates a request refuses an
        // expired credential before any handler runs.
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                principals: Vec::new(),
                documents: Vec::new(),
                boundary: None,
                account_credential: false,
                unreadable_attachment: false,
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account. A key the IAM store does not hold either
    // really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region the rows below are signed for, and so the Region every regional ARN they
    /// build names.
    const REGION: &str = "us-east-1";

    /// A connection id of the shape this service mints, and a second one no row's grant names.
    const CONNECTION: &str = "dxcon-ffabc123";
    const OTHER_CONNECTION: &str = "dxcon-ff000999";

    /// A caller bounded by `documents` alone: an assumed-role session, which is what a client
    /// reaching this service with a scoped grant signs with.
    fn session(documents: &[&str]) -> Caller {
        Caller {
            arn: "arn:aws:sts::000000000000:assumed-role/dx-reader/session".to_string(),
            principals: vec!["arn:aws:iam::000000000000:role/dx-reader".to_string()],
            documents: documents.iter().map(|text| (*text).to_string()).collect(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        }
    }

    /// An identity-based policy with one `Allow` of `action` on `resource`.
    fn allow(action: &str, resource: &str) -> String {
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}",
               "Resource":"{resource}"}}]}}"#
        )
    }

    /// Whether the documents in force on a session permit `action` on `resource`.
    fn permits(documents: &[&str], action: &str, resource: &str) -> bool {
        let caller = session(documents);
        let prepared = iam::prepare_documents(&caller.documents);
        decide(&caller, &prepared, None, action, resource).is_ok()
    }

    /// The ARN of one connection of this account, in the Region a request is signed for.
    fn connection_arn(id: &str) -> String {
        resource_arn(REGION, crate::state::CONNECTION_ARN_PATH, id)
    }

    /// RULE: the resource a request implies is the resource it NAMES, and every resource of
    /// the type its operation addresses when it names none — so a listing that selects one
    /// resource is judged against that resource and an unscoped one against them all.
    #[test]
    fn the_judged_resource_is_the_one_the_request_implies() {
        // (case, operation, the request document, the resources it is judged against)
        let rows: Vec<(&str, &str, String, Vec<String>)> = vec![
            (
                "a listing naming one connection",
                "DescribeConnections",
                format!(r#"{{"connectionId":"{CONNECTION}"}}"#),
                vec![connection_arn(CONNECTION)],
            ),
            (
                "the same listing naming none",
                "DescribeConnections",
                "{}".to_string(),
                vec![connection_arn(ANY_RESOURCE)],
            ),
            (
                "a listing of another resource type naming none",
                "DescribeLags",
                "{}".to_string(),
                vec![resource_arn(REGION, crate::state::LAG_ARN_PATH, ANY_RESOURCE)],
            ),
            (
                "a listing of a GLOBAL resource type, whose ARN carries no Region",
                "DescribeDirectConnectGateways",
                "{}".to_string(),
                vec![crate::state::gateway_arn(ANY_RESOURCE)],
            ),
            (
                "a write naming the resource it acts on",
                "DeleteConnection",
                format!(r#"{{"connectionId":"{CONNECTION}"}}"#),
                vec![connection_arn(CONNECTION)],
            ),
            (
                "a write naming a list of resources",
                "UpdateConnectionsBillingMode",
                format!(r#"{{"connectionIds":["{CONNECTION}","{OTHER_CONNECTION}"]}}"#),
                vec![connection_arn(OTHER_CONNECTION), connection_arn(CONNECTION)],
            ),
            (
                "a member admitting an id of several kinds, naming a LAG",
                "AssociateMacSecKey",
                r#"{"connectionId":"dxlag-ff000111","cak":"0","ckn":"0"}"#.to_string(),
                vec![resource_arn(
                    REGION,
                    crate::state::LAG_ARN_PATH,
                    "dxlag-ff000111",
                )],
            ),
            (
                "a tag read naming resources by ARN",
                "DescribeTags",
                format!(r#"{{"resourceArns":["{}"]}}"#, connection_arn(CONNECTION)),
                vec![connection_arn(CONNECTION)],
            ),
            (
                "an operation that addresses no resource of this service",
                "DescribeLocations",
                "{}".to_string(),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a create, which names no resource that exists yet",
                "CreateConnection",
                r#"{"location":"EqDC2","bandwidth":"1Gbps","connectionName":"a"}"#.to_string(),
                vec![ANY_RESOURCE.to_string()],
            ),
            (
                "a document this layer cannot read",
                "DescribeConnections",
                "not a document".to_string(),
                vec![connection_arn(ANY_RESOURCE)],
            ),
        ];
        for (case, operation, body, expected) in rows {
            let mut expected = expected;
            expected.sort();
            let judged = judged_resources(REGION, operation, body.as_bytes());
            assert_eq!(
                judged, expected,
                "case {case:?}: expected {operation} over {body} to be judged against \
                 {expected:?}, got {judged:?}"
            );
        }
    }

    /// RULE: a request naming more resources than one decision apiece is judged against every
    /// resource of each type it named — the wider resource, so nothing a per-resource
    /// decision would refuse is admitted.
    #[test]
    fn a_request_naming_more_resources_than_the_ceiling_is_judged_over_their_types() {
        let ids: Vec<String> = (0..=MAX_JUDGED_RESOURCES)
            .map(|nth| format!("dxcon-{nth:08x}"))
            .collect();
        let body = ::serde_json::json!({ "connectionIds": ids }).to_string();
        let judged = judged_resources(REGION, "UpdateConnectionsBillingMode", body.as_bytes());
        assert_eq!(
            judged,
            vec![connection_arn(ANY_RESOURCE)],
            "case \"a list one past the ceiling\": expected the connection type's own ARN, got \
             {judged:?}"
        );
        let within = ::serde_json::json!({ "connectionIds": ids[..2] }).to_string();
        let judged = judged_resources(REGION, "UpdateConnectionsBillingMode", within.as_bytes());
        assert_eq!(
            judged.len(),
            2,
            "case \"a list within the ceiling\": expected one resource per named connection, \
             got {judged:?}"
        );
    }

    /// RULE: a statement authorizes the call only where its `Resource` element covers the
    /// resource the request implies — the action alone is not enough.
    #[test]
    fn a_grants_resource_element_decides_the_call() {
        let action = iam::iam_action(
            crate::state::DIRECT_CONNECT_ARN_NAMESPACE,
            "DescribeConnections",
        );
        let one_connection = allow(&action, &connection_arn(CONNECTION));
        let every_connection = allow(&action, &connection_arn(ANY_RESOURCE));
        let everything = allow(&action, ANY_RESOURCE);
        let another_action = allow("directconnect:DescribeLags", ANY_RESOURCE);
        // (case, the documents in force, the resource the request implies, permitted)
        let rows: Vec<(&str, Vec<&str>, String, bool)> = vec![
            (
                "a grant on every resource, naming one connection",
                vec![&everything],
                connection_arn(CONNECTION),
                true,
            ),
            (
                "a grant on every resource, naming none",
                vec![&everything],
                connection_arn(ANY_RESOURCE),
                true,
            ),
            (
                "a grant on one connection, naming that connection",
                vec![&one_connection],
                connection_arn(CONNECTION),
                true,
            ),
            (
                "a grant on one connection, naming none",
                vec![&one_connection],
                connection_arn(ANY_RESOURCE),
                false,
            ),
            (
                "a grant on one connection, naming another",
                vec![&one_connection],
                connection_arn(OTHER_CONNECTION),
                false,
            ),
            (
                "a grant over the whole resource type, naming none",
                vec![&every_connection],
                connection_arn(ANY_RESOURCE),
                true,
            ),
            (
                "a grant over the whole resource type, naming one connection",
                vec![&every_connection],
                connection_arn(CONNECTION),
                true,
            ),
            (
                "a grant on one connection, where the request implies no resource at all",
                vec![&one_connection],
                ANY_RESOURCE.to_string(),
                true,
            ),
            ("no document at all", vec![], connection_arn(CONNECTION), false),
            (
                "a grant of another action on every resource",
                vec![&another_action],
                connection_arn(CONNECTION),
                false,
            ),
        ];
        for (case, documents, resource, permitted) in rows {
            let reached = permits(&documents, &action, &resource);
            assert_eq!(
                reached, permitted,
                "case {case:?}: expected {action} on {resource:?} to be permitted={permitted}, \
                 got {reached}"
            );
        }
    }

    /// RULE: an explicit `Deny` refuses whatever an `Allow` says, and a request implying no
    /// resource is refused by a `Deny` scoped to the resource it does carry.
    #[test]
    fn an_explicit_deny_refuses_the_call() {
        let action = iam::iam_action(
            crate::state::DIRECT_CONNECT_ARN_NAMESPACE,
            "DescribeConnections",
        );
        let denied = format!(
            r#"{{"Version":"2012-10-17","Statement":[
               {{"Effect":"Allow","Action":"{action}","Resource":"*"}},
               {{"Effect":"Deny","Action":"{action}","Resource":"{}"}}]}}"#,
            connection_arn(CONNECTION)
        );
        let refused = permits(&[&denied], &action, &connection_arn(CONNECTION));
        assert!(
            !refused,
            "case \"a deny on the connection the request names\": expected the call to be \
             refused, got permitted"
        );
        let other = permits(&[&denied], &action, &connection_arn(OTHER_CONNECTION));
        assert!(
            other,
            "case \"a deny on another connection\": expected the call to be permitted, got \
             refused"
        );
    }

    /// RULE: the refusal names the principal, the action and which of IAM's rules withheld the
    /// grant — every part taken from the request and the stored policies — and no resource.
    #[test]
    fn the_refusal_is_iams_own_sentence() {
        let action = iam::iam_action(
            crate::state::DIRECT_CONNECT_ARN_NAMESPACE,
            "DescribeConnections",
        );
        let caller = session(&[]);
        let refusal = decide(
            &caller,
            &[],
            None,
            &action,
            &connection_arn(ANY_RESOURCE),
        )
        .expect_err("a session carrying no document is refused");
        assert_eq!(
            refusal.message,
            format!(
                "User: {} is not authorized to perform: {action} because no identity-based \
                 policy allows the {action} action",
                caller.arn
            ),
            "case \"a session carrying no document\": expected IAM's wording, got {:?}",
            refusal.message
        );
    }
}
