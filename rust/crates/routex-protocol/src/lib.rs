pub mod client;
pub mod codec;

pub use client::{EventHandler, RpcClient};
pub use codec::{
    decode_reply, decode_request, encode_reply, encode_request, ProtocolError, ProxyCredential,
    ProxyTestLine, ProxyTestSpec, Reply, Request, Selector, MESSAGE_LIMIT, OUTSTANDING,
};
