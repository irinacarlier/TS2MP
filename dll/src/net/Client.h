#pragma once
#include "core/Handoff.h"
#include <cstdint>
#include <mutex>
#include <vector>

namespace ts2mp {
    class Client {
    public:
        enum class ReadResult { Data, Timeout, Closed };

        Client();
        ~Client();
        Client(const Client&) = delete;
        Client& operator=(const Client&) = delete;

        bool Connect(const Endpoint& server, uint32_t timeoutMs);
        bool Send(const std::vector<uint8_t>& bytes);
        ReadResult Read(std::vector<uint8_t>& out, uint32_t timeoutMs);
        void Shutdown();

    private:
        uintptr_t socket_;
        std::mutex sendMutex_;
        bool winsock_ = false;
    };
}
