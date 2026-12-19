//! The integration tests, built as one binary: one link instead of one per
//! file. Each `tests/*.rs` file is a module; the shared helpers are
//! compiled once here.

mod array_access;
mod base64_strict;
mod custom_streams;
mod dates;
mod decoders;
mod deep_clone;
mod enums;
mod error_handler;
mod error_state;
mod exception_chain;
mod filter;
mod filter_address;
mod format_hour;
mod functions;
mod hash_context;
mod http_build_query;
mod iteration;
mod json_encode;
mod lazy_properties;
mod loose_equals;
mod magic_properties;
mod mt_rand;
mod named_args;
mod named_zones;
mod ops;
mod parse_str;
mod parse_url;
mod php;
mod random;
mod reflection;
mod serialize_refs;
mod serialize_refused;
mod spl;
mod sprintf_g;
mod stream_contexts;
mod stream_lines;
mod stream_reentry;
mod stream_select;
mod stream_wrappers;
mod streams;
mod throwing_closures;
mod unserialize_options;
mod var_dump;
mod version_compare;
