#include "doctest/doctest.h"
#include "TestServer.h"
#include "TestUtil.h"
#include "core/Hex.h"
#include "core/Sha256.h"
extern "C" {
#include "monocypher/monocypher-ed25519.h"
}
#include "net/Session.h"
#include "nlohmann/json.hpp"
#include <atomic>
#include <mutex>
#include <windows.h>

using namespace ts2mp;
using nlohmann::json;

namespace {
    std::string ShaOf(const std::string& bytes)
    {
        Sha256 sha;
        sha.Update(bytes.data(), bytes.size());
        return sha.HexDigest();
    }

    const std::string kFileA = "neighborhood";
    const std::string kFileB(700000, 'b');

    std::string ManifestJson()
    {
        return json{{"type", "manifest"},
                    {"files", json::array({{{"path", "N001/N001_Neighborhood.package"}, {"size", kFileA.size()}, {"sha256", ShaOf(kFileA)}},
                                           {{"path", "N001/Lots/N001_Lot1.package"}, {"size", kFileB.size()}, {"sha256", ShaOf(kFileB)}}})}}
            .dump();
    }

    SessionConfig Config(uint16_t port, const std::filesystem::path& dir)
    {
        SessionConfig config;
        config.server = {"127.0.0.1", port};
        config.hello.nickname = u8"Élodie";
        config.hello.modVersion = "0.1.0";
        config.hello.modSha256 = std::string(64, 'a');
        config.hello.gameVersion = "1.18.0";
        config.hello.launcherVersion = "0.0.1";
        config.hello.packs = {1, 4, 17};
        config.playerKey.fill(7);
        config.serverDir = dir;
        config.connectTimeoutMs = 2000;
        config.pingIdleMs = 100;
        config.silenceMs = 300;
        return config;
    }

    struct Recorder {
        std::mutex mutex;
        std::vector<SessionState> states;
        Session::Listener Fn()
        {
            return [this](const SessionEvent& e) {
                std::lock_guard<std::mutex> lock(mutex);
                if (states.empty() || states.back() != e.state) states.push_back(e.state);
            };
        }
    };

    bool IsFinal(SessionState s)
    {
        return s == SessionState::Ready || s == SessionState::Kicked || s == SessionState::Unreachable || s == SessionState::Lost ||
               s == SessionState::SyncFailed;
    }

    SessionEvent WaitFinal(Session& session, int timeoutMs = 5000)
    {
        DWORD start = GetTickCount();
        while (!IsFinal(session.Current().state) && static_cast<int>(GetTickCount() - start) < timeoutMs) Sleep(10);
        return session.Current();
    }

    bool AnyPart(const std::filesystem::path& root)
    {
        std::error_code ec;
        for (auto it = std::filesystem::recursive_directory_iterator(root, ec); it != std::filesystem::recursive_directory_iterator(); ++it)
            if (it->path().extension() == L".part") return true;
        return false;
    }

    void ServeAll(test::TestConnection& c, json* helloOut, json* getOut)
    {
        auto hello = c.ReadJson();
        if (!hello) return;
        if (helloOut) *helloOut = json::parse(*hello);
        c.SendJson(R"({"type":"welcome","server_name":"Test"})");
        c.SendJson(ManifestJson());
        for (;;) {
            auto msg = c.ReadJson();
            if (!msg) return;
            json doc = json::parse(*msg);
            if (doc["type"] == "get") {
                if (getOut) *getOut = doc;
                for (const auto& f : doc["files"]) c.SendData(f["id"].get<uint32_t>(), f["path"] == "N001/N001_Neighborhood.package" ? kFileA : kFileB);
            } else if (doc["type"] == "ping") {
                c.SendJson(R"({"type":"pong"})");
            } else if (doc["type"] == "ready") {
                return;
            }
        }
    }
}

TEST_CASE("session downloads the neighborhoods and becomes ready")
{
    test::TempDir dir;
    json hello, get;
    Recorder recorder;
    {
        test::TestServer server([&](test::TestConnection& c) { ServeAll(c, &hello, &get); });
        Session session(Config(server.Port(), dir.Path()), recorder.Fn());
        session.Start();
        CHECK(WaitFinal(session).state == SessionState::Ready);
        session.SendReady();
    }
    CHECK(test::ReadFile(dir.Path() / "Neighborhoods" / "N001" / "N001_Neighborhood.package") == kFileA);
    CHECK(test::ReadFile(dir.Path() / "Neighborhoods" / "N001" / "Lots" / "N001_Lot1.package") == kFileB);
    CHECK(std::filesystem::exists(dir.Path() / "cache.json"));
    CHECK(std::filesystem::is_directory(dir.Path() / "Empty"));
    CHECK(hello["nickname"] == u8"Élodie");
    CHECK(hello["packs"] == json::array({1, 4, 17}));
    CHECK(get["files"].size() == 2);
    REQUIRE(recorder.states.size() >= 3);
    CHECK(recorder.states.front() == SessionState::Connecting);
    CHECK(recorder.states[1] == SessionState::Downloading);
    // The test server closes after "ready": a later Lost is the session seeing that close.
    CHECK(recorder.states[2] == SessionState::Ready);
}

