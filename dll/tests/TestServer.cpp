#include "TestServer.h"
#include "core/Frame.h"
#include <winsock2.h>
#include <ws2tcpip.h>

namespace test {
    namespace {
        struct WinsockInit {
            WinsockInit()
            {
                WSADATA data;
                WSAStartup(MAKEWORD(2, 2), &data);
            }
        } g_winsock;

        uintptr_t Listen(uint16_t& port)
        {
            SOCKET s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
            sockaddr_in addr{};
            addr.sin_family = AF_INET;
            addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
            bind(s, reinterpret_cast<sockaddr*>(&addr), sizeof addr);
            listen(s, 4);
            int len = sizeof addr;
            getsockname(s, reinterpret_cast<sockaddr*>(&addr), &len);
            port = ntohs(addr.sin_port);
            return s;
        }

        void SendAll(uintptr_t s, const std::vector<uint8_t>& bytes)
        {
            size_t at = 0;
            while (at < bytes.size()) {
                int n = send(static_cast<SOCKET>(s), reinterpret_cast<const char*>(bytes.data() + at), static_cast<int>(bytes.size() - at), 0);
                if (n <= 0) return;
                at += static_cast<size_t>(n);
            }
        }
    }

    std::optional<std::string> TestConnection::ReadJson(int timeoutMs)
    {
        DWORD start = GetTickCount();
        while (pending_.empty()) {
            if (static_cast<int>(GetTickCount() - start) > timeoutMs) return std::nullopt;
            fd_set read;
            FD_ZERO(&read);
            FD_SET(static_cast<SOCKET>(socket_), &read);
            timeval tv{0, 50000};
            if (select(0, &read, nullptr, nullptr, &tv) <= 0) continue;
            char chunk[65536];
            int n = recv(static_cast<SOCKET>(socket_), chunk, sizeof chunk, 0);
            if (n <= 0) return std::nullopt;
            std::vector<ts2mp::Frame> frames;
            decoder_.Feed(reinterpret_cast<uint8_t*>(chunk), static_cast<size_t>(n), frames);
            for (auto& f : frames)
                if (f.kind == ts2mp::kKindJson) pending_.emplace_back(f.payload.begin(), f.payload.end());
        }
        std::string json = pending_.front();
        pending_.pop_front();
        return json;
    }

    void TestConnection::SendJson(const std::string& json)
    {
        SendAll(socket_, ts2mp::EncodeJsonFrame(json));
    }

    void TestConnection::SendData(uint32_t id, const std::string& bytes)
    {
        for (size_t at = 0; at < bytes.size(); at += ts2mp::kMaxData) {
            size_t n = std::min(ts2mp::kMaxData, bytes.size() - at);
            SendAll(socket_, ts2mp::EncodeDataFrame(id, reinterpret_cast<const uint8_t*>(bytes.data() + at), n));
        }
    }

    void TestConnection::Close()
    {
        shutdown(static_cast<SOCKET>(socket_), SD_BOTH);
        closesocket(static_cast<SOCKET>(socket_));
    }

    TestServer::TestServer(Script script)
    {
        listener_ = Listen(port_);
        thread_ = std::thread([this, script] {
            SOCKET client = accept(static_cast<SOCKET>(listener_), nullptr, nullptr);
            if (client == INVALID_SOCKET) return;
            TestConnection connection(client);
            script(connection);
            connection.Close();
        });
    }

    TestServer::~TestServer()
    {
        closesocket(static_cast<SOCKET>(listener_));
        if (thread_.joinable()) thread_.join();
    }

    uint16_t TestServer::ClosedPort()
    {
        uint16_t port = 0;
        closesocket(static_cast<SOCKET>(Listen(port)));
        return port;
    }
}
