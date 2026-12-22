#include "core/Protocol.h"
#include "core/Hex.h"
#include "nlohmann/json.hpp"

using nlohmann::json;

namespace ts2mp {
    namespace {
        bool GetString(const json& doc, const char* key, std::string& out, bool required)
        {
            auto it = doc.find(key);
            if (it == doc.end()) return !required;
            if (!it->is_string()) return false;
            out = it->get<std::string>();
            return true;
        }

        bool GetUnsigned(const json& doc, const char* key, uint64_t& out)
        {
            auto it = doc.find(key);
            if (it == doc.end() || !it->is_number_unsigned()) return false;
            out = it->get<uint64_t>();
            return true;
        }
    }

    std::string EncodeHello(const Hello& h)
    {
        return json{{"type", "hello"},          {"protocol", h.protocol},       {"nickname", h.nickname},
                    {"mod_version", h.modVersion}, {"mod_sha256", h.modSha256}, {"game_version", h.gameVersion},
                    {"packs", h.packs},          {"launcher_version", h.launcherVersion}, {"key", h.key},
                    {"password", h.password}}
            .dump();
    }

    std::string EncodeGet(const std::vector<GetItem>& items)
    {
        json files = json::array();
        for (const auto& item : items) files.push_back({{"id", item.id}, {"path", item.path}});
        return json{{"type", "get"}, {"files", files}}.dump();
    }

    std::string EncodeProof(const std::string& signatureHex)
    {
        return json{{"type", "proof"}, {"signature", signatureHex}}.dump();
    }

    std::string EncodeSimple(std::string_view type)
    {
        return json{{"type", type}}.dump();
    }

    std::optional<ServerMessage> ParseServerMessage(std::string_view text)
    {
        json doc = json::parse(text.begin(), text.end(), nullptr, false);
        if (doc.is_discarded() || !doc.is_object()) return std::nullopt;
        std::string type;
        if (!GetString(doc, "type", type, true)) return std::nullopt;

        if (type == "welcome") {
            Welcome m;
            if (!GetString(doc, "server_name", m.serverName, false)) return std::nullopt;
            return m;
        }
        if (type == "kick") {
            Kick m;
            if (!GetString(doc, "reason", m.reason, true) || !GetString(doc, "text", m.text, false)) return std::nullopt;
            return m;
        }
        if (type == "manifest") {
            auto files = doc.find("files");
            if (files == doc.end() || !files->is_array()) return std::nullopt;
            Manifest m;
            for (const auto& f : *files) {
                ManifestEntry e;
                if (!f.is_object() || !GetString(f, "path", e.path, true) || !GetUnsigned(f, "size", e.size) ||
                    !GetString(f, "sha256", e.sha256, true))
                    return std::nullopt;
                m.files.push_back(std::move(e));
            }
            return m;
        }
        if (type == "file_error") {
            FileError m;
            uint64_t id = 0;
            if (!GetUnsigned(doc, "id", id) || id > UINT32_MAX || !GetString(doc, "reason", m.reason, false)) return std::nullopt;
            m.id = static_cast<uint32_t>(id);
            return m;
        }
        if (type == "challenge") {
            std::string hex;
            if (!GetString(doc, "nonce", hex, true)) return std::nullopt;
            auto bytes = FromHex(hex);
            Challenge m;
            if (!bytes || bytes->size() != m.nonce.size()) return std::nullopt;
            std::copy(bytes->begin(), bytes->end(), m.nonce.begin());
            return m;
        }
        if (type == "ping") return Ping{};
        if (type == "pong") return Pong{};
        return UnknownMessage{type};
    }
}