TEST_CASE("second session with unchanged files downloads nothing")
{
    test::TempDir dir;
    for (int round = 0; round < 2; ++round) {
        json get;
        test::TestServer server([&](test::TestConnection& c) { ServeAll(c, nullptr, &get); });
        Recorder recorder;
        Session session(Config(server.Port(), dir.Path()), recorder.Fn());
        session.Start();
        CHECK(WaitFinal(session).state == SessionState::Ready);
        session.SendReady();
        Sleep(100);
        if (round == 1) CHECK(get["files"].size() == 0);
    }
}

TEST_CASE("kick after hello")
{
    test::TempDir dir;
    test::TestServer server([](test::TestConnection& c) {
        c.ReadJson();
        c.SendJson(R"({"type":"kick","reason":"packs"})");
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    SessionEvent e = WaitFinal(session);
    CHECK(e.state == SessionState::Kicked);
    CHECK(e.kickReason == "packs");
}

TEST_CASE("closed port is unreachable")
{
    test::TempDir dir;
    Recorder recorder;
    Session session(Config(test::TestServer::ClosedPort(), dir.Path()), recorder.Fn());
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Unreachable);
}

TEST_CASE("connection cut in the middle of a file")
{
    test::TempDir dir;
    test::TestServer server([](test::TestConnection& c) {
        c.ReadJson();
        c.SendJson(R"({"type":"welcome"})");
        c.SendJson(ManifestJson());
        auto get = c.ReadJson();
        c.SendData(1, kFileA);
        c.SendData(2, kFileB.substr(0, kFileB.size() / 2));
        Sleep(100);
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Lost);
    CHECK(test::ReadFile(dir.Path() / "Neighborhoods" / "N001" / "N001_Neighborhood.package") == kFileA);
    CHECK_FALSE(AnyPart(dir.Path()));
}

TEST_CASE("hostile manifest path fails the sync")
{
    test::TempDir dir;
    test::TestServer server([](test::TestConnection& c) {
        c.ReadJson();
        c.SendJson(R"({"type":"welcome"})");
        c.SendJson(json{{"type", "manifest"}, {"files", json::array({{{"path", "../evil"}, {"size", 1}, {"sha256", std::string(64, '0')}}})}}.dump());
        c.ReadJson(500);
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::SyncFailed);
    CHECK_FALSE(std::filesystem::exists(dir.Path() / "evil"));
}

TEST_CASE("silent server is lost")
{
    test::TempDir dir;
    test::TestServer server([](test::TestConnection& c) {
        c.ReadJson();
        c.SendJson(R"({"type":"welcome"})");
        Sleep(1500);
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Lost);
}

TEST_CASE("a kick stops the frames that follow it")
{
    test::TempDir dir;
    std::atomic<bool> gotGet{false};
    test::TestServer server([&](test::TestConnection& c) {
        c.ReadJson();
        c.SendJson(R"({"type":"kick","reason":"admin"})");
        c.SendJson(ManifestJson());
        if (auto msg = c.ReadJson(500)) gotGet = json::parse(*msg)["type"] == "get";
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Kicked);
    Sleep(600);
    CHECK_FALSE(gotGet);
}

TEST_CASE("a second manifest after ready is ignored")
{
    test::TempDir dir;
    std::atomic<bool> gotGet{false};
    test::TestServer server([&](test::TestConnection& c) {
        ServeAll(c, nullptr, nullptr);
        c.SendJson(json{{"type", "manifest"}, {"files", json::array()}}.dump());
        while (auto msg = c.ReadJson(500)) {
            json doc = json::parse(*msg);
            if (doc["type"] == "get") gotGet = true;
            if (doc["type"] == "ping") c.SendJson(R"({"type":"pong"})");
        }
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    REQUIRE(WaitFinal(session).state == SessionState::Ready);
    session.SendReady();
    Sleep(400);
    CHECK(session.Current().state == SessionState::Ready);
    CHECK(test::ReadFile(dir.Path() / "Neighborhoods" / "N001" / "N001_Neighborhood.package") == kFileA);
    CHECK_FALSE(gotGet);
}

TEST_CASE("the connection is closed as soon as the session fails")
{
    test::TempDir dir;
    std::atomic<bool> closed{false};
    std::atomic<DWORD> closedAfter{0};
    test::TestServer server([&](test::TestConnection& c) {
        c.ReadJson();
        c.SendJson(R"({"type":"welcome"})");
        c.SendJson(json{{"type", "manifest"}, {"files", json::array({{{"path", "../evil"}, {"size", 1}, {"sha256", std::string(64, '0')}}})}}.dump());
        DWORD start = GetTickCount();
        c.ReadJson(3000);
        closedAfter = GetTickCount() - start;
        closed = true;
    });
    Recorder recorder;
    Session session(Config(server.Port(), dir.Path()), recorder.Fn());
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::SyncFailed);
    Sleep(1500);
    CHECK(closed);
    CHECK(closedAfter.load() < 1000);
}

TEST_CASE("session answers the challenge with a proof signed by the player key")
{
    test::TempDir dir;
    json hello, proof;
    std::vector<uint8_t> nonce(32);
    for (size_t i = 0; i < nonce.size(); ++i) nonce[i] = static_cast<uint8_t>(i * 7 + 1);
    test::TestServer server([&](test::TestConnection& c) {
        auto h = c.ReadJson();
        if (!h) return;
        hello = json::parse(*h);
        c.SendJson(json{{"type", "challenge"}, {"nonce", ToHex(nonce.data(), nonce.size())}}.dump());
        auto p = c.ReadJson();
        if (!p) return;
        proof = json::parse(*p);
        c.SendJson(R"({"type":"kick","reason":"admin"})");
    });
    Session session(Config(server.Port(), dir.Path()), nullptr);
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Kicked);

    ed25519::Seed seed;
    seed.fill(7);
    auto pub = ed25519::PublicKeyOf(seed);
    CHECK(hello["protocol"] == 2);
    CHECK(hello["key"] == ToHex(pub.data(), pub.size()));
    REQUIRE(proof["type"] == "proof");
    auto sig = FromHex(proof["signature"].get<std::string>());
    REQUIRE(sig.has_value());
    REQUIRE(sig->size() == 64);
    std::string signedBytes = "TS2MP-auth-v2";
    signedBytes.append(nonce.begin(), nonce.end());
    CHECK(signedBytes.size() == 45);
    CHECK(crypto_ed25519_check(sig->data(), pub.data(), reinterpret_cast<const uint8_t*>(signedBytes.data()), signedBytes.size()) == 0);
    signedBytes.back() ^= 1;
    CHECK(crypto_ed25519_check(sig->data(), pub.data(), reinterpret_cast<const uint8_t*>(signedBytes.data()), signedBytes.size()) != 0);
}

TEST_CASE("a second challenge gets no second proof")
{
    test::TempDir dir;
    std::atomic<int> proofs{0};
    test::TestServer server([&](test::TestConnection& c) {
        if (!c.ReadJson()) return;
        std::string challenge = json{{"type", "challenge"}, {"nonce", std::string(64, 'a')}}.dump();
        c.SendJson(challenge);
        c.SendJson(challenge);
        DWORD start = GetTickCount();
        while (GetTickCount() - start < 500) {
            auto m = c.ReadJson(100);
            if (!m) continue;
            json doc = json::parse(*m);
            if (doc["type"] == "proof") ++proofs;
            if (doc["type"] == "ping") c.SendJson(R"({"type":"pong"})");
        }
        c.SendJson(R"({"type":"kick","reason":"admin"})");
    });
    Session session(Config(server.Port(), dir.Path()), nullptr);
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Kicked);
    CHECK(proofs == 1);
}

TEST_CASE("a challenge after welcome gets no proof")
{
    test::TempDir dir;
    std::atomic<int> proofs{0};
    test::TestServer server([&](test::TestConnection& c) {
        if (!c.ReadJson()) return;
        c.SendJson(R"({"type":"welcome","server_name":"Test"})");
        c.SendJson(json{{"type", "challenge"}, {"nonce", std::string(64, 'a')}}.dump());
        DWORD start = GetTickCount();
        while (GetTickCount() - start < 500) {
            auto m = c.ReadJson(100);
            if (!m) continue;
            json doc = json::parse(*m);
            if (doc["type"] == "proof") ++proofs;
            if (doc["type"] == "ping") c.SendJson(R"({"type":"pong"})");
        }
        c.SendJson(R"({"type":"kick","reason":"admin"})");
    });
    Session session(Config(server.Port(), dir.Path()), nullptr);
    session.Start();
    CHECK(WaitFinal(session).state == SessionState::Kicked);
    CHECK(proofs == 0);
}
