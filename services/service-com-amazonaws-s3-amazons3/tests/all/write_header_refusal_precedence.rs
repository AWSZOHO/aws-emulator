// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH header an object write is refused for when it carries SEVERAL
//! that S3 would each refuse on its own.
//!
//! Every assertion drives a real HTTP request through the router (the harness is the one
//! [`super::bucket_lifecycle`] and [`super::object_and_tagging_roundtrip`] already own), so
//! what is pinned is the wire behaviour — status, error code, the error document's sentence
//! and what the bucket holds afterwards — rather than any handler's internals.
//!
//! The rule under test, asserted over a SET of requests rather than one: a write carrying two
//! headers S3 would each refuse earns exactly ONE refusal, and which of them it names is a
//! fixed property of the operation rather than of the request — the ARGUMENTS the request
//! states are judged in one order,
//!
//! 1. the website redirect location, then
//! 2. the copy directives, then
//! 3. the storage class, then
//! 4. the VALUES the checksum headers carry (the algorithm, the type, the compatibility of the
//!    two, and the shape of a declared digest), then
//! 5. the tag set, then
//! 6. the canned ACL, then
//! 7. the encryption, then
//! 8. the checksum type that arrives with NO algorithm beside it, then
//! 9. the Object Lock,
//!
//! and only after ALL of them what the write says about its PAYLOAD (the comparison of a
//! declared digest against the bytes received) and about the state it writes into (the
//! preconditions it carries). The same order on every write that states those arguments, so a
//! client repairing one header at a time is told about the header S3 would name — except that
//! the multipart INITIATION judges the ENCRYPTION before its tag set, which is what the
//! recorded initiation carrying the two answers for.
//!
//! A COPY states its tag set only in conjunction with the directive that says the destination
//! takes it ("this value must be used in conjunction with the x-amz-tagging-directive",
//! `CopyObjectRequest$Tagging`), so every copy row that states a tag set sends
//! `x-amz-tagging-directive: REPLACE` beside it; a copy whose directive leaves the SOURCE's
//! tag set in place states none, and its header is not judged at all.
//!
//! The rows differ along what the rule generalises over: WHICH PAIR of arguments the request
//! gets wrong (every adjacent pair of the order, plus a pair spanning it), the OPERATION (and
//! so the method, the address and the payload), and — for one pair — the ORDER the two
//! headers appear in the request, which the rule says nothing depends on.
//!
//! Each argument is also driven ALONE, so a row where the earlier one answers is shown to be
//! about the ORDER rather than about the later check having gone missing.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};
use super::post_object_form_upload::{
    authentication_fields, form_document, form_media_type, permissive_policy_over,
};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "write-header-precedence-bucket";

/// The object a copy row reads from.
const SOURCE_KEY: &str = "source/original.txt";

/// The bytes every write in this suite carries, and the source object holds.
const BODY: &[u8] = b"the bytes a refused write would have stored";

/// One argument a request can get wrong: the case name, the headers that state it, and the
/// refusal it earns ALONE.
#[derive(Clone, Copy)]
struct Argument {
    /// What the row calls this argument.
    name: &'static str,
    /// The headers that state it, as the request sends them.
    headers: &'static [(&'static str, &'static str)],
    /// The `<Code>` S3 refuses it with.
    code: &'static str,
    /// The `<Message>` beside that code.
    message: &'static str,
    /// The status it is rendered with.
    status: u16,
}

/// The sentence S3 states the `x-amz-tagging` grammar in — fixed text naming the header and
/// the whole requirement.
const TAGGING_MESSAGE: &str = "The header 'x-amz-tagging' shall be encoded as UTF-8 then \
                               URLEncoded URL query parameters without tag name duplicates.";

/// The sentence S3 refuses a website redirect location that addresses nothing with.
const REDIRECT_MESSAGE: &str =
    "The website redirect location must have a prefix of 'http://' or 'https://' or '/'.";

/// The sentence S3 refuses a storage class outside the published set with.
const STORAGE_CLASS_MESSAGE: &str = "The storage class you specified is not valid";

