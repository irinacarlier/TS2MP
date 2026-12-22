#pragma once
#include "core/Protocol.h"
#include "core/Sha256.h"
#include "core/SyncPlan.h"
#include <filesystem>
#include <memory>
#include <string>
#include <utility>
#include <vector>

namespace ts2mp {
    class FileReceiver {
    public:
        enum class Result { Continue, AllDone, Error };

        explicit FileReceiver(std::filesystem::path root);
        ~FileReceiver();
        FileReceiver(const FileReceiver&) = delete;
        FileReceiver& operator=(const FileReceiver&) = delete;

        bool Begin(std::vector<std::pair<uint32_t, ManifestEntry>> items);
        Result OnData(uint32_t id, const uint8_t* data, size_t n);
        void Abort();
        bool Done() const { return !failed_ && index_ >= items_.size(); }
        uint64_t BytesDone() const { return bytesDone_; }
        const std::string& Error() const { return error_; }
        std::vector<CacheEntry> Written() const { return written_; }

    private:
        Result Fail(std::string message);
        bool OpenCurrent();
        bool FinishCurrent();
        Result Advance();

        std::filesystem::path root_;
        std::vector<std::pair<uint32_t, ManifestEntry>> items_;
        size_t index_ = 0;
        void* file_ = nullptr;
        std::filesystem::path target_, part_;
        uint64_t received_ = 0, bytesDone_ = 0;
        std::unique_ptr<Sha256> sha_;
        std::string error_;
        std::vector<CacheEntry> written_;
        bool failed_ = false;
    };
}
