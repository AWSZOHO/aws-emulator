// SPDX-License-Identifier: CC0-1.0

//! What an S3 Control answer that carries NO body says about its content type,
//! driven end to end over HTTP.
//!
//! The rule under test: a `content-type` describes the body a response carries,
//! so a response that carries none announces none. Every operation of this
//! service whose modelled output is `smithy.api#Unit` reports no document — the
//! deletes, the puts that report nothing back — and its answer carries no
//! content type at all, whether the status is the `204 No Content` most of them
//! answer or the empty `200` the account-level public-access block put answers.
//! A client or proxy that trusts the header and parses the zero bytes as XML
//! otherwise fails out of a success. An answer that DOES carry a document keeps
//! the media type its renderer announced, this service's documents being XML —
//! a reader's and a failure's envelope alike.
//!
//! Each row differs along something the rule generalises over: the operation and
//! the resource family it belongs to (access points, Access Grants, the
//! account-level public-access block, Storage Lens configurations), the verb,
//! the status the empty answer carries, whether the resource the call is about
//! was there to begin with, and the Region the request is signed for. The
//! recorded wire answer this rule was filed from — the Storage Lens
//! configuration delete — is one of these rows.
//!
//! The harness, the request builder and the XML readers are the sibling suites':
//! every call goes through the multi-service router, so a passing row is a claim
//! about the wire.

use crate::access_grants_data_plane::{create_grant, create_instance, create_location};
use crate::access_grants_location_delete::{delete_grant, delete_location};
use crate::access_point_lifecycle::{call_in_region, Emulator, Reply, ACCOUNT, NO_CONTENT, REGION, XMLNS};
use crate::storage_lens_configuration::{documents, put_configuration};

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::PERMISSION_READ;

/// A second signing Region, so a row can show the rule is not a property of the
/// Region the request is signed for.
const OTHER_REGION: &str = "eu-central-1";

/// The header a response describes its body with.
const MEDIA_TYPE: &str = "content-type";

/// The media type this service announces on the documents it DOES write.
const XML: &str = "application/xml";

/// The status an empty-body success whose answer is the modelled 200 carries.
const EMPTY_BODY_OK: u16 =
    service_com_amazonaws_s3control_awss3controlservicev20180820::state::EMPTY_BODY_OK_SUCCESS_STATUS;

/// One answer and the case it came from.
struct Row {
    case: String,
    reply: Reply,
}

fn row(case: impl Into<String>, reply: Reply) -> Row {
    Row {
        case: case.into(),
        reply,
    }
}

/// Every row reports no document, so every row must carry no body and announce
/// no media type for one.
fn assert_describes_no_body(rows: Vec<Row>) {
    assert!(
        !rows.is_empty(),
        "the table must drive at least one call, got none"
    );
    for Row { case, reply } in rows {
        assert!(
            reply.status == NO_CONTENT || reply.status == EMPTY_BODY_OK,
            "case {case:?}: expected an empty-body success, got {} with body {:?}",
            reply.status,
            reply.body
        );
        assert!(
            reply.body.is_empty(),
            "case {case:?}: expected no body at all, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.header(MEDIA_TYPE),
            None,
            "case {case:?}: expected no {MEDIA_TYPE} on an answer that carries no body, got {:?}",
            reply.header(MEDIA_TYPE)
        );
    }
}

/// The URI the account-level public-access block is bound to.
const PUBLIC_ACCESS_BLOCK_URI: &str = "/v20180820/configuration/publicAccessBlock";

#[tokio::test]
async fn a_storage_lens_delete_describes_no_body() {
    let emulator = Emulator::start();
    let mut rows = Vec::new();

    // The rows differ in the configuration document the delete removes and in
    // the id it was put under — and the second delete of each id asks for a
    // state the account is already in.
    for (index, document) in documents().iter().enumerate() {
        let config_id = format!("media-type-{index}");
        let put = put_configuration(&emulator, ACCOUNT, &config_id, document, None).await;
        rows.push(row(format!("PutStorageLensConfiguration, document {index}"), put));
        let delete = emulator
            .call(
                "DELETE",
                &format!("/v20180820/storagelens/{config_id}"),
                ACCOUNT,
                "",
            )
            .await;
        rows.push(row(
            format!("DeleteStorageLensConfiguration, document {index}"),
            delete,
        ));
    }

    assert_describes_no_body(rows);

    // And the delete really removed it: the answer that describes no body
    // reported a removal that happened.
    let gone = emulator
        .call("GET", "/v20180820/storagelens/media-type-0", ACCOUNT, "")
        .await;
    assert_eq!(
        gone.status, 404,
        "expected the deleted configuration to be gone, got {} with body {}",
        gone.status, gone.body
    );
}