/// The sentence S3 refuses an encryption method it does not implement with.
const ENCRYPTION_MESSAGE: &str = "The encryption method specified is not supported";

/// The sentence S3 refuses a legal-hold status outside the two the model publishes with
/// (`smithy_query(query="shape",shape="ObjectLockLegalHoldStatus")` reports `[ON, OFF]`).
const LEGAL_HOLD_MESSAGE: &str = "Legal Hold must be either of 'ON' or 'OFF'";

/// The sentence S3 refuses a `Content-MD5` that IS a digest but not the payload's with.
const CONTENT_MD5_MISMATCH_MESSAGE: &str =
    "The Content-MD5 you specified did not match what we received.";

/// The sentence S3 refuses a declared checksum that cannot be a digest at all with — the
/// header it arrived on is the only variable part.
const INVALID_SHA1_MESSAGE: &str = "Value for x-amz-checksum-sha1 header is invalid.";

/// The sentence S3 refuses a `ChecksumType` the named algorithm cannot produce with.
const INCOMPATIBLE_CHECKSUM_PAIR_MESSAGE: &str =
    "The FULL_OBJECT checksum type cannot be used with the sha256 checksum algorithm.";

/// The sentence S3 refuses a checksum type that arrives with no algorithm beside it with:
/// fixed text naming the header it needs.
const CHECKSUM_TYPE_WITHOUT_ALGORITHM_MESSAGE: &str =
    "The x-amz-checksum-type header can only be used with the x-amz-checksum-algorithm header.";

/// The sentence S3 refuses a copy source precondition that did not hold with.
const PRECONDITION_MESSAGE: &str = "At least one of the pre-conditions you specified did not hold";

/// The Base64 MD5 of the EMPTY payload (RFC 1321 of no bytes), which no non-empty body has —
/// so it is a well-formed digest of other bytes than [`BODY`] whichever row sends it.
const MD5_OF_NO_BYTES: &str = "1B2M2Y8AsgTpgAmY7PhCfg==";

/// The website redirect location argument: a scheme no redirect can be built from.
const REDIRECT: Argument = Argument {
    name: "a website redirect location that addresses nothing",
    headers: &[("x-amz-website-redirect-location", "ftp://example.com/moved")],
    code: "InvalidRedirectLocation",
    message: REDIRECT_MESSAGE,
    status: 400,
};

/// The storage class argument: a value the `StorageClass` member does not publish.
const STORAGE_CLASS: Argument = Argument {
    name: "a storage class outside the published set",
    headers: &[("x-amz-storage-class", "NOT_A_CLASS")],
    code: "InvalidStorageClass",
    message: STORAGE_CLASS_MESSAGE,
    status: 400,
};

/// The checksum-algorithm argument of the copy and the initiation: an algorithm S3 has no
/// implementation of.
const CHECKSUM_ALGORITHM: Argument = Argument {
    name: "a checksum algorithm S3 does not implement",
    headers: &[("x-amz-checksum-algorithm", "SHA3-256")],
    code: "InvalidRequest",
    message: "",
    status: 400,
};

/// The checksum-type argument of the initiation: a type the algorithm beside it cannot
/// produce.
const CHECKSUM_TYPE: Argument = Argument {
    name: "a checksum type the algorithm cannot produce",
    headers: &[
        ("x-amz-checksum-algorithm", "SHA256"),
        ("x-amz-checksum-type", "FULL_OBJECT"),
    ],
    code: "InvalidRequest",
    message: INCOMPATIBLE_CHECKSUM_PAIR_MESSAGE,
    status: 400,
};

/// The checksum-type argument of the initiation that names NO algorithm beside it: a type
/// stating the composition of a checksum nothing would compute.
const CHECKSUM_TYPE_WITHOUT_ALGORITHM: Argument = Argument {
    name: "a checksum type with no algorithm beside it",
    headers: &[("x-amz-checksum-type", "FULL_OBJECT")],
    code: "InvalidRequest",
    message: CHECKSUM_TYPE_WITHOUT_ALGORITHM_MESSAGE,
    status: 400,
};

