#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/Hex.h"
#include "core/PlayerKey.h"
#include <windows.h>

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
        CHECK(test::ReadFile(dir.Path() / "identity.key.bad") == bad);
        std::filesystem::remove(file);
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

TEST_CASE("a key file saved with a UTF-8 BOM is accepted")
{
    test::TempDir dir;
    auto file = dir.Path() / "identity.key";
    std::string hex(64, 'b');
    test::WriteFile(file, "\xEF\xBB\xBF" + hex + "\n");
    auto key = LoadOrCreatePlayerKey(file);
    REQUIRE(key.has_value());
    CHECK(ToHex(key->data(), key->size()) == hex);
}

TEST_CASE("a key file that exists but cannot be read is never replaced")
{
    test::TempDir dir;
    auto file = dir.Path() / "identity.key";
    std::string content = std::string(64, 'c') + "\n";
    test::WriteFile(file, content);
    HANDLE lock = CreateFileW(file.c_str(), GENERIC_READ, 0, nullptr, OPEN_EXISTING, 0, nullptr);
    REQUIRE(lock != INVALID_HANDLE_VALUE);
    CHECK_FALSE(LoadOrCreatePlayerKey(file).has_value());
    CloseHandle(lock);
    CHECK(test::ReadFile(file) == content);
    CHECK_FALSE(std::filesystem::exists(dir.Path() / "identity.key.bad"));
}

TEST_CASE("no temporary file is left behind")
{
    test::TempDir dir;
    REQUIRE(LoadOrCreatePlayerKey(dir.Path() / "identity.key").has_value());
    size_t count = 0;
    for (const auto& entry : std::filesystem::directory_iterator(dir.Path())) count += entry.is_regular_file();
    CHECK(count == 1);
}
