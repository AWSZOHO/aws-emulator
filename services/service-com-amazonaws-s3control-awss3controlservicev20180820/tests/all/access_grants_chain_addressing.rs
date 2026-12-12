// SPDX-License-Identifier: CC0-1.0

//! The whole S3 Access Grants chain — the instance, each registered location and each grant on
//! it — read, released and refused at EVERY endpoint authority a client resolves.
//!
//! # The rule under test
//!
//! **Every account-scoped S3 Control operation carries the modelled endpoint host prefix
//! `{AccountId}.` and binds `AccountId` as both `@httpHeader("x-amz-account-id")` and
//! `@hostLabel`, so a client addresses `<12-digit account id>.<whatever endpoint authority it
//! resolved>` — and what such a request is answered is decided by the account it names, the
//! Region it was signed for and the recorded state alone, NEVER by how the endpoint is spelled:
//! a resource reads back the same bytes at every spelling, a delete sent to any one of them
//! releases it, and from then on every spelling answers that resource's own not-found
//! refusal.**
//!
//! `smithy_query(query="operation", operation="GetAccessGrantsInstance,GetAccessGrantsLocation,
//! GetAccessGrant")` carries that binding on all three readers: `endpoint.hostPrefix` is
//! `{AccountId}.`, and `AccountId` is `@required`, `hostLabel` and `httpHeader:
//! x-amz-account-id`. An AWS SDK applies that prefix UNCONDITIONALLY — to the public
//! `s3-control.<region>.amazonaws.com` endpoint and to an endpoint URL it was configured with
//! alike — so the authority a client of this emulator dials carries the account ahead of
//! whatever it resolved, and nothing behind the host changes.
//!
//! # What this suite pins that the siblings do not
//!
//! [`crate::access_grants_instance_addressing`] drives the instance SINGLETON and the listings
//! over these same spellings; [`crate::access_grants_location_delete`] drives the location and
//! grant lifecycle, but only at the public endpoint. What only this suite reaches is the chain a
//! client verifying deployed resources reads — the instance, a location and a grant addressed by
//! their own ids — over every spelling at once, with the releases sent to the prefixed
//! authorities too and the post-release refusals asserted at every one of them.
//!
//! The table differs along what the rule generalises over: the authority the modelled prefix
//! sits ahead of (the public endpoint, a loopback address with and without a port, a named
//! host), whether the authority carries the prefix at all, whether the URI is written in origin
//! or absolute form, which resource of the chain is addressed (the instance, a location
//! registered at the default scope and so carrying the documented id, a location registered at a
//! bucket-and-prefix scope and so carrying a minted one, and the grant on each of them), and
//! the permission each grant carries.

use crate::access_grants_data_plane::{create_grant, create_instance, create_location};
use crate::access_grants_instance_addressing::{addressing_forms, send, Addressing};
use crate::access_point_lifecycle::{Emulator, Reply, ACCOUNT, NO_CONTENT, REGION};

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::{
    ACCESS_GRANTS_INSTANCE_ID, ACCESS_GRANTS_LOCATION_DEFAULT_ID, DEFAULT_LOCATION_SCOPE,
    PERMISSION_READ, PERMISSION_READWRITE,
};

/// What `GetAccessGrantsInstance` answers an account holding no instance in the Region the
/// request was signed for: the status, the `<Code>` and the fixed sentence beside it. Recorded
/// behaviour — the model declares no errors for this operation — and spelled out here rather
/// than imported from the service, so a change to the wording has to fail.
const NO_INSTANCE: (u16, &str, &str) = (
    404,
    "AccessGrantsInstanceNotExistsError",
    "Access Grants Instance does not exist",
);

/// What a read answers for a location id the request's instance holds no registration at. See
/// [`NO_INSTANCE`] for why it is written out.
const NO_LOCATION: (u16, &str, &str) = (
    404,
    "NoSuchAccessGrantsLocationError",
    "The specified access grants location does not exist",
);

/// What a read answers for a grant id the request's instance holds no grant at. See
/// [`NO_INSTANCE`] for why it is written out.
const NO_GRANT: (u16, &str, &str) = (
    404,
    "NoSuchAccessGrantError",
    "The specified access grant does not exist",
);

