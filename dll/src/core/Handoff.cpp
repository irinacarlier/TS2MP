#include "core/Handoff.h"
#include "nlohmann/json.hpp"
#include <fstream>
#include <iterator>

namespace ts2mp {
    namespace {
        size_t CodePoints(std::string_view utf8)
        {
            size_t count = 0;
            for (unsigned char c : utf8)
                if ((c & 0xC0) != 0x80) ++count;
            return count;
        }

        std::optional<uint16_t> ParsePort(std::string_view text)
        {
            if (text.empty() || text.size() > 5) return std::nullopt;
            unsigned value = 0;
            for (char c : text) {
                if (c < '0' || c > '9') return std::nullopt;
                value = value * 10 + static_cast<unsigned>(c - '0');
            }
            if (value < 1 || value > 65535) return std::nullopt;
            return static_cast<uint16_t>(value);
        }
    }

    std::optional<Endpoint> ParseEndpoint(std::string_view text)
    {
        std::string_view host, port;
        if (!text.empty() && text.front() == '[') {
            size_t close = text.find(']');
            if (close == std::string_view::npos || close + 1 >= text.size() || text[close + 1] != ':') return std::nullopt;
            host = text.substr(1, close - 1);
            port = text.substr(close + 2);
        } else {
            size_t colon = text.rfind(':');
            if (colon == std::string_view::npos || text.find(':') != colon) return std::nullopt;
            host = text.substr(0, colon);
            port = text.substr(colon + 1);
        }
        std::optional<uint16_t> number = ParsePort(port);
        if (host.empty() || !number) return std::nullopt;
        return Endpoint{std::string(host), *number};
    }

    HandoffResult ParseHandoff(std::string_view utf8)
    {
        HandoffResult result;
        result.status = HandoffStatus::Ignored;
        if (utf8.size() >= 3 && utf8.substr(0, 3) == "\xEF\xBB\xBF") utf8.remove_prefix(3);

        nlohmann::json doc = nlohmann::json::parse(utf8.begin(), utf8.end(), nullptr, false);
        if (doc.is_discarded() || !doc.is_object()) return result;
        auto v = doc.find("v");
        if (v == doc.end() || !v->is_number_integer() || v->get<long long>() != 1) return result;

        auto text = [&](const char* key) {
            auto it = doc.find(key);
            return it != doc.end() && it->is_string() ? it->get<std::string>() : std::string();
        };
        result.rawServer = text("server");
        result.value.nickname = text("nickname");
        result.value.launcherVersion = text("launcher_version");
        result.value.password = text("password");
        auto packs = doc.find("disabled_packs");
        if (packs != doc.end() && packs->is_array())
            for (const auto& p : *packs)
                if (p.is_number_integer()) result.value.disabledPacks.push_back(p.get<int>());

        std::optional<Endpoint> server = ParseEndpoint(result.rawServer);
        if (!server) {
            result.status = HandoffStatus::BadServer;
            return result;
        }
        result.value.server = *server;
        size_t length = CodePoints(result.value.nickname);
        result.status = length >= 3 && length <= 20 ? HandoffStatus::Ok : HandoffStatus::BadNickname;
        return result;
    }

    HandoffResult LoadAndDeleteHandoff(const std::filesystem::path& file)
    {
        std::error_code ec;
        if (!std::filesystem::exists(file, ec)) return HandoffResult{};
        std::string bytes;
        {
            std::ifstream in(file, std::ios::binary);
            bytes.assign(std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>());
        }
        std::filesystem::remove(file, ec);
        return ParseHandoff(bytes);
    }
}
