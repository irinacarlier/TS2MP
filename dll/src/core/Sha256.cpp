#include "core/Sha256.h"
#include <fstream>
#include <vector>
#include <windows.h>
#include <bcrypt.h>

namespace ts2mp {
    Sha256::Sha256()
    {
        BCRYPT_ALG_HANDLE algorithm = nullptr;
        BCRYPT_HASH_HANDLE hash = nullptr;
        if (BCryptOpenAlgorithmProvider(&algorithm, BCRYPT_SHA256_ALGORITHM, nullptr, 0) == 0 &&
            BCryptCreateHash(algorithm, &hash, nullptr, 0, nullptr, 0, 0) == 0) {
            algorithm_ = algorithm;
            hash_ = hash;
        } else if (algorithm) {
            BCryptCloseAlgorithmProvider(algorithm, 0);
        }
    }

    Sha256::~Sha256()
    {
        if (hash_) BCryptDestroyHash(static_cast<BCRYPT_HASH_HANDLE>(hash_));
        if (algorithm_) BCryptCloseAlgorithmProvider(static_cast<BCRYPT_ALG_HANDLE>(algorithm_), 0);
    }

    void Sha256::Update(const void* data, size_t n)
    {
        const auto* bytes = static_cast<const unsigned char*>(data);
        while (hash_ && n > 0) {
            ULONG chunk = n > 0x40000000 ? 0x40000000 : static_cast<ULONG>(n);
            BCryptHashData(static_cast<BCRYPT_HASH_HANDLE>(hash_), const_cast<PUCHAR>(bytes), chunk, 0);
            bytes += chunk;
            n -= chunk;
        }
    }

    std::string Sha256::HexDigest()
    {
        unsigned char digest[32] = {};
        if (hash_) BCryptFinishHash(static_cast<BCRYPT_HASH_HANDLE>(hash_), digest, sizeof digest, 0);
        static const char kHex[] = "0123456789abcdef";
        std::string out;
        for (unsigned char b : digest) {
            out += kHex[b >> 4];
            out += kHex[b & 15];
        }
        return out;
    }

    std::optional<std::string> Sha256File(const std::filesystem::path& file)
    {
        std::ifstream in(file, std::ios::binary);
        if (!in) return std::nullopt;
        Sha256 sha;
        std::vector<char> buffer(1 << 20);
        while (in) {
            in.read(buffer.data(), static_cast<std::streamsize>(buffer.size()));
            sha.Update(buffer.data(), static_cast<size_t>(in.gcount()));
        }
        if (in.bad()) return std::nullopt;
        return sha.HexDigest();
    }
}
