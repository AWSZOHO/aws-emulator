// SPDX-License-Identifier: CC0-1.0

//! This service as the OBJECT STORE a guest's own program reaches
//! ([`::service_common::guest_object_store`]).
//!
//! A program inside a machine moves objects — an instance's user data writing what it found out
//! about itself, a container's entry point shipping what it produced — and the component that
//! performs such a program is the one that owns the machine, not this one. It cannot reach this
//! crate (an object store is reached by services that this service's own hops already reach, so a
//! crate dependency the other way would be a cycle), and the program is performed when the CLOCK
//! brings the machine up, with no request of its own to call this service through.
//!
//! So this service records ITSELF in the engine's register of object stores — planted by every
//! call that reaches this service's own store ([`record_as_the_guest_object_store`], called from
//! [`service_state`]), since there is no request of this service to hang the record on and a
//! guest can only write into a bucket some call of this service created. The call a guest's
//! program makes is then performed here, over this store: the same writer `PutObject` records an
//! object through
//! ([`ComAmazonawsS3Amazons3State::put_object`]), under the same whole-store budgets, with the
//! bucket's own default encryption ([`written_object_encryption`]) — and the same reader a
//! `GetObject` answers from. Nothing is minted here and no second copy of an object is kept, so
//! the object a boot program wrote is the object a client's own `GetObject` reads.
//!
//! What this does NOT do is decide WHO may make the call: the register carries no credential, and
//! the component performing the program weighs the permissions in force on the identity it runs
//! under before it asks. What it DOES answer is the refusal this service words for a call it
//! would not perform — a bucket it does not hold, a key it holds nothing at, one of its own
//! ceilings — so the program reports this service's own code and sentence rather than one
//! invented where the program ran.

use super::*;

/// The name this service is recorded under, and nothing else: the register keys one entry per
/// owner, so mounting this service twice records one store rather than two.
const OWNER: &str = "com.amazonaws.s3";

/// Record this service as the object store a guest's own program reaches on `engine`.
///
/// Planted by every call that reaches this service's own store
/// ([`service_state`]), for the reason the module docs give: the program is performed when the
/// clock brings a machine up, so there is no request of this service to hang the record on, and
/// a guest can only write into a bucket some call of this service created. Planted ONCE per
/// engine — the record answers for the one bucket map of that engine, so a later call has
/// nothing to add.
///
/// An engine that vends no such register — one this emulator did not build — records nothing,
/// and a guest's program on it then reaches no object store at all rather than one that answers
/// out of nowhere.
pub fn record_as_the_guest_object_store<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = ::service_common::guest_object_store::GuestObjectStores::of(engine) else {
        return;
    };
    if register.is_registered() {
        return;
    }
    // The store handle is taken straight off the shared engine rather than through
    // [`service_state`], which is what calls this: the accessor would call it again.
    let Some(shared) = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()
    else {
        return;
    };
    register.registering(::std::sync::Arc::new(GuestObjectCalls {
        state: shared.state::<ComAmazonawsS3Amazons3State>(),
    }));
}

/// This service's own store, as the register calls it.
struct GuestObjectCalls {
    /// The bucket map of this same engine: the store every operation of this service reads and
    /// writes, so a guest's program and a client's own call cannot see two different objects.
    state: ::engine::ServiceState<ComAmazonawsS3Amazons3State>,
}

/// Names the owner it answers for and nothing of the store's contents, so no object and no
/// policy document can reach a log through a debug form of this type.
impl ::std::fmt::Debug for GuestObjectCalls {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("GuestObjectCalls")
            .field("owner", &OWNER)
            .finish_non_exhaustive()
    }
}