/// One link of the chain the rows below register: a location and the grant on it.
struct Link {
    case: &'static str,
    /// The S3 URI path the location is registered for.
    location_scope: &'static str,
    /// The sub-prefix the grant narrows that scope by.
    sub_prefix: &'static str,
    /// The permission the grant carries, one of the modelled `Permission` values.
    permission: &'static str,
    /// The location id the registration must answer, for the scope whose id is documented
    /// rather than minted (`AccessGrantsLocationId`: the default location's id is `default`).
    documented_id: Option<&'static str>,
}

/// The chain every assertion below runs over: the default location, whose id S3 Access Grants
/// documents, and a bucket-and-prefix location, whose id is minted — each with a grant of its
/// own, under different permissions.
fn links() -> [Link; 2] {
    [
        Link {
            case: "the default location",
            location_scope: DEFAULT_LOCATION_SCOPE,
            sub_prefix: "reports-bucket/*",
            permission: PERMISSION_READ,
            documented_id: Some(ACCESS_GRANTS_LOCATION_DEFAULT_ID),
        },
        Link {
            case: "a bucket-and-prefix location",
            location_scope: "s3://finance-bucket/quarterly/",
            sub_prefix: "2026/*",
            permission: PERMISSION_READWRITE,
            documented_id: None,
        },
    ]
}

