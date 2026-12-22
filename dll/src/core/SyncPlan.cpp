#include "core/SyncPlan.h"
#include "core/SafePath.h"
#include "nlohmann/json.hpp"
#include <fstream>
#include <map>
#include <set>
#include <windows.h>

using nlohmann::json;

namespace ts2mp {
    namespace {
        std::string FoldCase(const std::string& utf8)
        {
            std::wstring wide = FromUtf8(utf8).native();
            if (!wide.empty()) CharLowerBuffW(wide.data(), static_cast<DWORD>(wide.size()));
            return ToUtf8(wide);
        }

        bool IsSha(const std::string& s)
        {
            if (s.size() != 64) return false;
            for (char c : s)
                if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
            return true;
        }
    }

    int64_t FileTime(const std::filesystem::path& file)
    {
        std::error_code ec;
        auto t = std::filesystem::last_write_time(file, ec);
        return ec ? 0 : static_cast<int64_t>(t.time_since_epoch().count());
    }

    SyncPlan PlanSync(const std::filesystem::path& root, const Manifest& manifest, const std::vector<CacheEntry>& cache,
                      const std::vector<LocalFile>& local,
                      const std::function<std::optional<std::string>(const std::string& rel)>& hashLocal)
    {
        SyncPlan plan;
        std::map<std::string, const LocalFile*> localByKey;
        for (const auto& f : local) localByKey[FoldCase(f.path)] = &f;
        std::map<std::string, const CacheEntry*> cacheByKey;
        for (const auto& c : cache) cacheByKey[FoldCase(c.path)] = &c;

        std::set<std::string> wanted;
        for (const auto& entry : manifest.files) {
            if (!ResolveUnder(root, entry.path)) {
                plan.error = "unsafe path in manifest: " + entry.path;
                return plan;
            }
            if (!IsSha(entry.sha256)) {
                plan.error = "bad sha256 in manifest: " + entry.path;
                return plan;
            }
            std::string key = FoldCase(entry.path);
            if (!wanted.insert(key).second) {
                plan.error = "duplicate path in manifest: " + entry.path;
                return plan;
            }
            auto found = localByKey.find(key);
            bool keep = false;
            if (found != localByKey.end() && found->second->size == entry.size) {
                const LocalFile& file = *found->second;
                auto cached = cacheByKey.find(key);
                if (cached != cacheByKey.end() && cached->second->size == file.size && cached->second->mtime == file.mtime &&
                    cached->second->sha256 == entry.sha256) {
                    keep = true;
                } else {
                    std::optional<std::string> sha = hashLocal(file.path);
                    keep = sha && *sha == entry.sha256;
                }
                if (keep) plan.keptCache.push_back({entry.path, file.size, file.mtime, entry.sha256});
            }
            if (!keep) {
                plan.toGet.push_back(entry);
                plan.bytesToGet += entry.size;
            }
        }
        // The game itself writes NeighborhoodManager.package and Tutorial/ into the neighborhoods folder (observed 2026-12-21).
        auto madeByGame = [](const std::string& folded) {
            return folded == "neighborhoodmanager.package" || folded.rfind("tutorial/", 0) == 0;
        };
        for (const auto& f : local) {
            std::string folded = FoldCase(f.path);
            if (!wanted.count(folded) && !madeByGame(folded)) plan.toDelete.push_back(f.path);
        }
        plan.ok = true;
        return plan;
    }

    std::vector<LocalFile> ScanLocal(const std::filesystem::path& root)
    {
        std::vector<LocalFile> files;
        std::error_code ec;
        for (auto it = std::filesystem::recursive_directory_iterator(root, ec); !ec && it != std::filesystem::recursive_directory_iterator();
             it.increment(ec)) {
            if (!it->is_regular_file(ec)) continue;
            std::string rel = ToUtf8(std::filesystem::relative(it->path(), root, ec));
            for (char& c : rel)
                if (c == '\\') c = '/';
            files.push_back({rel, static_cast<uint64_t>(it->file_size(ec)), FileTime(it->path())});
        }
        return files;
    }

    std::vector<CacheEntry> LoadCache(const std::filesystem::path& file)
    {
        std::ifstream in(file, std::ios::binary);
        if (!in) return {};
        json doc = json::parse(in, nullptr, false);
        std::vector<CacheEntry> entries;
        auto has = [](const json& o, const char* key, bool (json::*is)() const noexcept) {
            auto it = o.find(key);
            return it != o.end() && ((*it).*is)();
        };
        if (doc.is_discarded() || !doc.is_object() || !has(doc, "v", &json::is_number_integer) || doc["v"].get<int64_t>() != 1 ||
            !has(doc, "files", &json::is_array))
            return {};
        for (const auto& f : doc["files"]) {
            if (!f.is_object() || !has(f, "path", &json::is_string) || !has(f, "size", &json::is_number_unsigned) ||
                !has(f, "mtime", &json::is_number_integer) || !has(f, "sha256", &json::is_string))
                return {};
            entries.push_back({f["path"].get<std::string>(), f["size"].get<uint64_t>(), f["mtime"].get<int64_t>(),
                               f["sha256"].get<std::string>()});
        }
        return entries;
    }

    bool SaveCache(const std::filesystem::path& file, const std::vector<CacheEntry>& entries)
    {
        json files = json::array();
        for (const auto& e : entries) files.push_back({{"path", e.path}, {"size", e.size}, {"mtime", e.mtime}, {"sha256", e.sha256}});
        std::filesystem::path tmp = file;
        tmp += L".tmp";
        {
            std::ofstream out(tmp, std::ios::binary | std::ios::trunc);
            if (!out) return false;
            out << json{{"v", 1}, {"files", files}}.dump();
            if (!out) return false;
        }
        return MoveFileExW(tmp.c_str(), file.c_str(), MOVEFILE_REPLACE_EXISTING) != 0;
    }
}