impl ::service_common::guest_object_store::GuestObjectStore for GuestObjectCalls {
    fn put(
        &self,
        address: &::service_common::aws_s3_cli::ObjectAddress,
        contents: &[u8],
        content_type: Option<&str>,
        preconditions: &::service_common::aws_s3_cli::WritePreconditions,
    ) -> Result<
        ::service_common::guest_object_store::HeldObject,
        ::service_common::guest_object_store::ObjectCallRefused,
    > {
        let mut store = self.state.lock();
        // What the caller made the write CONDITIONAL on, judged against what the key holds NOW
        // and through the one rule every conditional write of this service is judged by
        // ([`crate::state::unmet_write_precondition`]) — so a program that claims a key is
        // answered exactly as it is through this service's own front door, and a refused write
        // stores nothing. A value the member does not accept is the refusal this service answers
        // for functionality a header asked for and the operation does not implement
        // ([`crate::state::if_none_match_is_unsupported`]).
        if crate::state::if_none_match_is_unsupported(preconditions.if_none_match.as_deref()) {
            return Err(::service_common::guest_object_store::ObjectCallRefused::new(
                crate::state::NOT_IMPLEMENTED_CODE,
                crate::state::NOT_IMPLEMENTED_HEADER_MESSAGE,
            ));
        }
        let held_etag = store
            .bucket(&address.bucket)
            .and_then(|bucket| bucket.object(&address.key))
            .map(|object| object.etag.clone());
        if let Some(unmet) = crate::state::unmet_write_precondition(
            held_etag.as_deref(),
            preconditions.if_match.as_deref(),
            preconditions.if_none_match.as_deref(),
        ) {
            return Err(match unmet {
                crate::state::UnmetWriteCondition::NoSuchKey => no_such_key(),
                crate::state::UnmetWriteCondition::Condition(_) => {
                    ::service_common::guest_object_store::ObjectCallRefused::new(
                        crate::state::PRECONDITION_FAILED_CODE,
                        crate::state::PRECONDITION_FAILED_MESSAGE,
                    )
                }
            });
        }
        // Every object of a bucket carries that bucket's own default encryption, whoever wrote
        // it, which is what the one reading of that rule settles.
        let encryption = written_object_encryption(&store, &address.bucket, None);
        let mut object = Object::stored(contents.to_vec(), content_type.map(str::to_string));
        object.encryption = encryption;
        let held = ::service_common::guest_object_store::HeldObject {
            length: object.body.len(),
            content_type: object.content_type.clone(),
            etag: object.etag.clone(),
            // A write answers about the object it stored, which no part number scoped.
            parts_count: None,
        };
        match store.put_object(&address.bucket, &address.key, object) {
            Some(ObjectWrite::Created | ObjectWrite::Replaced) => Ok(held),
            // One of this store's own ceilings refused the write, so no object was recorded: the
            // caller is told the condition this service answers such a write with rather than an
            // entity tag for bytes nothing holds.
            Some(_) => Err(::service_common::guest_object_store::ObjectCallRefused::new(
                SERVICE_UNAVAILABLE_CODE,
                SERVICE_UNAVAILABLE_MESSAGE,
            )),
            None => Err(no_such_bucket(&address.bucket)),
        }
    }

    fn get(
        &self,
        address: &::service_common::aws_s3_cli::ObjectAddress,
        part_number: Option<i32>,
    ) -> Result<
        ::service_common::guest_object_store::ReadObject,
        ::service_common::guest_object_store::ObjectCallRefused,
    > {
        let store = self.state.lock();
        let bucket = store
            .bucket(&address.bucket)
            .ok_or_else(|| no_such_bucket(&address.bucket))?;
        let object = bucket.object(&address.key).ok_or_else(no_such_key)?;
        // The one part the read is scoped to, resolved before any byte is read: a number that
        // addresses no part of ANY object and one the object simply has no part under are the
        // two distinct refusals this service's own front door answers ([`part_scoped_refusal`]).
        let span = match part_number {
            Some(part_number) => Some(
                object
                    .part_span_at(part_number)
                    .ok_or_else(|| part_scoped_refusal(part_number))?,
            ),
            None => None,
        };
        // The read hands the object's bytes to the caller's own program as one buffer, so an
        // object larger than this process holds as one ([`StoredBytes::read_whole`]) is refused
        // with the condition this service states for a request it cannot handle, rather than
        // attempted.
        let Some(contents) = object.body.read_whole() else {
            return Err(::service_common::guest_object_store::ObjectCallRefused::new(
                SERVICE_UNAVAILABLE_CODE,
                SERVICE_UNAVAILABLE_MESSAGE,
            ));
        };
        // A part-scoped read carries that part's bytes alone — it "effectively performs a
        // 'ranged' GET request for the part specified" — and reports their count as the length.
        let contents = match span {
            Some(span) => span.slice(&contents),
            None => contents,
        };
        Ok(::service_common::guest_object_store::ReadObject {
            held: ::service_common::guest_object_store::HeldObject {
                length: contents.len(),
                content_type: object.content_type.clone(),
                etag: object.etag.clone(),
                parts_count: part_number.and(object.parts_count()),
            },
            contents,
        })
    }

    fn head(
        &self,
        address: &::service_common::aws_s3_cli::ObjectAddress,
        part_number: Option<i32>,
    ) -> Result<
        ::service_common::guest_object_store::HeldObject,
        ::service_common::guest_object_store::ObjectCallRefused,
    > {
        let store = self.state.lock();
        let bucket = store
            .bucket(&address.bucket)
            .ok_or_else(|| no_such_bucket(&address.bucket))?;
        let object = bucket.object(&address.key).ok_or_else(no_such_key)?;
        // The length a part-scoped question answers is that PART's own, since "Content-Length is
        // the length of the body actually being returned"; a question about the whole object
        // answers the whole object's.
        let length = match part_number {
            Some(part_number) => object
                .part_span_at(part_number)
                .ok_or_else(|| part_scoped_refusal(part_number))?
                .len(),
            None => object.body.len(),
        };
        Ok(::service_common::guest_object_store::HeldObject {
            length,
            content_type: object.content_type.clone(),
            etag: object.etag.clone(),
            // "This value is only returned if you specify `partNumber` in your request and the
            // object was uploaded as a multipart upload" — both conditions, or no count.
            parts_count: part_number.and(object.parts_count()),
        })
    }

