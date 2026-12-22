#include "net/Session.h"
#include "core/FileReceiver.h"
#include "core/Hex.h"
#include "core/Frame.h"
#include "core/Log.h"
#include "core/SafePath.h"
#include "core/Sha256.h"
#include "core/SyncPlan.h"
#include "net/Client.h"
#include <windows.h>

namespace ts2mp {
    namespace {
        bool IsFinal(SessionState s)
        {
            return s == SessionState::Kicked || s == SessionState::Unreachable || s == SessionState::Lost || s == SessionState::SyncFailed;
        }

        class Clock {
        public:
            Clock() { QueryPerformanceFrequency(&frequency_); }
            uint64_t Ms() const
            {
                LARGE_INTEGER now;
                QueryPerformanceCounter(&now);
                return static_cast<uint64_t>(now.QuadPart * 1000 / frequency_.QuadPart);
            }

        private:
            LARGE_INTEGER frequency_;
        };
    }

    Session::Session(SessionConfig config, Listener listener)
        : config_(std::move(config)), listener_(std::move(listener)), client_(std::make_unique<Client>())
    {
    }

    Session::~Session()
    {
        stop_ = true;
        if (Current().state == SessionState::Ready) client_->Send(EncodeJsonFrame(EncodeSimple("bye")));
        client_->Shutdown();
        if (thread_.joinable()) thread_.join();
    }

    void Session::Start()
    {
        thread_ = std::thread([this] {
            try {
                Run();
            } catch (const std::exception& e) {
                log::Write("session: unexpected error: %s", e.what());
                Emit({SessionState::SyncFailed});
            } catch (...) {
                log::Write("session: unexpected error");
                Emit({SessionState::SyncFailed});
            }
        });
    }

