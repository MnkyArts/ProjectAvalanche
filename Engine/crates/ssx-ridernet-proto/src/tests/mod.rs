mod activity;
mod bigworld;
mod errors;
mod events;
mod feed;
mod friends;
mod geo;
mod hostile;
mod misc;
mod online;
mod samples;
mod sizes;
mod users;

use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::command::decode;
use crate::{DecodeError, Endpoint, Invalid, Reason, Validate};

fn id(n: u64) -> crate::EntityId {
    crate::EntityId::new(n).expect("test id in range")
}

fn name(s: &str) -> crate::AccountName {
    crate::AccountName::try_from(s.to_owned()).expect("test name valid")
}

fn worst_name(n: usize) -> crate::AccountName {
    name(&worst_text(crate::AccountName::MAX_BYTES, n))
}

fn worst_text(bytes: usize, n: usize) -> String {
    let mut text = n.to_string();
    while text.len() < bytes {
        text.push('"');
    }
    assert_eq!(text.len(), bytes, "worst_text({bytes}, {n})");
    text
}

fn round_trip<E: Endpoint>(request: &E::Request, response: &E::Response)
where
    E::Request: PartialEq + Debug,
    E::Response: PartialEq + Debug,
{
    let bytes = crate::encode_request::<E>(request).expect("request encodes");
    assert_eq!(&crate::decode_request::<E>(&bytes).expect("request decodes"), request, "{}", E::PATH);
    let bytes = crate::encode_response::<E>(response).expect("response encodes");
    assert_eq!(&crate::decode_response::<E>(&bytes).expect("response decodes"), response, "{}", E::PATH);
}

fn with_extra_field<T: Serialize>(value: &T, path: &[&str]) -> Vec<u8> {
    let mut json = serde_json::to_value(value).expect("value serialises");
    let mut at = &mut json;
    for key in path {
        at = match key.parse::<usize>() {
            Ok(index) => &mut at[index],
            Err(_) => &mut at[*key],
        };
    }
    at.as_object_mut().expect("an object at the path").insert("unk_extra".to_owned(), serde_json::Value::from(1));
    serde_json::to_vec(&json).expect("json writes")
}

fn refuses_unknown_field<T: Serialize + DeserializeOwned + Validate + Debug>(value: &T, path: &[&str]) {
    let bytes = with_extra_field(value, path);
    match decode::<T>(&bytes, usize::MAX) {
        Err(DecodeError::Json(error)) => {
            let message = error.to_string();
            assert!(message.contains("unk_extra") || message.contains("unknown"), "{path:?}: {message}");
        }
        other => panic!("{path:?}: an unknown field was not refused: {other:?}"),
    }
}

fn reason<T: Validate>(value: &T) -> Reason {
    match value.validate() {
        Err(Invalid { reason, .. }) => reason,
        Ok(()) => panic!("the value passed validation"),
    }
}

fn fits<T: Serialize + Validate>(value: &T, max: usize) -> usize {
    let bytes = crate::command::encode(value, max).expect("the largest value fits its byte limit");
    bytes.len()
}
