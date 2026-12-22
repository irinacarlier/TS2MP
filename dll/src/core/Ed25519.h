#pragma once
#include <array>
#include <cstddef>
#include <cstdint>

namespace ts2mp::ed25519 {
    using Seed = std::array<uint8_t, 32>;
    using PublicKey = std::array<uint8_t, 32>;
    using Signature = std::array<uint8_t, 64>;

    // RFC 8032 Ed25519 (SHA-512), through Monocypher's optional ed25519 module.
    PublicKey PublicKeyOf(const Seed& seed);
    Signature Sign(const Seed& seed, const uint8_t* message, size_t n);
}