/// One resource of the chain as a client reads it back: the call's case, the path addressing it,
/// the element and value the answer must carry, and the refusal every read of it answers once it
/// is gone.
struct Resource {
    case: String,
    path: String,
    reports: (&'static str, String),
    missing: (u16, &'static str, &'static str),
}

/// Read `resource` as `form` spells the endpoint.
async fn read(emulator: &Emulator, form: &Addressing, resource: &Resource) -> Reply {
    send(emulator, form, ACCOUNT, "GET", &resource.path, "").await
}

/// Assert `reply` is `resource`'s own not-found refusal — status, `<Code>` and sentence.
fn assert_missing(resource: &Resource, form: &Addressing, reply: &Reply) {
    let (status, code, message) = resource.missing;
    assert_eq!(
        (
            reply.status,
            reply.code(),
            reply.text("Message").unwrap_or_default()
        ),
        (status, code.to_string(), message.to_string()),
        "case {:?} over {:?}: expected the not-found refusal of a released resource, got {} \
         with body {}",
        resource.case,
        form.case,
        reply.status,
        reply.body
    );
}

/// Register the chain in the account's instance, through the endpoint an SDK builds against the
/// public endpoint, and answer the resources a client then reads back.
async fn registered_chain(emulator: &Emulator) -> Vec<Resource> {
    let instance = create_instance(emulator, ACCOUNT, REGION).await;
    assert_eq!(
        (
            instance.status,
            instance.text("AccessGrantsInstanceId").unwrap_or_default()
        ),
        (200, ACCESS_GRANTS_INSTANCE_ID.to_string()),
        "setup: expected CreateAccessGrantsInstance to record the singleton, got {} with body {}",
        instance.status,
        instance.body
    );

    let mut resources = vec![Resource {
        case: "GetAccessGrantsInstance".to_string(),
        path: "/v20180820/accessgrantsinstance".to_string(),
        reports: (
            "AccessGrantsInstanceId",
            ACCESS_GRANTS_INSTANCE_ID.to_string(),
        ),
        missing: NO_INSTANCE,
    }];
    for link in links() {
        let registered = create_location(emulator, ACCOUNT, REGION, link.location_scope).await;
        let location_id = registered
            .text("AccessGrantsLocationId")
            .unwrap_or_default();
        assert_eq!(
            (registered.status, registered.text("LocationScope")),
            (200, Some(link.location_scope.to_string())),
            "setup {:?}: expected the registration to answer its scope, got {} with body {}",
            link.case,
            registered.status,
            registered.body
        );
        if let Some(documented) = link.documented_id {
            assert_eq!(
                location_id, documented,
                "setup {:?}: expected the documented location id, got {location_id:?}",
                link.case
            );
        }

        let granted = create_grant(
            emulator,
            ACCOUNT,
            REGION,
            &location_id,
            Some(link.sub_prefix),
            link.permission,
        )
        .await;
        let grant_id = granted.text("AccessGrantId").unwrap_or_default();
        assert_eq!(
            (granted.status, granted.text("Permission")),
            (200, Some(link.permission.to_string())),
            "setup {:?}: expected CreateAccessGrant to answer its permission, got {} with body {}",
            link.case,
            granted.status,
            granted.body
        );

        resources.push(Resource {
            case: format!("GetAccessGrantsLocation on {}", link.case),
            path: format!("/v20180820/accessgrantsinstance/location/{location_id}"),
            reports: ("AccessGrantsLocationId", location_id),
            missing: NO_LOCATION,
        });
        resources.push(Resource {
            case: format!("GetAccessGrant on {}", link.case),
            path: format!("/v20180820/accessgrantsinstance/grant/{grant_id}"),
            reports: ("AccessGrantId", grant_id),
            missing: NO_GRANT,
        });
    }
    resources
}

/// Rule, first half: every resource of the chain reads back the SAME answer at every endpoint
/// spelling a client resolves — the modelled host prefix ahead of each authority this service is
/// reached at, the bare authority with the account in the header alone, and the absolute-form URI
/// — and each answer reports the resource the registration recorded.
#[tokio::test]
async fn every_resource_of_the_chain_reads_the_same_at_every_endpoint_spelling() {
    let emulator = Emulator::start();
    let resources = registered_chain(&emulator).await;
    let forms = addressing_forms(ACCOUNT);

    for resource in &resources {
        let (element, value) = &resource.reports;
        let baseline = read(&emulator, &forms[0], resource).await;
        assert_eq!(
            (baseline.status, baseline.text(element)),
            (200, Some(value.clone())),
            "case {:?} over {:?}: expected the read to report <{element}> {value:?}, got {} with \
             body {}",
            resource.case,
            forms[0].case,
            baseline.status,
            baseline.body
        );
        for form in &forms[1..] {
            let answered = read(&emulator, form, resource).await;
            assert_eq!(
                (answered.status, &answered.body),
                (baseline.status, &baseline.body),
                "case {:?} over {:?}: expected the same answer as over {:?}, got {} with body {}",
                resource.case,
                form.case,
                forms[0].case,
                answered.status,
                answered.body
            );
        }
    }
}

/// Rule, second half: a release sent to any endpoint spelling releases the resource, and from
/// then on EVERY spelling answers that resource's own not-found refusal — the grants and the
/// locations first, each released through a different spelling, then the instance they belonged
/// to.
#[tokio::test]
async fn a_released_resource_is_refused_as_missing_at_every_endpoint_spelling() {
    let emulator = Emulator::start();
    let resources = registered_chain(&emulator).await;
    let forms = addressing_forms(ACCOUNT);

    // The grants go first and the locations after them, because a location a grant still
    // references is held back — and each release is addressed at a different spelling, so no
    // spelling is the only one a write is accepted at.
    let mut released = 0usize;
    for (index, link) in links().into_iter().enumerate() {
        let location = &resources[1 + index * 2];
        let grant = &resources[2 + index * 2];
        for resource in [grant, location] {
            let form = &forms[released % forms.len()];
            let deleted = send(&emulator, form, ACCOUNT, "DELETE", &resource.path, "").await;
            assert_eq!(
                deleted.status, NO_CONTENT,
                "case {:?} over {:?} ({}): expected the release to answer {NO_CONTENT}, got {} \
                 with body {}",
                resource.case, form.case, link.case, deleted.status, deleted.body
            );
            released += 1;

            // Released at one spelling, missing at all of them.
            for form in &forms {
                assert_missing(resource, form, &read(&emulator, form, resource).await);
            }
        }
    }

    // The instance is released last, once it holds neither a grant nor a location, and the
    // singleton read then answers its own refusal at every spelling too.
    let form = &forms[released % forms.len()];
    let deleted = send(
        &emulator,
        form,
        ACCOUNT,
        "DELETE",
        "/v20180820/accessgrantsinstance",
        "",
    )
    .await;
    assert_eq!(
        deleted.status, NO_CONTENT,
        "case {:?}: expected the instance release to answer {NO_CONTENT}, got {} with body {}",
        form.case, deleted.status, deleted.body
    );
    let instance = &resources[0];
    for form in &forms {
        assert_missing(instance, form, &read(&emulator, form, instance).await);
    }
}
