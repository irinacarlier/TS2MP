#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/Lang.h"
#include <algorithm>

using namespace ts2mp;

namespace {
    size_t Placeholders(const std::string& text)
    {
        size_t count = 0;
        for (size_t at = text.find("{}"); at != std::string::npos; at = text.find("{}", at + 2)) ++count;
        return count;
    }
}

TEST_CASE("lang table parse")
{
    auto table = LangTable::Parse("# comment\n\nbox.ok = OK\r\nmulti = a\\nb\n");
    REQUIRE(table.has_value());
    REQUIRE(table->Find("box.ok") != nullptr);
    CHECK(*table->Find("box.ok") == "OK");
    CHECK(*table->Find("multi") == "a\nb");
    CHECK(table->Find("missing") == nullptr);
}

TEST_CASE("lang table refuses duplicates and lines without equals")
{
    CHECK_FALSE(LangTable::Parse("a = 1\na = 2\n").has_value());
    CHECK_FALSE(LangTable::Parse("a 1\n").has_value());
}

TEST_CASE("format text placeholders")
{
    CHECK(FormatText("a {} b {}", {"1", "2"}) == "a 1 b 2");
    CHECK(FormatText("{} {}", {"x"}) == "x {}");
}

TEST_CASE("every language has the English keys")
{
    auto en = LangTable::Parse(test::ReadFile("lang/en.txt"));
    REQUIRE(en.has_value());
    REQUIRE(en->Keys().size() > 10);
    for (const char* code : {"fr", "es", "de"}) {
        CAPTURE(code);
        auto other = LangTable::Parse(test::ReadFile(std::string("lang/") + code + ".txt"));
        REQUIRE(other.has_value());
        auto a = en->Keys(), b = other->Keys();
        std::sort(a.begin(), a.end());
        std::sort(b.begin(), b.end());
        CHECK(a == b);
        for (const auto& key : a) {
            CAPTURE(key);
            if (other->Find(key)) CHECK(Placeholders(*other->Find(key)) == Placeholders(*en->Find(key)));
        }
    }
}
