#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/SafePath.h"

using namespace ts2mp;

TEST_CASE("resolve under refuses hostile paths")
{
    test::TempDir root;
    for (const char* bad : {"", "/a", "../a", "a/../../b", "a\\b", "C:/a", "a//b", "a/./b", "a/con.txt", "a/b.", "a/b ",
                            "a/\x01", "a/", "LPT1", "a/Com3.package"}) {
        CAPTURE(bad);
        CHECK_FALSE(ResolveUnder(root.Path(), bad).has_value());
    }
}

TEST_CASE("resolve under accepts neighborhood files")
{
    test::TempDir root;
    auto lot = ResolveUnder(root.Path(), "N001/Lots/N001_Lot12.package");
    REQUIRE(lot.has_value());
    CHECK(*lot == root.Path() / "N001" / "Lots" / "N001_Lot12.package");
    CHECK(ResolveUnder(root.Path(), "N001/Characters/N001_User00362.package").has_value());
}

TEST_CASE("resolve under refuses too long paths")
{
    test::TempDir root;
    CHECK_FALSE(ResolveUnder(root.Path(), std::string(300, 'a')).has_value());
}
