#pragma once
#include "core/Frame.h"
#include <cstdint>
#include <deque>
#include <functional>
#include <optional>
#include <string>
#include <thread>

namespace test {
    class TestConnection {
    public:
        explicit TestConnection(uintptr_t socket) : socket_(socket) {}
        std::optional<std::string> ReadJson(int timeoutMs = 3000);
        void SendJson(const std::string& json);
        void SendData(uint32_t id, const std::string& bytes);
        void Close();

    private:
        uintptr_t socket_;
        ts2mp::FrameDecoder decoder_;
        std::deque<std::string> pending_;
    };

    class TestServer {
    public:
        using Script = std::function<void(TestConnection&)>;
        explicit TestServer(Script script);
        ~TestServer();
        uint16_t Port() const { return port_; }
        static uint16_t ClosedPort();

    private:
        uintptr_t listener_;
        uint16_t port_ = 0;
        std::thread thread_;
    };
}
