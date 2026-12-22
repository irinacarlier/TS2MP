#pragma once
#include "core/Ed25519.h"
#include "core/Handoff.h"
#include "core/Protocol.h"
#include <atomic>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>

namespace ts2mp {
    enum class SessionState { Connecting, Downloading, Ready, Kicked, Unreachable, Lost, SyncFailed };

    struct SessionEvent {
        SessionState state = SessionState::Connecting;
        std::string kickReason, kickText;
        uint64_t bytesDone = 0, bytesTotal = 0;
    };

    struct SessionConfig {
        Endpoint server;
        Hello hello;
        ed25519::Seed playerKey{};
        std::filesystem::path serverDir;
        uint32_t connectTimeoutMs = 10000, pingIdleMs = 5000, silenceMs = 20000;
    };

    class Client;

    class Session {
    public:
        using Listener = std::function<void(const SessionEvent&)>;
        Session(SessionConfig config, Listener listener);
        ~Session();
        Session(const Session&) = delete;
        Session& operator=(const Session&) = delete;
        void Start();
        SessionEvent Current() const;
        void SendReady();

    private:
        void Run();
        void Emit(SessionEvent event);

        SessionConfig config_;
        Listener listener_;
        mutable std::mutex mutex_;
        SessionEvent current_;
        bool finalSent_ = false;
        std::atomic<bool> stop_{false};
        std::unique_ptr<Client> client_;
        std::thread thread_;
    };
}