/// The declared-digest argument: a value that is not Base64 of a SHA1 digest at all.
const CHECKSUM_SHAPE: Argument = Argument {
    name: "a declared checksum that is no digest at all",
    headers: &[("x-amz-checksum-sha1", "not-a-digest")],
    code: "InvalidRequest",
    message: INVALID_SHA1_MESSAGE,
    status: 400,
};

/// The tag-set argument: a header naming one tag twice.
const TAGGING: Argument = Argument {
    name: "a tagging header naming one tag twice",
    headers: &[("x-amz-tagging", "dup=1&dup=2")],
    code: "InvalidArgument",
    message: TAGGING_MESSAGE,
    status: 400,
};

/// The canned-ACL argument: a value the `ACL` member does not publish. The sentence S3 states
/// for it is EMPTY — the `<ArgumentName>` / `<ArgumentValue>` pair is the whole of what it
/// says — so only the code is asserted for this one.
const CANNED_ACL: Argument = Argument {
    name: "a canned ACL outside the published set",
    headers: &[("x-amz-acl", "everyone-read")],
    code: "InvalidArgument",
    message: "",
    status: 400,
};

/// The encryption argument: a method S3 does not implement.
const ENCRYPTION: Argument = Argument {
    name: "an encryption method S3 does not implement",
    headers: &[("x-amz-server-side-encryption", "AES512")],
    code: "InvalidArgument",
    message: ENCRYPTION_MESSAGE,
    status: 400,
};

/// The Object Lock argument: a legal-hold status outside the two published values.
const LEGAL_HOLD: Argument = Argument {
    name: "a legal hold outside the published set",
    headers: &[("x-amz-object-lock-legal-hold", "MAYBE")],
    code: "InvalidArgument",
    message: LEGAL_HOLD_MESSAGE,
    status: 400,
};

/// What the request says about its PAYLOAD: a well-formed digest of other bytes.
const CONTENT_MD5_MISMATCH: Argument = Argument {
    name: "a Content-MD5 that is the digest of other bytes",
    headers: &[("content-md5", MD5_OF_NO_BYTES)],
    code: "BadDigest",
    message: CONTENT_MD5_MISMATCH_MESSAGE,
    status: 400,
};

/// What it says about the STATE it writes into: a copy-source condition that cannot hold.
const FAILING_PRECONDITION: Argument = Argument {
    name: "a copy source condition that does not hold",
    headers: &[(
        "x-amz-copy-source-if-match",
        "\"00000000000000000000000000000000\"",
    )],
    code: "PreconditionFailed",
    message: PRECONDITION_MESSAGE,
    status: 412,
};

/// One row of the precedence table: the case, the operation, the two arguments the request
/// states, and which of them S3 names.
struct Pair {
    /// What the row calls this pair.
    case: &'static str,
    /// The operation the pair is sent on.
    call: Call,
    /// The argument stated first in the request.
    first: Argument,
    /// The argument stated second.
    second: Argument,
    /// The one of the two S3 answers for.
    answered: Argument,
}

/// Which operation a row drives, each sent the way the model binds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Call {
    /// `PUT /{bucket}/{key}`.
    PutObject,
    /// `PUT /{bucket}/{key}` with `x-amz-copy-source`.
    CopyObject,
    /// `POST /{bucket}/{key}?uploads`.
    CreateMultipartUpload,
    /// `PUT /{bucket}/{key}?partNumber=1&uploadId=…`.
    UploadPart,
}

impl Call {
    /// The key this call addresses, one per operation so a stored object of one row cannot be
    /// read for another.
    fn key(self) -> &'static str {
        match self {
            Self::PutObject => "written/target.txt",
            Self::CopyObject => "copied/target.txt",
            Self::CreateMultipartUpload => "initiated/target.txt",
            Self::UploadPart => "parted/target.txt",
        }
    }
}

/// Send `pair` as one request: the two arguments' headers in the order the row states them.
async fn send_pair(router: &MultiServiceRouter, pair: &Pair, upload_id: &str) -> Answer {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    headers.extend_from_slice(pair.first.headers);
    headers.extend_from_slice(pair.second.headers);
    send_call(router, pair.call, &headers, upload_id).await
}

