#include "core/FileReceiver.h"
#include "core/SafePath.h"
#include <windows.h>

namespace ts2mp {
    namespace {
        constexpr uint64_t kSpareBytes = 64ull * 1024 * 1024;

        std::string LastError(const char* what)
        {
            return std::string(what) + " failed (error " + std::to_string(GetLastError()) + ")";
        }
    }

    FileReceiver::FileReceiver(std::filesystem::path root) : root_(std::move(root)) {}

    FileReceiver::~FileReceiver()
    {
        Abort();
    }

    bool FileReceiver::Begin(std::vector<std::pair<uint32_t, ManifestEntry>> items)
    {
        uint64_t total = 0;
        for (const auto& item : items) {
            if (!ResolveUnder(root_, item.second.path)) {
                error_ = "unsafe path: " + item.second.path;
                return false;
            }
            total += item.second.size;
        }
        std::error_code ec;
        std::filesystem::create_directories(root_, ec);
        ULARGE_INTEGER free{};
        if (!GetDiskFreeSpaceExW(root_.c_str(), &free, nullptr, nullptr) || free.QuadPart < total + kSpareBytes) {
            error_ = "not enough disk space";
            return false;
        }
        items_ = std::move(items);
        index_ = 0;
        return Advance() != Result::Error;
    }

    FileReceiver::Result FileReceiver::Fail(std::string message)
    {
        error_ = std::move(message);
        Abort();
        failed_ = true;
        return Result::Error;
    }

    bool FileReceiver::OpenCurrent()
    {
        const ManifestEntry& entry = items_[index_].second;
        target_ = *ResolveUnder(root_, entry.path);
        part_ = target_;
        part_ += L".part";
        std::error_code ec;
        std::filesystem::create_directories(target_.parent_path(), ec);
        HANDLE h = CreateFileW(part_.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (h == INVALID_HANDLE_VALUE) {
            error_ = LastError("create");
            return false;
        }
        file_ = h;
        received_ = 0;
        sha_ = std::make_unique<Sha256>();
        return true;
    }

    bool FileReceiver::FinishCurrent()
    {
        const ManifestEntry& entry = items_[index_].second;
        bool flushed = FlushFileBuffers(static_cast<HANDLE>(file_)) != FALSE;
        if (!flushed) error_ = LastError("flush") + ": " + entry.path;
        CloseHandle(static_cast<HANDLE>(file_));
        file_ = nullptr;
        if (!flushed) return false;
        if (sha_->HexDigest() != entry.sha256) {
            error_ = "sha256 mismatch: " + entry.path;
            return false;
        }
        if (!MoveFileExW(part_.c_str(), target_.c_str(), MOVEFILE_REPLACE_EXISTING)) {
            error_ = LastError("rename") + ": " + entry.path;
            return false;
        }
        written_.push_back({entry.path, entry.size, FileTime(target_), entry.sha256});
        part_.clear();
        ++index_;
        return true;
    }

    FileReceiver::Result FileReceiver::Advance()
    {
        while (index_ < items_.size()) {
            if (!file_ && !OpenCurrent()) return Fail(error_);
            if (received_ < items_[index_].second.size) return Result::Continue;
            if (!FinishCurrent()) return Fail(error_);
        }
        return Result::AllDone;
    }

    FileReceiver::Result FileReceiver::OnData(uint32_t id, const uint8_t* data, size_t n)
    {
        if (failed_ || index_ >= items_.size()) return Fail("unexpected data");
        if (id != items_[index_].first) return Fail("unexpected file id " + std::to_string(id));
        if (received_ + n > items_[index_].second.size) return Fail("too much data: " + items_[index_].second.path);
        DWORD written = 0;
        if (!WriteFile(static_cast<HANDLE>(file_), data, static_cast<DWORD>(n), &written, nullptr) || written != n)
            return Fail(LastError("write"));
        sha_->Update(data, n);
        received_ += n;
        bytesDone_ += n;
        return Advance();
    }

    void FileReceiver::Abort()
    {
        if (file_) CloseHandle(static_cast<HANDLE>(file_));
        file_ = nullptr;
        if (!part_.empty()) DeleteFileW(part_.c_str());
        part_.clear();
    }
}
