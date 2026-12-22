#include "doctest/doctest.h"
#include "core/Identity.h"
#include <windows.h>

using namespace ts2mp;

TEST_CASE("ep packs from the command line")
{
    CHECK(ParseEpPacks(L"\"C:\\Jeu\\Sims2EP9.exe\" -ep:17,1,4,4") == std::vector<int>{1, 4, 17});
    CHECK(ParseEpPacks(L"x /EP:3") == std::vector<int>{3});
    CHECK(ParseEpPacks(L"x -ep:0,32,abc,5") == std::vector<int>{5});
    CHECK(ParseEpPacks(L"x -w").empty());
    CHECK(ParseEpPacks(L"x -ep:1 -ep:2") == std::vector<int>{2});
}

TEST_CASE("file version of a module with our version resource")
{
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(nullptr, self, MAX_PATH);
    CHECK(FileVersion3(self) == std::optional<std::string>(TS2MP_VERSION_STRING));
}