/// Send one `call` against [`BUCKET`] carrying `headers`.
async fn send_call(
    router: &MultiServiceRouter,
    call: Call,
    headers: &[(&str, &str)],
    upload_id: &str,
) -> Answer {
    let key = call.key();
    let source = format!("{BUCKET}/{SOURCE_KEY}");
    let mut all: Vec<(&str, &str)> = headers.to_vec();
    let (method, uri) = match call {
        Call::PutObject => ("PUT", format!("/{BUCKET}/{key}")),
        Call::CopyObject => {
            all.push(("x-amz-copy-source", &source));
            // A copy states a tag set only in conjunction with the directive that says the
            // destination takes it (`CopyObjectRequest$Tagging`), so a row stating one says so.
            if headers.iter().any(|(header, _)| *header == "x-amz-tagging") {
                all.push(("x-amz-tagging-directive", "REPLACE"));
            }
            ("PUT", format!("/{BUCKET}/{key}?x-id=CopyObject"))
        }
        Call::CreateMultipartUpload => ("POST", format!("/{BUCKET}/{key}?uploads")),
        Call::UploadPart => (
            "PUT",
            format!("/{BUCKET}/{key}?partNumber=1&uploadId={upload_id}"),
        ),
    };
    let body: &[u8] = match call {
        Call::CopyObject | Call::CreateMultipartUpload => b"",
        Call::PutObject | Call::UploadPart => BODY,
    };
    send_bytes(router, method, &uri, &all, body).await
}

/// Assert that `answered` is what `case` earned.
fn assert_answered(case: &str, answer: &Answer, expected: &Argument) {
    let body = text(answer);
    assert_eq!(
        answer.status, expected.status,
        "case {case:?}: expected HTTP {} for {:?}, got {} with body {body:?}",
        expected.status, expected.name, answer.status
    );
    assert_eq!(
        answer.error_code(),
        expected.code,
        "case {case:?}: expected the code {:?} for {:?}, got {:?} in body {body:?}",
        expected.code,
        expected.name,
        answer.error_code()
    );
    if !expected.message.is_empty() {
        assert_eq!(
            answer.error_message(),
            expected.message,
            "case {case:?}: expected the sentence {:?} for {:?}, got {:?}",
            expected.message,
            expected.name,
            answer.error_message()
        );
    }
}

