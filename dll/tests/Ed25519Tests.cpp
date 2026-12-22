#include "doctest/doctest.h"
#include "core/Ed25519.h"
#include "core/Hex.h"

using namespace ts2mp;

TEST_CASE("ed25519 matches RFC 8032 test vector 1")
{
    auto seed = FromHex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
    REQUIRE(seed.has_value());
    ed25519::Seed s{};
    std::copy(seed->begin(), seed->end(), s.begin());
    auto pub = ed25519::PublicKeyOf(s);
    CHECK(ToHex(pub.data(), pub.size()) == "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    auto sig = ed25519::Sign(s, nullptr, 0);
    CHECK(ToHex(sig.data(), sig.size()) ==
          "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
}

TEST_CASE("ed25519 matches RFC 8032 test vector 2")
{
    auto seed = FromHex("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb");
    REQUIRE(seed.has_value());
    ed25519::Seed s{};
    std::copy(seed->begin(), seed->end(), s.begin());
    const uint8_t message[] = {0x72};
    auto sig = ed25519::Sign(s, message, 1);
    CHECK(ToHex(sig.data(), sig.size()) ==
          "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00");
}

TEST_CASE("hex round trip and refusals")
{
    const uint8_t bytes[] = {0x00, 0xab, 0xff};
    CHECK(ToHex(bytes, 3) == "00abff");
    CHECK(FromHex("00abff") == std::vector<uint8_t>{0x00, 0xab, 0xff});
    CHECK(FromHex("00ABFF") == std::vector<uint8_t>{0x00, 0xab, 0xff});
    CHECK_FALSE(FromHex("abc").has_value());
    CHECK_FALSE(FromHex("zz").has_value());
    CHECK(FromHex("") == std::vector<uint8_t>{});
}
