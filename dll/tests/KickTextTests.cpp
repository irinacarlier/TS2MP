#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/KickText.h"
#include "core/Lang.h"

using namespace ts2mp;

namespace {
    std::string Message(std::string_view reason, std::string_view hostText)
    {
        static auto table = LangTable::Parse(test::ReadFile("lang/en.txt"));
        REQUIRE(table.has_value());
        return KickMessage(reason, hostText, [&](std::string_view key) {
            const std::string* text = table->Find(key);
            return text ? *text : std::string(key);
        });
    }
}

TEST_CASE("a ban shows its text and the host's reason")
{
    CHECK(Message("banned", "") == "You are banned from this server.");
    CHECK(Message("banned", "cheating") == "You are banned from this server. cheating");
}

TEST_CASE("an admin kick shows the host's reason")
{
    CHECK(Message("admin", "") == "You were removed from the server.");
    CHECK(Message("admin", "be back later") == "You were removed from the server. be back later");
}

TEST_CASE("password and identity refusals have their own text")
{
    CHECK(Message("password", "ignored") == "The server password is incorrect.");
    CHECK(Message("identity", "") == "The server could not verify your identity.");
}

TEST_CASE("an unknown reason shows the generic text and the host's text")
{
    CHECK(Message("weird", "") == "The server closed the connection.");
    CHECK(Message("weird", "details") == "The server closed the connection. details");
    CHECK(Message("", "x") == "The server closed the connection. x");
}
