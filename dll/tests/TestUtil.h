#pragma once
#include <filesystem>
#include <fstream>
#include <string>

namespace test {
    class TempDir {
    public:
        explicit TempDir(const std::wstring& name = L"ts2mp-test");
        ~TempDir();
        TempDir(const TempDir&) = delete;
        TempDir& operator=(const TempDir&) = delete;
        const std::filesystem::path& Path() const { return path_; }

    private:
        std::filesystem::path path_;
    };

    std::string ReadFile(const std::filesystem::path& file);
    void WriteFile(const std::filesystem::path& file, const std::string& bytes);
}
