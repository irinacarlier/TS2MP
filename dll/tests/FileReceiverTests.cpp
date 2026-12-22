#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/FileReceiver.h"
#include "core/Sha256.h"
#include <windows.h>

using namespace ts2mp;

namespace {
    std::string ShaOf(const std::string& bytes)
    {
        Sha256 sha;
        sha.Update(bytes.data(), bytes.size());
        return sha.HexDigest();
    }

    FileReceiver::Result Send(FileReceiver& r, uint32_t id, const std::string& bytes, size_t chunk = 256 * 1024)
    {
        FileReceiver::Result result = FileReceiver::Result::Continue;
        for (size_t at = 0; at < bytes.size(); at += chunk) {
            size_t n = std::min(chunk, bytes.size() - at);
            result = r.OnData(id, reinterpret_cast<const uint8_t*>(bytes.data() + at), n);
            if (result == FileReceiver::Result::Error) break;
        }
        return result;
    }

    bool AnyPart(const std::filesystem::path& root)
    {
        for (const auto& e : std::filesystem::recursive_directory_iterator(root))
            if (e.path().extension() == L".part") return true;
        return false;
    }
}

TEST_CASE("receives files in order, including an empty one")
{
    test::TempDir dir(L"tëst-é");
    std::string big(600000, 'x');
    for (size_t i = 0; i < big.size(); ++i) big[i] = static_cast<char>(i * 31);
    FileReceiver r(dir.Path());
    REQUIRE(r.Begin({{1, {"N001/empty.package", 0, ShaOf("")}}, {2, {"N001/Lots/big.package", big.size(), ShaOf(big)}}}));
    CHECK(Send(r, 2, big) == FileReceiver::Result::AllDone);
    CHECK(test::ReadFile(dir.Path() / "N001" / "Lots" / "big.package") == big);
    CHECK(std::filesystem::exists(dir.Path() / "N001" / "empty.package"));
    CHECK_FALSE(AnyPart(dir.Path()));
    REQUIRE(r.Written().size() == 2);
    CHECK(r.Written()[1].sha256 == ShaOf(big));
    CHECK(r.BytesDone() == big.size());
}

TEST_CASE("wrong sha keeps the previous file")
{
    test::TempDir dir;
    test::WriteFile(dir.Path() / "N001" / "a.package", "old");
    FileReceiver r(dir.Path());
    REQUIRE(r.Begin({{1, {"N001/a.package", 3, ShaOf("xyz")}}}));
    CHECK(Send(r, 1, "abc") == FileReceiver::Result::Error);
    CHECK(test::ReadFile(dir.Path() / "N001" / "a.package") == "old");
    CHECK_FALSE(AnyPart(dir.Path()));
    CHECK_FALSE(r.Error().empty());
}

TEST_CASE("too many bytes or unexpected id is an error")
{
    test::TempDir dir;
    FileReceiver extra(dir.Path());
    REQUIRE(extra.Begin({{1, {"a", 2, ShaOf("ab")}}}));
    CHECK(Send(extra, 1, "abc") == FileReceiver::Result::Error);

    FileReceiver wrongId(dir.Path());
    REQUIRE(wrongId.Begin({{1, {"b", 2, ShaOf("ab")}}}));
    CHECK(Send(wrongId, 9, "ab") == FileReceiver::Result::Error);
    CHECK_FALSE(AnyPart(dir.Path()));
}

TEST_CASE("abort removes the partial file")
{
    test::TempDir dir;
    FileReceiver r(dir.Path());
    REQUIRE(r.Begin({{1, {"N001/a.package", 10, ShaOf("0123456789")}}}));
    CHECK(Send(r, 1, "01234") == FileReceiver::Result::Continue);
    CHECK(AnyPart(dir.Path()));
    r.Abort();
    CHECK_FALSE(AnyPart(dir.Path()));
}

TEST_CASE("locked target file is an error")
{
    test::TempDir dir;
    auto target = dir.Path() / "a.package";
    test::WriteFile(target, "old");
    HANDLE lock = CreateFileW(target.c_str(), GENERIC_READ, 0, nullptr, OPEN_EXISTING, 0, nullptr);
    REQUIRE(lock != INVALID_HANDLE_VALUE);
    FileReceiver r(dir.Path());
    REQUIRE(r.Begin({{1, {"a.package", 3, ShaOf("abc")}}}));
    CHECK(Send(r, 1, "abc") == FileReceiver::Result::Error);
    CHECK_FALSE(r.Error().empty());
    CloseHandle(lock);
    CHECK_FALSE(AnyPart(dir.Path()));
}

TEST_CASE("begin refuses unsafe paths")
{
    test::TempDir dir;
    FileReceiver r(dir.Path());
    CHECK_FALSE(r.Begin({{1, {"../evil", 1, ShaOf("a")}}}));
}
