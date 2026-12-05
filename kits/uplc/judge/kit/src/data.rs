//! Plutus Data values, as the judge builds evaluation arguments.
//!
//! The constructors follow the node's encoding choices (they delegate to the
//! `uplc` crate's `Data` helpers): integers that fit 64 bits are CBOR
//! integers, larger ones bignums; constructor indices 0–6 use tags 121–127,
//! 7–127 use tags 1280–1400, and anything else tag 102.

use num_bigint::BigInt;
use uplc::ast::Data;
use uplc::PlutusData;

/// An integer.
pub fn int(i: &BigInt) -> PlutusData {
    Data::integer(i.clone())
}

/// A bytestring.
pub fn bytes(b: &[u8]) -> PlutusData {
    Data::bytestring(b.to_vec())
}

/// Constructor `tag` applied to `fields`.
pub fn constr(tag: u64, fields: Vec<PlutusData>) -> PlutusData {
    Data::constr(tag, fields)
}

/// A list.
pub fn list(items: Vec<PlutusData>) -> PlutusData {
    Data::list(items)
}

/// A map, its pairs in the order given.
pub fn map(pairs: Vec<(PlutusData, PlutusData)>) -> PlutusData {
    Data::map(pairs)
}