#[tokio::test]
async fn every_other_empty_answer_of_this_service_describes_no_body_either() {
    let emulator = Emulator::start();
    let mut rows = Vec::new();

    // The access point surface: a policy put and delete, and the delete of the
    // access point itself.
    let name = "media-type-ap";
    emulator.provision_bucket(name, "reports");
    let created = emulator
        .call(
            "PUT",
            &format!("/v20180820/accesspoint/{name}"),
            ACCOUNT,
            &format!(
                "<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>reports</Bucket>\
                 </CreateAccessPointRequest>"
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setting up: expected CreateAccessPoint to report a document, got {} with body {}",
        created.status, created.body
    );
    rows.push(row(
        "PutAccessPointPolicy",
        emulator
            .call(
                "PUT",
                &format!("/v20180820/accesspoint/{name}/policy"),
                ACCOUNT,
                &format!(
                    "<PutAccessPointPolicyRequest xmlns=\"{XMLNS}\">\
                     <Policy>{{\"Version\":\"2012-10-17\",\"Statement\":[]}}</Policy>\
                     </PutAccessPointPolicyRequest>"
                ),
            )
            .await,
    ));
    rows.push(row(
        "DeleteAccessPointPolicy",
        emulator
            .call(
                "DELETE",
                &format!("/v20180820/accesspoint/{name}/policy"),
                ACCOUNT,
                "",
            )
            .await,
    ));
    rows.push(row(
        "DeleteAccessPoint",
        emulator
            .call(
                "DELETE",
                &format!("/v20180820/accesspoint/{name}"),
                ACCOUNT,
                "",
            )
            .await,
    ));

    // The account-level public-access block: its put answers the modelled 200
    // with an empty body, and its delete a 204 — two statuses, one rule.
    for region in [REGION, OTHER_REGION] {
        rows.push(row(
            format!("PutPublicAccessBlock ({region})"),
            call_in_region(
                &emulator.router,
                region,
                "PUT",
                PUBLIC_ACCESS_BLOCK_URI,
                ACCOUNT,
                &format!(
                    "<PublicAccessBlockConfiguration xmlns=\"{XMLNS}\">\
                     <BlockPublicAcls>true</BlockPublicAcls></PublicAccessBlockConfiguration>"
                ),
            )
            .await,
        ));
        rows.push(row(
            format!("DeletePublicAccessBlock ({region})"),
            call_in_region(
                &emulator.router,
                region,
                "DELETE",
                PUBLIC_ACCESS_BLOCK_URI,
                ACCOUNT,
                "",
            )
            .await,
        ));
    }

    // The Access Grants surface: the deletes of a grant and of the location it
    // was made on.
    let instance = create_instance(&emulator, ACCOUNT, REGION).await;
    assert_eq!(
        instance.status, 200,
        "setting up: expected CreateAccessGrantsInstance to report a document, got {} with \
         body {}",
        instance.status, instance.body
    );
    let location = create_location(&emulator, ACCOUNT, REGION, "s3://reports-bucket/").await;
    let location_id = location
        .text("AccessGrantsLocationId")
        .unwrap_or_default();
    let grant = create_grant(
        &emulator,
        ACCOUNT,
        REGION,
        &location_id,
        Some("team-a/*"),
        PERMISSION_READ,
    )
    .await;
    let grant_id = grant.text("AccessGrantId").unwrap_or_default();
    rows.push(row(
        "DeleteAccessGrant",
        delete_grant(&emulator, ACCOUNT, REGION, &grant_id).await,
    ));
    rows.push(row(
        "DeleteAccessGrantsLocation",
        delete_location(&emulator, ACCOUNT, REGION, &location_id).await,
    ));

    assert_describes_no_body(rows);
}

#[tokio::test]
async fn an_answer_that_carries_a_document_still_describes_it() {
    let emulator = Emulator::start();
    let name = "media-type-reader";
    emulator.provision_bucket(name, "reports");
    let created = emulator
        .call(
            "PUT",
            &format!("/v20180820/accesspoint/{name}"),
            ACCOUNT,
            &format!(
                "<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>reports</Bucket>\
                 </CreateAccessPointRequest>"
            ),
        )
        .await;

    // The contrast class: a create, a read, a listing and a failure all carry a
    // document, so each announces the media type its renderer wrote it in.
    let rows = vec![
        row("CreateAccessPoint", created),
        row(
            "GetAccessPoint",
            emulator
                .call(
                    "GET",
                    &format!("/v20180820/accesspoint/{name}"),
                    ACCOUNT,
                    "",
                )
                .await,
        ),
        row(
            "ListAccessPoints",
            emulator.call("GET", "/v20180820/accesspoint", ACCOUNT, "").await,
        ),
        row(
            "GetAccessPoint, an access point no account holds",
            emulator
                .call("GET", "/v20180820/accesspoint/absent-ap", ACCOUNT, "")
                .await,
        ),
        row(
            "DeleteStorageLensConfiguration, a configuration id the wire cannot carry",
            emulator
                .call("DELETE", "/v20180820/storagelens/not%2Fan%2Fid", ACCOUNT, "")
                .await,
        ),
    ];

    for Row { case, reply } in rows {
        assert!(
            !reply.body.trim().is_empty(),
            "case {case:?}: expected a document in the body, got {} with {:?}",
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.header(MEDIA_TYPE).as_deref(),
            Some(XML),
            "case {case:?}: expected an answer that carries a document to announce {XML}, \
             got {:?}",
            reply.header(MEDIA_TYPE)
        );
    }
}
