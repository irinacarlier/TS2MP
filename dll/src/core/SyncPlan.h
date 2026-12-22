#pragma once
#include "core/Protocol.h"
#include <cstdint>
#include <filesystem>
#include <functional>
#include <optional>
#include <string>
#include <vector>

namespace ts2mp {
    struct CacheEntry {
        std::string path;
        uint64_t size = 0;
        int64_t mtime = 0;
        std::string sha256;
    };

    struct LocalFile {
        std::string path;
        uint64_t size = 0;
        int64_t mtime = 0;
    };

    struct SyncPlan {
        bool ok = false;
        std::string error;
        std::vector<ManifestEntry> toGet;
        std::vector<std::string> toDelete;
        uint64_t bytesToGet = 0;
        std::vector<CacheEntry> keptCache;
    };

    SyncPlan PlanSync(const std::filesystem::path& root, const Manifest& manifest, const std::vector<CacheEntry>& cache,
                      const std::vector<LocalFile>& local,
                      const std::function<std::optional<std::string>(const std::string& rel)>& hashLocal);
    std::vector<LocalFile> ScanLocal(const std::filesystem::path& root);
    std::vector<CacheEntry> LoadCache(const std::filesystem::path& file);
    bool SaveCache(const std::filesystem::path& file, const std::vector<CacheEntry>& entries);
    int64_t FileTime(const std::filesystem::path& file);
}