/// The bucket, the copy source and one multipart upload every row of this suite needs; the
/// upload id a part row addresses comes back.
async fn staged(router: &MultiServiceRouter) -> String {
    bucket(router, BUCKET).await;
    let stored = send_bytes(router, "PUT", &format!("/{BUCKET}/{SOURCE_KEY}"), &[], BODY).await;
    assert_eq!(
        stored.status,
        200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );
    let initiated = send_bytes(
        router,
        "POST",
        &format!("/{BUCKET}/{}?uploads", Call::UploadPart.key()),
        &[],
        b"",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "the upload a part row addresses must be initiated first, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    initiated
        .element("UploadId")
        .expect("the initiation must report an upload id")
}

/// Every adjacent pair of the order, and a pair spanning it, over the operations that state
/// both of its arguments.
fn pairs() -> Vec<Pair> {
    vec![
        Pair {
            case: "the redirect before the storage class",
            call: Call::PutObject,
            first: STORAGE_CLASS,
            second: REDIRECT,
            answered: REDIRECT,
        },
        Pair {
            case: "the redirect before the encryption, on a copy",
            call: Call::CopyObject,
            first: ENCRYPTION,
            second: REDIRECT,
            answered: REDIRECT,
        },
        Pair {
            case: "the storage class before the checksum algorithm, on an initiation",
            call: Call::CreateMultipartUpload,
            first: CHECKSUM_ALGORITHM,
            second: STORAGE_CLASS,
            answered: STORAGE_CLASS,
        },
        Pair {
            case: "the storage class before the encryption, on a copy",
            call: Call::CopyObject,
            first: ENCRYPTION,
            second: STORAGE_CLASS,
            answered: STORAGE_CLASS,
        },
        Pair {
            case: "the checksum type before the tag set, on an initiation",
            call: Call::CreateMultipartUpload,
            first: TAGGING,
            second: CHECKSUM_TYPE,
            answered: CHECKSUM_TYPE,
        },
        Pair {
            case: "the encryption before the checksum type that names no algorithm, on an \
                   initiation",
            call: Call::CreateMultipartUpload,
            first: CHECKSUM_TYPE_WITHOUT_ALGORITHM,
            second: ENCRYPTION,
            answered: ENCRYPTION,
        },
        Pair {
            case: "the tag set before the checksum type that names no algorithm, on an \
                   initiation",
            call: Call::CreateMultipartUpload,
            first: CHECKSUM_TYPE_WITHOUT_ALGORITHM,
            second: TAGGING,
            answered: TAGGING,
        },
        Pair {
            // The one place an initiation's order differs from the writes above: the
            // encryption is judged before the tag set, which is what the recorded initiation
            // carrying both an unsupported method and a tag-set header answers for.
            case: "the encryption before the tag set, on an initiation",
            call: Call::CreateMultipartUpload,
            first: TAGGING,
            second: ENCRYPTION,
            answered: ENCRYPTION,
        },
        Pair {
            case: "the declared digest's shape before the tag set",
            call: Call::PutObject,
            first: TAGGING,
            second: CHECKSUM_SHAPE,
            answered: CHECKSUM_SHAPE,
        },
        Pair {
            case: "the tag set before the canned ACL",
            call: Call::PutObject,
            first: CANNED_ACL,
            second: TAGGING,
            answered: TAGGING,
        },
        Pair {
            case: "the canned ACL before the encryption",
            call: Call::PutObject,
            first: ENCRYPTION,
            second: CANNED_ACL,
            answered: CANNED_ACL,
        },
        Pair {
            case: "the encryption before the Object Lock",
            call: Call::PutObject,
            first: LEGAL_HOLD,
            second: ENCRYPTION,
            answered: ENCRYPTION,
        },
        Pair {
            case: "the tag set before the Object Lock, on a copy",
            call: Call::CopyObject,
            first: LEGAL_HOLD,
            second: TAGGING,
            answered: TAGGING,
        },
        Pair {
            case: "every argument before what the request says about its payload",
            call: Call::PutObject,
            first: CONTENT_MD5_MISMATCH,
            second: TAGGING,
            answered: TAGGING,
        },
        Pair {
            case: "the declared digest's shape before the payload comparison",
            call: Call::PutObject,
            first: CONTENT_MD5_MISMATCH,
            second: CHECKSUM_SHAPE,
            answered: CHECKSUM_SHAPE,
        },
        Pair {
            case: "the declared digest's shape before the payload comparison, on a part",
            call: Call::UploadPart,
            first: CONTENT_MD5_MISMATCH,
            second: CHECKSUM_SHAPE,
            answered: CHECKSUM_SHAPE,
        },
        Pair {
            case: "every argument before the precondition the copy carries",
            call: Call::CopyObject,
            first: FAILING_PRECONDITION,
            second: TAGGING,
            answered: TAGGING,
        },
        Pair {
            case: "the redirect before the precondition the copy carries",
            call: Call::CopyObject,
            first: FAILING_PRECONDITION,
            second: REDIRECT,
            answered: REDIRECT,
        },
    ]
}

/// RULE: a write carrying two arguments S3 would each refuse is refused for the EARLIER one in
/// the order, whichever operation states them.
#[tokio::test]
async fn a_write_carrying_two_refused_arguments_is_refused_for_the_earlier_one() {
    let router = router();
    let upload_id = staged(&router).await;

    for pair in pairs() {
        let answered = send_pair(&router, &pair, &upload_id).await;
        assert_answered(pair.case, &answered, &pair.answered);
    }

    // And nothing any refused row asked for is there afterwards.
    for call in [Call::PutObject, Call::CopyObject] {
        let read = send_bytes(
            &router,
            "HEAD",
            &format!("/{BUCKET}/{}", call.key()),
            &[],
            b"",
        )
        .await;
        assert_eq!(
            read.status, 404,
            "case {call:?}: a refused write must store nothing, got {} for the read",
            read.status
        );
    }
}

/// RULE (the other side of it): WHICH of the two the request states first says nothing — the
/// order is the operation's, not the request's.
#[tokio::test]
async fn the_order_the_two_headers_are_sent_in_decides_nothing() {
    let router = router();
    let upload_id = staged(&router).await;

    for pair in pairs() {
        let case = format!("{} (the two headers swapped)", pair.case);
        let swapped = Pair {
            case: pair.case,
            call: pair.call,
            first: pair.second,
            second: pair.first,
            answered: pair.answered,
        };
        let answered = send_pair(&router, &swapped, &upload_id).await;
        assert_answered(&case, &answered, &swapped.answered);
    }
}

/// RULE (the half that arrives by no header at all): the browser-form upload performs the
/// same write, filling these members from form FIELDS, so an argument it states is judged just
/// as the header-borne one is — here the ENCRYPTION, which a form naming a method S3 does not
/// implement is refused for, with nothing stored.
#[tokio::test]
async fn a_form_upload_stating_an_unsupported_encryption_method_is_refused() {
    let router = router();
    bucket(&router, BUCKET).await;

    let key = "posted/target.txt";
    let media_type = form_media_type();
    // The presentation that authenticates one form upload, which is what S3 serves it on.
    let authentication = authentication_fields(&permissive_policy_over(&[
        "key",
        "x-amz-server-side-encryption",
    ]));
    let mut fields: Vec<(&str, &str)> = vec![("key", key), ("x-amz-server-side-encryption", "AES512")];
    fields.extend(
        authentication
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    let answered = send_bytes(
        &router,
        "POST",
        &format!("/{BUCKET}/"),
        &[("content-type", media_type.as_str())],
        &form_document(&fields, Some(("quarterly.csv", BODY, None))),
    )
    .await;
    assert_answered(
        "a form stating an encryption method S3 does not implement",
        &answered,
        &ENCRYPTION,
    );

    let read = send_bytes(&router, "HEAD", &format!("/{BUCKET}/{key}"), &[], b"").await;
    assert_eq!(
        read.status, 404,
        "case \"a refused form upload\": nothing is stored, got {} for the read",
        read.status
    );
}

/// RULE (the control): each argument ALONE earns its own refusal, so a pair row above is about
/// the ORDER rather than about the later check having gone missing.
#[tokio::test]
async fn each_argument_alone_earns_its_own_refusal() {
    let router = router();
    let upload_id = staged(&router).await;

    // (the operation, the arguments it states)
    let rows: [(Call, &[Argument]); 4] = [
        (
            Call::PutObject,
            &[
                REDIRECT,
                STORAGE_CLASS,
                CHECKSUM_SHAPE,
                TAGGING,
                CANNED_ACL,
                ENCRYPTION,
                LEGAL_HOLD,
                CONTENT_MD5_MISMATCH,
            ],
        ),
        (
            Call::CopyObject,
            &[
                REDIRECT,
                STORAGE_CLASS,
                CHECKSUM_ALGORITHM,
                TAGGING,
                CANNED_ACL,
                ENCRYPTION,
                LEGAL_HOLD,
                FAILING_PRECONDITION,
            ],
        ),
        (
            Call::CreateMultipartUpload,
            &[
                REDIRECT,
                STORAGE_CLASS,
                CHECKSUM_ALGORITHM,
                CHECKSUM_TYPE,
                CHECKSUM_TYPE_WITHOUT_ALGORITHM,
                TAGGING,
                CANNED_ACL,
                ENCRYPTION,
                LEGAL_HOLD,
            ],
        ),
        (Call::UploadPart, &[CHECKSUM_SHAPE, CONTENT_MD5_MISMATCH]),
    ];

    for (call, arguments) in rows {
        for argument in arguments {
            // A copy's tag set is stated by the header together with the REPLACE directive
            // [`send_call`] adds for it.
            let headers: Vec<(&str, &str)> = argument.headers.to_vec();
            let case = format!("{call:?} stating {:?} alone", argument.name);
            let answered = send_call(&router, call, &headers, &upload_id).await;
            assert_answered(&case, &answered, argument);
        }
    }
}
