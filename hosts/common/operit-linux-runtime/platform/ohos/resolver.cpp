#include "linux/network/resolver.h"
#include "base/support.h"
#include <network/netmanager/net_connection.h>
#include <sstream>

namespace operit::arm64 {
/// Exposes the current app network's DNS servers to the guest resolver configuration.
std::string host_resolver_configuration() {
    NetConn_NetHandle network{};
    if (OH_NetConn_GetDefaultNet(&network) != 0)
        throw Failure("OHOS default network lookup failed");
    NetConn_ConnectionProperties properties{};
    if (OH_NetConn_GetConnectionProperties(&network, &properties) != 0)
        throw Failure("OHOS DNS server lookup failed");
    std::ostringstream text;
    for (int index = 0; index < properties.dnsListSize; ++index)
        text << "nameserver " << properties.dnsList[index].address << '\n';
    return text.str();
}
}
