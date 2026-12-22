#include "core/Ed25519.h"
extern "C" {
#include "monocypher/monocypher-ed25519.h"
#include "monocypher/monocypher.h"
}

namespace ts2mp::ed25519 {
    namespace {
        struct KeyPair {
            uint8_t secret[64];
            PublicKey pub;
            explicit KeyPair(const Seed& seed)
            {
                Seed copy = seed;
                crypto_ed25519_key_pair(secret, pub.data(), copy.data());
            }
            ~KeyPair() { crypto_wipe(secret, sizeof secret); }
        };
    }

    PublicKey PublicKeyOf(const Seed& seed) { return KeyPair(seed).pub; }

    Signature Sign(const Seed& seed, const uint8_t* message, size_t n)
    {
        KeyPair pair(seed);
        Signature sig{};
        static const uint8_t empty = 0;
        crypto_ed25519_sign(sig.data(), pair.secret, n ? message : &empty, n);
        return sig;
    }
}
