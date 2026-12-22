#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/Handoff.h"

using namespace ts2mp;

namespace {
    const char* kExample = u8R"({
  "v": 1,
  "server": "192.168.1.10:7777",
  "nickname": "Élodie",
  "disabled_packs": [1, 4],
  "launcher_version": "0.1.0"
})";

    std::string WithServer(const std::string& server)
    {
        return R"({"v":1,"server":")" + server + R"(","nickname":"Testeur","disabled_packs":[],"launcher_version":"0.0.1"})";
    }

    std::string WithNickname(const std::string& nickname)
    {
        return R"({"v":1,"server":"h:7777","nickname":")" + nickname + R"(","disabled_packs":[],"launcher_version":"0.0.1"})";
    }

    std::string Repeat(const std::string& s, int n)
    {
        std::string out;
        for (int i = 0; i < n; ++i) out += s;
        return out;
    }
}

TEST_CASE("handoff example from the launcher contract")
{
    HandoffResult r = ParseHandoff(kExample);
    REQUIRE(r.status == HandoffStatus::Ok);
    CHECK(r.value.server.host == "192.168.1.10");
    CHECK(r.value.server.port == 7777);
    CHECK(r.value.nickname == u8"Élodie");
    CHECK(r.value.disabledPacks == std::vector<int>{1, 4});
    CHECK(r.value.launcherVersion == "0.1.0");
}

TEST_CASE("handoff with UTF-8 BOM")
{
    CHECK(ParseHandoff(std::string("\xEF\xBB\xBF") + kExample).status == HandoffStatus::Ok);
}

TEST_CASE("handoff ignored when unreadable or another version")
{
    CHECK(ParseHandoff(R"({"v":2,"server":"h:1","nickname":"abc","disabled_packs":[],"launcher_version":"9.0.0"})").status ==
          HandoffStatus::Ignored);
    CHECK(ParseHandoff(R"({"v":1,)").status == HandoffStatus::Ignored);
    CHECK(ParseHandoff(R"({"server":"h:1","nickname":"abc"})").status == HandoffStatus::Ignored);
}

TEST_CASE("handoff server validation")
{
    HandoffResult bad = ParseHandoff(WithServer("monserveur"));
    CHECK(bad.status == HandoffStatus::BadServer);
    CHECK(bad.rawServer == "monserveur");

    HandoffResult v6 = ParseHandoff(WithServer("[::1]:7777"));
    REQUIRE(v6.status == HandoffStatus::Ok);
    CHECK(v6.value.server.host == "::1");
    CHECK(v6.value.server.port == 7777);

    CHECK(ParseHandoff(WithServer("h:0")).status == HandoffStatus::BadServer);
    CHECK(ParseHandoff(WithServer("h:70000")).status == HandoffStatus::BadServer);
}

TEST_CASE("handoff nickname length counts characters")
{
    CHECK(ParseHandoff(WithNickname("ab")).status == HandoffStatus::BadNickname);
    CHECK(ParseHandoff(WithNickname(Repeat(u8"é", 20))).status == HandoffStatus::Ok);
    CHECK(ParseHandoff(WithNickname(Repeat(u8"é", 21))).status == HandoffStatus::BadNickname);
}

TEST_CASE("handoff file is deleted after reading")
{
    test::TempDir dir;
    CHECK(LoadAndDeleteHandoff(dir.Path() / "handoff.json").status == HandoffStatus::Missing);

    auto file = dir.Path() / "handoff.json";
    test::WriteFile(file, R"({"v":2})");
    CHECK(LoadAndDeleteHandoff(file).status == HandoffStatus::Ignored);
    CHECK_FALSE(std::filesystem::exists(file));
}

TEST_CASE("handoff password is read and defaults to empty")
{
    CHECK(ParseHandoff(kExample).value.password.empty());
    HandoffResult r = ParseHandoff(u8R"({"v":1,"server":"h:7777","nickname":"Testeur","password":"a b#c=d é","launcher_version":"0.1.0"})");
    REQUIRE(r.status == HandoffStatus::Ok);
    CHECK(r.value.password == u8"a b#c=d é");
    CHECK(ParseHandoff(R"({"v":1,"server":"h:7777","nickname":"Testeur","password":42})").value.password.empty());
}