    SessionEvent Session::Current() const
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return current_;
    }

    void Session::SendReady()
    {
        client_->Send(EncodeJsonFrame(EncodeSimple("ready")));
    }

    void Session::Emit(SessionEvent event)
    {
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (finalSent_) return;
            if (IsFinal(event.state)) finalSent_ = true;
            current_ = event;
        }
        if (listener_) listener_(event);
    }

    void Session::Run()
    {
        const std::filesystem::path neighborhoods = config_.serverDir / L"Neighborhoods";
        std::error_code ec;
        std::filesystem::create_directories(neighborhoods, ec);
        std::filesystem::create_directories(config_.serverDir / L"Empty", ec);

        Emit({SessionState::Connecting});
        if (!client_->Connect(config_.server, config_.connectTimeoutMs)) {
            log::Write("session: cannot connect to %s:%u", config_.server.host.c_str(), config_.server.port);
            Emit({SessionState::Unreachable});
            return;
        }
        log::Write("session: connected to %s:%u", config_.server.host.c_str(), config_.server.port);

        Clock clock;
        uint64_t lastSent = clock.Ms(), lastReceived = clock.Ms(), lastProgress = 0;
        auto send = [&](const std::string& json) {
            lastSent = clock.Ms();
            return client_->Send(EncodeJsonFrame(json));
        };
        auto fail = [&](SessionState state, const std::string& why) {
            log::Write("session: %s", why.c_str());
            Emit({state});
        };

        ed25519::PublicKey publicKey = ed25519::PublicKeyOf(config_.playerKey);
        config_.hello.key = ToHex(publicKey.data(), publicKey.size());
        send(EncodeHello(config_.hello));
        FrameDecoder decoder;
        std::unique_ptr<FileReceiver> receiver;
        SessionEvent progress{SessionState::Downloading};
        std::vector<CacheEntry> keptCache;
        bool manifestSeen = false, challengeSeen = false, welcomed = false;

        auto finishDownload = [&]() {
            std::vector<CacheEntry> cache = keptCache;
            for (const auto& entry : receiver->Written()) cache.push_back(entry);
            SaveCache(config_.serverDir / L"cache.json", cache);
            log::Write("session: neighborhoods ready (%llu bytes downloaded)", static_cast<unsigned long long>(receiver->BytesDone()));
            receiver.reset();
            Emit({SessionState::Ready});
        };

        auto onManifest = [&](const Manifest& manifest) {
            auto hash = [&](const std::string& rel) -> std::optional<std::string> {
                auto path = ResolveUnder(neighborhoods, rel);
                return path ? Sha256File(*path) : std::nullopt;
            };
            SyncPlan plan = PlanSync(neighborhoods, manifest, LoadCache(config_.serverDir / L"cache.json"), ScanLocal(neighborhoods), hash);
            if (!plan.ok) return fail(SessionState::SyncFailed, plan.error);
            for (const auto& rel : plan.toDelete)
                if (auto path = ResolveUnder(neighborhoods, rel)) std::filesystem::remove(*path, ec);
            keptCache = plan.keptCache;
            std::vector<std::pair<uint32_t, ManifestEntry>> items;
            std::vector<GetItem> get;
            for (const auto& entry : plan.toGet) {
                uint32_t id = static_cast<uint32_t>(items.size() + 1);
                items.emplace_back(id, entry);
                get.push_back({id, entry.path});
            }
            receiver = std::make_unique<FileReceiver>(neighborhoods);
            if (!receiver->Begin(items)) return fail(SessionState::SyncFailed, receiver->Error());
            log::Write("session: %zu files to download (%llu bytes), %zu deleted", items.size(),
                       static_cast<unsigned long long>(plan.bytesToGet), plan.toDelete.size());
            progress.bytesTotal = plan.bytesToGet;
            Emit(progress);
            send(EncodeGet(get));
            if (receiver->Done()) finishDownload();
        };

        std::vector<uint8_t> chunk;
        while (!stop_) {
            Client::ReadResult read = client_->Read(chunk, 100);
            uint64_t now = clock.Ms();
            if (read == Client::ReadResult::Closed) {
                if (!stop_) fail(SessionState::Lost, "connection closed");
                break;
            }
            if (read == Client::ReadResult::Timeout) {
                if (now - lastReceived > config_.silenceMs) {
                    fail(SessionState::Lost, "server silent");
                    break;
                }
                if (now - lastSent > config_.pingIdleMs) send(EncodeSimple("ping"));
                continue;
            }
            lastReceived = now;
            std::vector<Frame> frames;
            if (!decoder.Feed(chunk.data(), chunk.size(), frames)) {
                fail(SessionState::Lost, "invalid frame");
                break;
            }
            for (Frame& frame : frames) {
                if (IsFinal(Current().state)) break;
                if (frame.kind == kKindData) {
                    if (!receiver) {
                        fail(SessionState::Lost, "unexpected file data");
                        break;
                    }
                    FileReceiver::Result r = receiver->OnData(frame.fileId, frame.payload.data(), frame.payload.size());
                    if (r == FileReceiver::Result::Error) {
                        fail(SessionState::SyncFailed, receiver->Error());
                        break;
                    }
                    progress.bytesDone = receiver->BytesDone();
                    if (r == FileReceiver::Result::AllDone) {
                        finishDownload();
                    } else if (now - lastProgress >= 100) {
                        lastProgress = now;
                        Emit(progress);
                    }
                    continue;
                }
                std::optional<ServerMessage> message = ParseServerMessage(std::string(frame.payload.begin(), frame.payload.end()));
                if (!message) {
                    fail(SessionState::Lost, "invalid message");
                    break;
                }
                if (auto* kick = std::get_if<Kick>(&*message)) {
                    log::Write("session: kicked (%s)", kick->reason.c_str());
                    SessionEvent e{SessionState::Kicked};
                    e.kickReason = kick->reason;
                    e.kickText = kick->text;
                    Emit(e);
                } else if (auto* welcome = std::get_if<Welcome>(&*message)) {
                    welcomed = true;
                    log::Write("session: welcome from '%s'", welcome->serverName.c_str());
                } else if (auto* manifest = std::get_if<Manifest>(&*message)) {
                    if (manifestSeen) {
                        log::Write("session: second manifest ignored");
                        continue;
                    }
                    manifestSeen = true;
                    onManifest(*manifest);
                } else if (auto* error = std::get_if<FileError>(&*message)) {
                    fail(SessionState::SyncFailed, "server could not send file " + std::to_string(error->id) + ": " + error->reason);
                } else if (auto* challenge = std::get_if<Challenge>(&*message)) {
                    if (challengeSeen || welcomed || manifestSeen) {
                        log::Write("session: late or second challenge ignored");
                        continue;
                    }
                    challengeSeen = true;
                    static const char kProofPrefix[] = "TS2MP-auth-v2";
                    std::vector<uint8_t> signedBytes(kProofPrefix, kProofPrefix + sizeof kProofPrefix - 1);
                    signedBytes.insert(signedBytes.end(), challenge->nonce.begin(), challenge->nonce.end());
                    ed25519::Signature signature = ed25519::Sign(config_.playerKey, signedBytes.data(), signedBytes.size());
                    send(EncodeProof(ToHex(signature.data(), signature.size())));
                } else if (std::holds_alternative<Ping>(*message)) {
                    send(EncodeSimple("pong"));
                } else if (auto* unknown = std::get_if<UnknownMessage>(&*message)) {
                    log::Write("session: ignored message '%s'", unknown->type.c_str());
                }
            }
            if (IsFinal(Current().state)) break;
        }
        receiver.reset();
        if (!stop_) client_->Shutdown();
    }
}
