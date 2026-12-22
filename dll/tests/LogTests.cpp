#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/Log.h"
#include "core/Paths.h"

using namespace ts2mp;

TEST_CASE("log rotation keeps four old files")
{
    test::TempDir dir;
    for (int i = 0; i < 6; ++i) {
        log::Open(dir.Path());
        log::Write("run %d", i);
        log::Close();
    }
    CHECK(test::ReadFile(dir.Path() / "dll.log").find("run 5") != std::string::npos);
    CHECK(test::ReadFile(dir.Path() / "dll.1.log").find("run 4") != std::string::npos);
    CHECK(test::ReadFile(dir.Path() / "dll.4.log").find("run 1") != std::string::npos);
    CHECK_FALSE(std::filesystem::exists(dir.Path() / "dll.5.log"));
}

TEST_CASE("server dir sanitizes host")
{
    CHECK(paths::ServerDir("::1", 7777).filename() == "__1_7777");
    CHECK(paths::ServerDir("192.168.1.10", 7777).filename() == "192.168.1.10_7777");
}
