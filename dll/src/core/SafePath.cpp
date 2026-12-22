#include "core/SafePath.h"
#include <string>
#include <vector>
#include <windows.h>

namespace ts2mp {
    namespace {
        bool ReservedName(std::string_view segment)
        {
            std::string base(segment.substr(0, segment.find('.')));
            for (char& c : base) c = static_cast<char>(toupper(static_cast<unsigned char>(c)));
            if (base == "CON" || base == "PRN" || base == "AUX" || base == "NUL") return true;
            return base.size() == 4 && (base.compare(0, 3, "COM") == 0 || base.compare(0, 3, "LPT") == 0) && base[3] >= '1' &&
                   base[3] <= '9';
        }

        bool ValidSegment(std::string_view segment)
        {
            if (segment.empty() || segment == "." || segment == "..") return false;
            if (segment.back() == '.' || segment.back() == ' ') return false;
            return !ReservedName(segment);
        }
    }

    std::filesystem::path FromUtf8(std::string_view utf8)
    {
        if (utf8.empty()) return {};
        int n = MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), nullptr, 0);
        std::wstring wide(static_cast<size_t>(n), L'\0');
        MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), wide.data(), n);
        return wide;
    }

    std::string ToUtf8(const std::filesystem::path& path)
    {
        const std::wstring& wide = path.native();
        if (wide.empty()) return {};
        int n = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), nullptr, 0, nullptr, nullptr);
        std::string out(static_cast<size_t>(n), '\0');
        WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), out.data(), n, nullptr, nullptr);
        return out;
    }

    std::optional<std::filesystem::path> ResolveUnder(const std::filesystem::path& root, std::string_view rel)
    {
        if (rel.empty() || rel.front() == '/') return std::nullopt;
        for (char c : rel)
            if (c == '\\' || c == ':' || static_cast<unsigned char>(c) < 0x20) return std::nullopt;
        std::filesystem::path result = root;
        size_t start = 0;
        while (start <= rel.size()) {
            size_t end = rel.find('/', start);
            if (end == std::string_view::npos) end = rel.size();
            std::string_view segment = rel.substr(start, end - start);
            if (!ValidSegment(segment)) return std::nullopt;
            result /= FromUtf8(segment);
            start = end + 1;
        }
        if (result.native().size() > 259) return std::nullopt;
        std::wstring normal = result.lexically_normal().native();
        std::wstring base = root.lexically_normal().native();
        if (normal.size() <= base.size() || normal.compare(0, base.size(), base) != 0) return std::nullopt;
        return result;
    }
}
