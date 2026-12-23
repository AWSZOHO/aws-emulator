// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this signaling endpoint names its error SHAPE, and WHICH identity each
//! layer names there.
//!
//! `restJson1` carries a failure's error shape in the `x-amzn-errortype` response header —
//! the header a client of that protocol resolves the shape from — so every failure of this
//! endpoint names one there, in the bare form that protocol defines
//! ([`super::error_type_header`], which owns the FORM and nothing else), and its body carries
//! that shape's own modelled members and nothing else ([`super::rest_json_error_body`], which
//! owns that rule and the layers it is applied at).
//!
//! RULE: the identity named in that header is the one the LAYER THAT RAISED the failure owns,
//! because the header is what tells a client which error it is looking at. The service's own
//! layers raise the model's own errors and name those shapes: a value this service's code
//! cannot use is [`super::channel_refusal::INVALID_ARGUMENT`], a channel the registry does not
//! hold is the handler's `ResourceNotFoundException`, a request the framework's constraint
//! walk refused is worded by [`super::EmulatedService::override_refusal`] in the shape this
//! model declares for that class. A refusal raised AHEAD of the service's application code —
//! the shared body validator every operation is served behind
//! ([`super::body_rejection`]) — is not one of the model's errors at all, so it is announced
//! under that layer's OWN error code, `service_common::front_door::BAD_REQUEST_EXCEPTION`, a
//! name this model deliberately does not declare.
//!
//! WHY a name outside the model is right there: the refusal itself is outside the model. The
//! door answers before the code that owns the modelled errors runs, with a sentence that is not
//! any modelled error's `Message` and under a member no error shape of this model declares
//! ([`super::rest_json_error_body`]), so a client that read a modelled shape's name off the
//! header would be told to deserialize an envelope with none of that shape's members and an
//! error-code branch would fire on a class nothing in the service raised. The door's own code
//! is what separates the two, and it is what recorded behaviour of this endpoint shows for a
//! body outside a modelled `@length` bound or an enumerated type's value set.
//!
//! No shape name is written out here: each is its model's, named through
//! [`super::channel_refusal`] or through the handlers' own modelled errors, and the door's code
//! is the shared door's own constant.
