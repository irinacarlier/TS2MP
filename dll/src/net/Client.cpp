#include <winsock2.h>
#include <ws2tcpip.h>
#include "net/Client.h"
#include <string>

namespace ts2mp {
    Client::Client() : socket_(INVALID_SOCKET)
    {
        WSADATA data;
        winsock_ = WSAStartup(MAKEWORD(2, 2), &data) == 0;
    }

    Client::~Client()
    {
        if (socket_ != INVALID_SOCKET) closesocket(static_cast<SOCKET>(socket_));
        if (winsock_) WSACleanup();
    }

    bool Client::Connect(const Endpoint& server, uint32_t timeoutMs)
    {
        addrinfo hints{};
        hints.ai_family = AF_UNSPEC;
        hints.ai_socktype = SOCK_STREAM;
        hints.ai_protocol = IPPROTO_TCP;
        addrinfo* found = nullptr;
        if (getaddrinfo(server.host.c_str(), std::to_string(server.port).c_str(), &hints, &found) != 0) return false;
        for (addrinfo* a = found; a; a = a->ai_next) {
            SOCKET s = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
            if (s == INVALID_SOCKET) continue;
            u_long nonBlocking = 1;
            ioctlsocket(s, FIONBIO, &nonBlocking);
            bool connected = connect(s, a->ai_addr, static_cast<int>(a->ai_addrlen)) == 0;
            if (!connected && WSAGetLastError() == WSAEWOULDBLOCK) {
                fd_set write, except;
                FD_ZERO(&write);
                FD_ZERO(&except);
                FD_SET(s, &write);
                FD_SET(s, &except);
                timeval tv{static_cast<long>(timeoutMs / 1000), static_cast<long>((timeoutMs % 1000) * 1000)};
                if (select(0, nullptr, &write, &except, &tv) > 0 && FD_ISSET(s, &write)) {
                    int error = 0, len = sizeof error;
                    getsockopt(s, SOL_SOCKET, SO_ERROR, reinterpret_cast<char*>(&error), &len);
                    connected = error == 0;
                }
            }
            if (connected) {
                nonBlocking = 0;
                ioctlsocket(s, FIONBIO, &nonBlocking);
                BOOL noDelay = TRUE;
                setsockopt(s, IPPROTO_TCP, TCP_NODELAY, reinterpret_cast<const char*>(&noDelay), sizeof noDelay);
                socket_ = s;
                break;
            }
            closesocket(s);
        }
        freeaddrinfo(found);
        return socket_ != INVALID_SOCKET;
    }

    bool Client::Send(const std::vector<uint8_t>& bytes)
    {
        std::lock_guard<std::mutex> lock(sendMutex_);
        if (socket_ == INVALID_SOCKET) return false;
        size_t at = 0;
        while (at < bytes.size()) {
            int n = send(static_cast<SOCKET>(socket_), reinterpret_cast<const char*>(bytes.data() + at),
                         static_cast<int>(bytes.size() - at), 0);
            if (n <= 0) return false;
            at += static_cast<size_t>(n);
        }
        return true;
    }

    Client::ReadResult Client::Read(std::vector<uint8_t>& out, uint32_t timeoutMs)
    {
        if (socket_ == INVALID_SOCKET) return ReadResult::Closed;
        fd_set read;
        FD_ZERO(&read);
        FD_SET(static_cast<SOCKET>(socket_), &read);
        timeval tv{static_cast<long>(timeoutMs / 1000), static_cast<long>((timeoutMs % 1000) * 1000)};
        int ready = select(0, &read, nullptr, nullptr, &tv);
        if (ready == 0) return ReadResult::Timeout;
        if (ready < 0) return ReadResult::Closed;
        out.resize(256 * 1024);
        int n = recv(static_cast<SOCKET>(socket_), reinterpret_cast<char*>(out.data()), static_cast<int>(out.size()), 0);
        if (n <= 0) return ReadResult::Closed;
        out.resize(static_cast<size_t>(n));
        return ReadResult::Data;
    }

    void Client::Shutdown()
    {
        if (socket_ != INVALID_SOCKET) shutdown(static_cast<SOCKET>(socket_), SD_BOTH);
    }
}
