#include "game/Mod.h"
#include "core/Handoff.h"
#include "core/KickText.h"
#include "core/PlayerKey.h"
#include "core/Identity.h"
#include "core/Lang.h"
#include "core/Log.h"
#include "core/Paths.h"
#include "game/Assets.h"
#include "game/GameThread.h"
#include "game/HoodPath.h"
#include "game/LoadingBar.h"
#include "game/StartupGate.h"
#include "game/Gzcom.h"
#include "game/Ui.h"
#include "net/Session.h"
#include <memory>
#include <string>

using namespace ts2mp;

namespace mod {
    namespace {
        const char* StatusName(HandoffStatus s)
        {
            switch (s) {
            case HandoffStatus::Missing: return "missing";
            case HandoffStatus::Ignored: return "ignored";
            case HandoffStatus::BadServer: return "bad server";
            case HandoffStatus::BadNickname: return "bad nickname";
            case HandoffStatus::Ok: return "ok";
            }
            return "?";
        }

        std::string JoinPacks(const std::vector<int>& packs)
        {
            std::string out;
            for (int p : packs) out += (out.empty() ? "" : ",") + std::to_string(p);
            return out;
        }
    }

    namespace {
        void __cdecl OnNeighborhoodMenu(void*, const uint32_t*) { ui::OnScreenReady(); }

        HMODULE g_module = nullptr;
        std::filesystem::path g_serverDir;
        std::string g_rawServer;
        std::unique_ptr<Session> g_session;
        bool g_ended = false;
        bool g_online = false;
        SessionEvent g_noSession{SessionState::Unreachable};

        std::string ClosingText(const SessionEvent& e)
        {
            switch (e.state) {
            case SessionState::Kicked: return KickMessage(e.kickReason, e.kickText, [](std::string_view key) { return lang::Text(key); });
            case SessionState::Unreachable: return lang::Text("net.unreachable", {g_rawServer});
            case SessionState::Lost: return lang::Text("net.lost");
            case SessionState::SyncFailed: return lang::Text("sync.failed");
            default: return {};
            }
        }

        void End(const SessionEvent& e)
        {
            if (g_ended) return;
            g_ended = true;
            loading_bar::Stop();
            if (e.state == SessionState::Ready) {
                assets::OpenLogoPackage(g_module);
                g_session->SendReady();
                g_online = true;
                log::Write("mod: online");
                return;
            }
            hood_path::Retarget(g_serverDir / L"Empty");
            log::Write("mod: session ended (state %d)", static_cast<int>(e.state));
            ui::QueueClosingMessage(ClosingText(e));
        }

        bool IsWaiting(SessionState s) { return s == SessionState::Connecting || s == SessionState::Downloading; }

        // Startup gate, state 8, game thread.
        bool MayContinue()
        {
            static bool started = false;
            if (!started) {
                started = true;
                loading_bar::ShowText(lang::Text("loading.download"));
            }
            SessionEvent e = g_session ? g_session->Current() : g_noSession;
            if (IsWaiting(e.state)) return false;
            End(e);
            return true;
        }

        void Unsupported(bool menuHooked, const char* why)
        {
            log::Write("mod: %s, game not supported", why);
            if (!menuHooked) ui::FatalWindowsMessage(lang::Text("mod.unsupported_game"));
            ui::QueueClosingMessage(lang::Text("mod.unsupported_game"));
        }
    }

    void OnStart(HMODULE self, cIGZCOM* com)
    {
        log::Open(paths::AppData() / L"logs");
        log::Write("TS2MP %s starting (pid %lu, thread %lu)", TS2MP_VERSION_STRING, GetCurrentProcessId(), GetCurrentThreadId());
        lang::Init(self);
        game_thread::Init();
        g_module = self;

        HandoffResult handoff = LoadAndDeleteHandoff(paths::AppData() / L"handoff.json");
        if (handoff.status == HandoffStatus::Missing || handoff.status == HandoffStatus::Ignored) {
            log::Write("handoff: %s, mod inactive", StatusName(handoff.status));
            return;
        }
        log::Write("handoff: %s server=%s nickname=%s", StatusName(handoff.status), handoff.rawServer.c_str(),
                   handoff.value.nickname.c_str());
        g_rawServer = handoff.rawServer;

        ui::Init(com, com ? com->FrameWork() : nullptr);
        // cTSWinProcNeighborhoodMainMenu (vtable 0xA0DF9358) slot 3 0xA0766D6A: message procedure, runs while the menu is up.
        bool menuHooked = patch::HookBefore(0xA0DF9358, 3, 0xA0766D6A, &OnNeighborhoodMenu);

        std::optional<Identity> identity = ReadIdentity(self);
        if (!identity) return Unsupported(menuHooked, "identity unreadable");
        log::Write("identity: mod=%s game=%s packs=[%s] sha=%s", identity->modVersion.c_str(), identity->gameVersion.c_str(),
                   JoinPacks(identity->packs).c_str(), identity->modSha256.c_str());
        if (!menuHooked) return Unsupported(false, "neighborhood menu code differs");
        if (!patch::Verify(startup_gate::Checks())) return Unsupported(true, "startup code differs");

        bool online = handoff.status == HandoffStatus::Ok;
        std::optional<ed25519::Seed> playerKey;
        if (online && !(playerKey = LoadOrCreatePlayerKey(paths::AppData() / L"identity.key"))) {
            online = false;
            g_noSession.state = SessionState::Kicked;
            g_noSession.kickReason = "identity";
        }
        g_serverDir = online ? paths::ServerDir(handoff.value.server.host, handoff.value.server.port) : paths::AppData() / L"servers" / L"none";
        if (!hood_path::Install(online ? g_serverDir / L"Neighborhoods" : g_serverDir / L"Empty"))
            return Unsupported(true, "file functions differ");
        if (!loading_bar::Install()) log::Write("loading_bar: unexpected bytes, not installed");

        if (online) {
            SessionConfig config;
            config.playerKey = *playerKey;
            config.hello.password = handoff.value.password;
            config.server = handoff.value.server;
            config.serverDir = g_serverDir;
            config.hello.nickname = handoff.value.nickname;
            config.hello.modVersion = identity->modVersion;
            config.hello.modSha256 = identity->modSha256;
            config.hello.gameVersion = identity->gameVersion;
            config.hello.launcherVersion = handoff.value.launcherVersion;
            config.hello.packs = identity->packs;
            g_session = std::make_unique<Session>(std::move(config), [](const SessionEvent& e) {
                if (e.state == SessionState::Connecting || e.state == SessionState::Downloading || e.state == SessionState::Ready) return;
                SessionEvent copy = e;
                game_thread::Post([copy] {
                    if (!g_online) return;
                    log::Write("mod: session ended while playing (state %d)", static_cast<int>(copy.state));
                    ui::QueueClosingMessage(ClosingText(copy));
                });
            });
            g_session->Start();
        } else if (handoff.status == HandoffStatus::BadNickname) {
            g_noSession.state = SessionState::Kicked;
            g_noSession.kickReason = "nickname";
        }
        if (!startup_gate::Install(&MayContinue)) {
            hood_path::Retarget(g_serverDir / L"Empty");
            g_session.reset();
            return Unsupported(true, "startup gate not installed");
        }
        log::Write("startup_gate: installed");
    }

    void OnShutdown()
    {
        g_session.reset();
        log::Write("TS2MP shutting down");
        log::Close();
    }
}
