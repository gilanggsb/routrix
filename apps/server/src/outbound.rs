#[cfg(test)]
pub(crate) use crate::shared::outbound::OutboundClient;
#[cfg(not(test))]
pub use crate::shared::outbound::OutboundClient;
pub use crate::shared::outbound::{
    BoxFuture, DnsResolver, OutboundByteStream, OutboundClientConfig, OutboundError,
    OutboundProxyConfig, OutboundRequest, OutboundResponse, PinnedTarget, SequenceDnsResolver,
    StaticDnsResolver, SystemDnsResolver, validate_and_resolve,
};
