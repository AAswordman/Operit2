#include "base/sha256.h"
#include "base/support.h"
#include <CryptoArchitectureKit/crypto_digest.h>
#include <algorithm>
#include <memory>

namespace operit::arm64 {
/// Hashes executable identity through the public OHOS digest API.
std::array<uint8_t, 32> sha256(const void *data, size_t length) {
    OH_CryptoDigest *raw = nullptr;
    if (OH_CryptoDigest_Create("SHA256", &raw) != CRYPTO_SUCCESS)
        throw Failure("OHOS SHA256 context creation failed");
    std::unique_ptr<OH_CryptoDigest, decltype(&OH_DigestCrypto_Destroy)> digest(raw, OH_DigestCrypto_Destroy);
    Crypto_DataBlob input{const_cast<uint8_t *>(static_cast<const uint8_t *>(data)), length};
    if (OH_CryptoDigest_Update(raw, &input) != CRYPTO_SUCCESS)
        throw Failure("OHOS SHA256 update failed");
    Crypto_DataBlob output{};
    if (OH_CryptoDigest_Final(raw, &output) != CRYPTO_SUCCESS)
        throw Failure("OHOS SHA256 finalization failed");
    std::unique_ptr<Crypto_DataBlob, decltype(&OH_Crypto_FreeDataBlob)> owned(&output, OH_Crypto_FreeDataBlob);
    if (output.len != 32)
        throw Failure("OHOS SHA256 returned an invalid digest size");
    std::array<uint8_t, 32> result{};
    std::copy_n(output.data, result.size(), result.begin());
    return result;
}
}
