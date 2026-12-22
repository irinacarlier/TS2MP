#include "doctest/doctest.h"
#include "core/HoodMap.h"

using namespace ts2mp;

namespace {
    const HoodMap kMap(L"C:\\Users\\Zoé\\Documents", L"C:\\Data\\servers\\h_7777\\Neighborhoods");
}

TEST_CASE("hood map redirects the game's neighborhood folder")
{
    CHECK(kMap.Map(L"C:/Users/Zoé/Documents/EA Games/Les Sims 2 HÃ©ritage/Neighborhoods/N001/N001_Neighborhood.package") ==
          L"C:\\Data\\servers\\h_7777\\Neighborhoods\\N001\\N001_Neighborhood.package");
    CHECK(kMap.Map(L"c:\\users\\ZOÉ\\documents\\ea games\\X\\NEIGHBORHOODS") == L"C:\\Data\\servers\\h_7777\\Neighborhoods");
    CHECK(kMap.Map(L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\Neighborhoods\\") == L"C:\\Data\\servers\\h_7777\\Neighborhoods\\");
    CHECK(kMap.Map(L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\Neighborhoods\\*") == L"C:\\Data\\servers\\h_7777\\Neighborhoods\\*");
}

TEST_CASE("hood map leaves every other path alone")
{
    for (const wchar_t* other : {L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\Downloads\\a.package",
                                 L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\NeighborhoodsOld\\N001",
                                 L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\Y\\Neighborhoods\\N001",
                                 L"C:\\Users\\Zoé\\Documents\\Neighborhoods\\N001",
                                 L"C:\\Users\\Zoé\\Documents\\EA Games\\Neighborhoods",
                                 L"D:\\Users\\Zoé\\Documents\\EA Games\\X\\Neighborhoods",
                                 L"C:\\Program Files\\EA Games\\X\\Neighborhoods\\N001",
                                 L"C:\\Data\\servers\\h_7777\\Neighborhoods\\N001", L"", L"Neighborhoods"}) {
        CAPTURE(std::wstring(other));
        CHECK_FALSE(kMap.Map(other).has_value());
    }
}

TEST_CASE("hood map refuses paths that climb out of the copy")
{
    CHECK_FALSE(kMap.Map(L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\Neighborhoods\\..\\Saves").has_value());
    CHECK_FALSE(kMap.Map(L"C:\\Users\\Zoé\\Documents\\EA Games\\X\\Neighborhoods\\N001\\..\\..\\a").has_value());
}

TEST_CASE("ansi conversion of a redirected path refuses any lossy or best-fit mapping")
{
    CHECK(ToAnsiExact(L"C:\\Users\\Zoé\\x", 1252) == std::optional<std::string>("C:\\Users\\Zo\xE9\\x"));
    CHECK_FALSE(ToAnsiExact(L"C:\\Users\\Dvořák\\x", 1252).has_value());
    CHECK_FALSE(ToAnsiExact(L"C:\\Users\\王\\x", 1252).has_value());
}