    fn delete(
        &self,
        address: &::service_common::aws_s3_cli::ObjectAddress,
    ) -> Result<(), ::service_common::guest_object_store::ObjectCallRefused> {
        let mut store = self.state.lock();
        match store.remove_object(&address.bucket, &address.key) {
            // A delete marker this store had no room for is a delete that did not happen.
            Some(ObjectDeletion::TotalVersionCountReached) => {
                Err(::service_common::guest_object_store::ObjectCallRefused::new(
                    SERVICE_UNAVAILABLE_CODE,
                    SERVICE_UNAVAILABLE_MESSAGE,
                ))
            }
            // "If there isn't a null version, Amazon S3 does not remove anything" — a delete of a
            // key the bucket holds nothing at still succeeds.
            Some(_) => Ok(()),
            None => Err(no_such_bucket(&address.bucket)),
        }
    }

    fn bucket_policy(&self, bucket: &str) -> Option<String> {
        self.state.lock().bucket(bucket)?.policy.clone()
    }
}

/// The refusal this service answers a call naming a bucket it does not hold, in that surface's
/// own words ([`no_such_bucket_message`]).
fn no_such_bucket(bucket: &str) -> ::service_common::guest_object_store::ObjectCallRefused {
    ::service_common::guest_object_store::ObjectCallRefused::new(
        NO_SUCH_BUCKET_CODE,
        no_such_bucket_message(bucket),
    )
}

/// The refusal it answers a read of a key the bucket holds no current object at.
fn no_such_key() -> ::service_common::guest_object_store::ObjectCallRefused {
    ::service_common::guest_object_store::ObjectCallRefused::new(
        NO_SUCH_KEY_CODE,
        NO_SUCH_KEY_MESSAGE,
    )
}

/// The refusal it answers a part-scoped read whose `partNumber` names no part of the object —
/// the same two classes, codes and sentences this service's own front door answers such a read
/// with.
///
/// A number OUTSIDE the published range addresses no part of ANY object, which is a bad argument
/// ([`crate::scaffolded::Scaffolded::invalid_part_number_argument`]: `InvalidArgument` carrying
/// the fixed sentence that range publishes); a well-formed number the object simply has no part
/// under is [`crate::state::INVALID_PART_NUMBER_CODE`]
/// ([`crate::scaffolded::Scaffolded::invalid_part_number`]). The range is read through the ONE
/// reading of it this service has ([`crate::state::part_number_addresses_a_part`]), so a guest's
/// part-scoped read is refused exactly as the same call through the front door is.
fn part_scoped_refusal(
    part_number: i32,
) -> ::service_common::guest_object_store::ObjectCallRefused {
    if !crate::state::part_number_addresses_a_part(&part_number.to_string()) {
        return ::service_common::guest_object_store::ObjectCallRefused::new(
            crate::state::INVALID_ARGUMENT_CODE,
            &crate::state::invalid_part_number_message(),
        );
    }
    ::service_common::guest_object_store::ObjectCallRefused::new(
        crate::state::INVALID_PART_NUMBER_CODE,
        crate::state::INVALID_PART_NUMBER_MESSAGE,
    )
}

#[cfg(test)]
mod tests {
    use ::service_common::aws_s3_cli::ObjectAddress;
    use ::service_common::guest_object_store::GuestObjectStores;

    use super::*;

    /// The bucket the object below lives in.
    const BUCKET: &str = "guest-register-parts";
    /// The key it is stored under.
    const KEY: &str = "input/payload.bin";
    /// The Region that bucket is in.
    const REGION: &str = "us-west-2";

    /// The sizes the parts of the object hold, which decide the span each part number names.
    const PART_SIZES: [i64; 3] = [40, 25, 7];

    /// The object the register reads: its bytes, and the parts a multipart upload assembled it
    /// from — recorded directly, because what is under test is how a PART-scoped read of an
    /// assembled object is answered, not how the assembly got there.
    fn assembled() -> Object {
        let total: i64 = PART_SIZES.iter().sum();
        let body = (0..total)
            .map(|index| u8::try_from(index % 251).unwrap_or_default())
            .collect();
        let mut object = Object::stored(body, None);
        object.parts = PART_SIZES
            .iter()
            .enumerate()
            .map(|(index, size)| ObjectPartRecord {
                part_number: i32::try_from(index + 1).unwrap_or(1),
                size: *size,
                checksum: None,
            })
            .collect();
        object
    }

