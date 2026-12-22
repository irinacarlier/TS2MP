#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/Hex.h"
#include "core/PlayerKey.h"

using namespace ts2mp;

TEST_CASE("player key is created once then read back")
{
    test::TempDir dir;
    auto file = dir.Path() / "identity.key";
    auto first = LoadOrCreatePlayerKey(file);
    REQUIRE(first.has_value());
    std::string text = test::ReadFile(file);
    CHECK(text == ToHex(first->data(), first->size()) + "\n");
    CHECK_FALSE(std::filesystem::exists(dir.Path() / "identity.key.tmp"));
    auto again = LoadOrCreatePlayerKey(file);
    REQUIRE(again.has_value());
    CHECK(*again == *first);
}

TEST_CASE("an invalid player key file is replaced by a new key")
{
    test::TempDir dir;
    auto file = dir.Path() / "identity.key";
    for (const char* bad : {"", "abc", "zz", "00112233"}) {
        test::WriteFile(file, bad);
        auto key = LoadOrCreatePlayerKey(file);
        REQUIRE(key.has_value());
        CHECK(test::ReadFile(file).size() == 65);
    }
}

TEST_CASE("a key file written by hand with CRLF or spaces is accepted")
{
    test::TempDir dir;
    auto file = dir.Path() / "identity.key";
    std::string hex(64, 'a');
    test::WriteFile(file, " " + hex + "\r\n");
    auto key = LoadOrCreatePlayerKey(file);
    REQUIRE(key.has_value());
    CHECK(ToHex(key->data(), key->size()) == hex);
}

TEST_CASE("two new player keys differ")
{
    test::TempDir a, b;
    auto ka = LoadOrCreatePlayerKey(a.Path() / "identity.key");
    auto kb = LoadOrCreatePlayerKey(b.Path() / "identity.key");
    REQUIRE(ka.has_value());
    REQUIRE(kb.has_value());
    CHECK(*ka != *kb);
}
