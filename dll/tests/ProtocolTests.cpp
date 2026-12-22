#include "doctest/doctest.h"
#include "core/Protocol.h"
#include "nlohmann/json.hpp"

using namespace ts2mp;

TEST_CASE("hello has exactly the protocol keys")
{
    Hello hello;
    hello.nickname = u8"Élodie";
    hello.modVersion = "0.1.0";
    hello.modSha256 = std::string(64, 'a');
    hello.gameVersion = "1.18.0";
    hello.launcherVersion = "0.0.1";
    hello.packs = {1, 4, 17};
    hello.key = std::string(64, 'c');
    hello.password = u8"a b#c=d é";
    auto doc = nlohmann::json::parse(EncodeHello(hello));
    CHECK(doc.size() == 10);
    CHECK(doc["type"] == "hello");
    CHECK(doc["protocol"] == 2);
    CHECK(doc["key"] == std::string(64, 'c'));
    CHECK(doc["password"] == u8"a b#c=d é");
    CHECK(doc["nickname"] == u8"Élodie");
    CHECK(doc["mod_version"] == "0.1.0");
    CHECK(doc["mod_sha256"] == std::string(64, 'a'));
    CHECK(doc["game_version"] == "1.18.0");
    CHECK(doc["launcher_version"] == "0.0.1");
    CHECK(doc["packs"] == nlohmann::json::array({1, 4, 17}));
}

TEST_CASE("get and simple messages")
{
    auto get = nlohmann::json::parse(EncodeGet({{1, "N001/a.package"}}));
    CHECK(get["type"] == "get");
    CHECK(get["files"][0]["id"] == 1);
    CHECK(get["files"][0]["path"] == "N001/a.package");
    CHECK(nlohmann::json::parse(EncodeSimple("ready"))["type"] == "ready");
}

TEST_CASE("parse kick")
{
    auto msg = ParseServerMessage(R"({"type":"kick","reason":"packs"})");
    REQUIRE(msg.has_value());
    REQUIRE(std::holds_alternative<Kick>(*msg));
    CHECK(std::get<Kick>(*msg).reason == "packs");
    CHECK(std::get<Kick>(*msg).text.empty());
}

TEST_CASE("parse manifest")
{
    std::string sha(64, 'b');
    auto msg = ParseServerMessage(R"({"type":"manifest","files":[{"path":"N001/N001_Neighborhood.package","size":12,"sha256":")" +
                                  sha + R"("}]})");
    REQUIRE(msg.has_value());
    REQUIRE(std::holds_alternative<Manifest>(*msg));
    const auto& files = std::get<Manifest>(*msg).files;
    REQUIRE(files.size() == 1);
    CHECK(files[0].path == "N001/N001_Neighborhood.package");
    CHECK(files[0].size == 12);
    CHECK(files[0].sha256 == sha);
}

TEST_CASE("parse rejects wrong types and keeps unknown types")
{
    CHECK_FALSE(ParseServerMessage(R"({"type":"manifest","files":[{"path":"a","size":"12","sha256":"x"}]})").has_value());
    CHECK_FALSE(ParseServerMessage("[]").has_value());
    CHECK_FALSE(ParseServerMessage("{").has_value());
    CHECK_FALSE(ParseServerMessage(R"({"type":3})").has_value());
    auto later = ParseServerMessage(R"({"type":"later_feature","x":1})");
    REQUIRE(later.has_value());
    REQUIRE(std::holds_alternative<UnknownMessage>(*later));
    CHECK(std::get<UnknownMessage>(*later).type == "later_feature");
}

TEST_CASE("parse welcome, file_error, ping")
{
    auto welcome = ParseServerMessage(R"({"type":"welcome","server_name":"Lilas"})");
    REQUIRE(welcome.has_value());
    CHECK(std::get<Welcome>(*welcome).serverName == "Lilas");
    auto error = ParseServerMessage(R"({"type":"file_error","id":3,"reason":"missing"})");
    REQUIRE(error.has_value());
    CHECK(std::get<FileError>(*error).id == 3);
    CHECK(std::holds_alternative<Ping>(*ParseServerMessage(R"({"type":"ping"})")));
}

TEST_CASE("hello without a password sends an empty string")
{
    auto doc = nlohmann::json::parse(EncodeHello(Hello{}));
    CHECK(doc["password"] == "");
}

TEST_CASE("parse challenge and proof")
{
    std::string nonce = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    auto m = ParseServerMessage(R"({"type":"challenge","nonce":")" + nonce + R"("})");
    REQUIRE(m.has_value());
    auto* challenge = std::get_if<Challenge>(&*m);
    REQUIRE(challenge != nullptr);
    CHECK(challenge->nonce[0] == 0x00);
    CHECK(challenge->nonce[1] == 0x11);
    CHECK(challenge->nonce[31] == 0xff);
    CHECK_FALSE(ParseServerMessage(R"({"type":"challenge","nonce":"0011"})").has_value());
    CHECK_FALSE(ParseServerMessage(R"({"type":"challenge"})").has_value());
    CHECK_FALSE(ParseServerMessage(R"({"type":"challenge","nonce":")" + std::string(64, 'z') + R"("})").has_value());

    auto proof = nlohmann::json::parse(EncodeProof(std::string(128, 'e')));
    CHECK(proof.size() == 2);
    CHECK(proof["type"] == "proof");
    CHECK(proof["signature"] == std::string(128, 'e'));
}