    /// The address every row below reads.
    fn address() -> ObjectAddress {
        ObjectAddress {
            bucket: BUCKET.to_string(),
            key: KEY.to_string(),
        }
    }

    /// RULE: a part-scoped read a guest's program makes through the REGISTER is answered that
    /// part's own bytes and length beside the object's part count, and a `partNumber` that names
    /// no part of it is refused in the two classes this service's own front door refuses one in —
    /// `InvalidArgument` for a number outside the published range, `InvalidPartNumber` for a
    /// well-formed number the object has no part under.
    ///
    /// The rows differ along what the rule generalises over: which part is addressed (the first,
    /// a middle one, the short last one), a read naming no part at all, and both refusal classes
    /// at each published bound and one past it.
    #[test]
    fn a_part_scoped_read_through_the_register_answers_that_part_and_its_count() {
        let engine = ::engine::InMemoryEngine::new();
        record_as_the_guest_object_store(&engine);
        let register =
            GuestObjectStores::of(&engine).expect("the engine vends the object-store register");
        {
            let state = engine.state::<ComAmazonawsS3Amazons3State>();
            let mut store = state.lock();
            store.create_bucket(BUCKET, REGION);
            store.put_object(BUCKET, KEY, assembled());
        }
        let total: i64 = PART_SIZES.iter().sum();

        // (case, the part the read is scoped to, the length it answers, the count it reports)
        let rows: [(&str, Option<i32>, i64, Option<i32>); 4] = [
            ("the first part", Some(1), PART_SIZES[0], Some(3)),
            ("a middle part", Some(2), PART_SIZES[1], Some(3)),
            ("the short last part", Some(3), PART_SIZES[2], Some(3)),
            // "This value is only returned if you specify `partNumber` in your request" — a read
            // naming none answers the whole object and no count.
            ("no part at all", None, total, None),
        ];
        for (case, part_number, length, parts_count) in rows {
            let held = register
                .head(&address(), part_number)
                .expect("a store is registered")
                .unwrap_or_else(|refused| panic!("case {case:?}: expected an answer, got {refused:?}"));
            assert_eq!(
                (i64::try_from(held.length).unwrap_or(-1), held.parts_count),
                (length, parts_count),
                "case {case:?}: expected {length} bytes and {parts_count:?} parts, got {held:?}"
            );
            // The READ carries exactly those bytes, which is the half a question about the object
            // cannot show: the first byte of the part is where the sizes before it end.
            let read = register
                .get(&address(), part_number)
                .expect("a store is registered")
                .unwrap_or_else(|refused| panic!("case {case:?}: expected the bytes, got {refused:?}"));
            let first: i64 = PART_SIZES
                .iter()
                .take(part_number.unwrap_or(1).saturating_sub(1).max(0) as usize)
                .sum();
            let expected: Vec<u8> = (first..first + length)
                .map(|index| u8::try_from(index % 251).unwrap_or_default())
                .collect();
            assert_eq!(
                read.contents, expected,
                "case {case:?}: expected the bytes of that part, got {} of them",
                read.contents.len()
            );
        }

        // (case, the part number refused, the code this service refuses it with)
        let refusals: [(&str, i32, &str); 5] = [
            (
                "a number the object has no part under",
                i32::try_from(PART_SIZES.len()).unwrap_or(3) + 1,
                crate::state::INVALID_PART_NUMBER_CODE,
            ),
            (
                "the highest number any object can have a part under",
                crate::state::MAX_PART_NUMBER,
                crate::state::INVALID_PART_NUMBER_CODE,
            ),
            (
                "one past that published bound",
                crate::state::MAX_PART_NUMBER + 1,
                crate::state::INVALID_ARGUMENT_CODE,
            ),
            (
                "one below the lowest",
                crate::state::MIN_PART_NUMBER - 1,
                crate::state::INVALID_ARGUMENT_CODE,
            ),
            (
                "a negative number",
                -5,
                crate::state::INVALID_ARGUMENT_CODE,
            ),
        ];
        for (case, part_number, code) in refusals {
            let refused = register
                .head(&address(), Some(part_number))
                .expect("a store is registered")
                .expect_err("the object has no such part");
            assert_eq!(
                refused.code, code,
                "case {case:?}: expected {code:?}, got {refused:?}"
            );
            let reading = register
                .get(&address(), Some(part_number))
                .expect("a store is registered")
                .expect_err("the object has no such part");
            assert_eq!(
                reading, refused,
                "case {case:?}: expected the read and the question to be refused alike, got \
                 {reading:?}"
            );
        }
    }
}
